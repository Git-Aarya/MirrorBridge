use crate::state::BridgeState;
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use futures_util::{SinkExt, StreamExt};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::oneshot;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirectLiveStartRequest {
    pub provider: String, // "gemini" | "openai"
    pub api_key: String,
    pub model: Option<String>,
    pub system_instruction: Option<String>,
    pub frame_fps: Option<f32>,
}

pub struct DirectLiveController {
    cancel_tx: Mutex<Option<oneshot::Sender<()>>>,
}

impl DirectLiveController {
    pub fn new() -> Self {
        Self {
            cancel_tx: Mutex::new(None),
        }
    }

    pub fn stop(&self, state: &Arc<BridgeState>) {
        if let Some(tx) = self.cancel_tx.lock().take() {
            let _ = tx.send(());
        }
        let mut dl = state.direct_live.write();
        dl.active = false;
        dl.state = "idle".to_string();
        state.push_log("info", "direct-live", "Direct Live AI session stopped");
    }

    pub fn start(
        &self,
        state: Arc<BridgeState>,
        req: DirectLiveStartRequest,
    ) -> Result<String, String> {
        if req.api_key.trim().is_empty() {
            return Err("API key is required for Direct Live mode".to_string());
        }
        self.stop(&state);

        let provider = req.provider.to_lowercase();
        let model = req.model.unwrap_or_else(|| {
            if provider == "openai" {
                "gpt-4o-realtime-preview".to_string()
            } else {
                "models/gemini-2.0-flash-exp".to_string()
            }
        });
        let system_prompt = req.system_instruction.unwrap_or_else(|| {
            "You are a concise, helpful real-time desktop assistant watching the user's live PC screen and talking over voice. Be direct, natural, and conversational.".to_string()
        });
        let fps = req.frame_fps.unwrap_or(1.0).clamp(0.5, 2.0);

        let (tx, rx) = oneshot::channel::<()>();
        *self.cancel_tx.lock() = Some(tx);

        {
            let mut dl = state.direct_live.write();
            dl.active = true;
            dl.provider = provider.clone();
            dl.model = model.clone();
            dl.state = "connecting".to_string();
            dl.frames_sent = 0;
        }

        let state_clone = state.clone();
        let api_key = req.api_key.trim().to_string();
        let p_clone = provider.clone();
        let m_clone = model.clone();

        tokio::spawn(async move {
            let res = if p_clone == "openai" {
                run_openai_realtime(state_clone.clone(), api_key, m_clone, system_prompt, rx).await
            } else {
                run_gemini_live(state_clone.clone(), api_key, m_clone, system_prompt, fps, rx).await
            };

            if let Err(err) = res {
                state_clone.push_log("error", "direct-live", format!("Direct Live ended: {}", err));
                let mut dl = state_clone.direct_live.write();
                dl.active = false;
                dl.state = format!("error: {}", err);
            } else {
                let mut dl = state_clone.direct_live.write();
                dl.active = false;
                dl.state = "idle".to_string();
            }
        });

        Ok(format!("Starting Direct Live session ({} / {})", provider, model))
    }
}

/// Resamples 24 kHz mono PCM16LE (Gemini Live / OpenAI Realtime output) to 16 kHz mono PCM16LE.
pub fn resample_24k_to_16k_pcm16(pcm24k_bytes: &[u8]) -> Vec<u8> {
    let sample_count = pcm24k_bytes.len() / 2;
    if sample_count < 2 {
        return Vec::new();
    }
    let mut src = Vec::with_capacity(sample_count);
    for c in pcm24k_bytes.chunks_exact(2) {
        src.push(i16::from_le_bytes([c[0], c[1]]) as f32);
    }
    let out_len = (sample_count * 2) / 3;
    let mut out_bytes = Vec::with_capacity(out_len * 2);
    for i in 0..out_len {
        let pos = i as f32 * 1.5;
        let idx = pos.floor() as usize;
        let frac = pos - idx as f32;
        let s0 = src[idx.min(sample_count - 1)];
        let s1 = src[(idx + 1).min(sample_count - 1)];
        let v = (s0 + (s1 - s0) * frac).clamp(i16::MIN as f32, i16::MAX as f32) as i16;
        out_bytes.extend_from_slice(&v.to_le_bytes());
    }
    out_bytes
}

async fn run_gemini_live(
    state: Arc<BridgeState>,
    api_key: String,
    model: String,
    system_prompt: String,
    fps: f32,
    mut cancel_rx: oneshot::Receiver<()>,
) -> Result<(), String> {
    let url = format!(
        "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1alpha.BidiGenerateContent?key={}",
        api_key
    );

    let (ws_stream, _) = tokio_tungstenite::connect_async(&url)
        .await
        .map_err(|e| format!("Gemini Live WebSocket connect failed: {}", e))?;

    state.push_log("info", "direct-live", format!("Connected to Gemini Multimodal Live ({})", model));
    state.direct_live.write().state = "connected".to_string();

    let (mut ws_write, mut ws_read) = ws_stream.split();

    // Send BidiGenerateContentSetup (attaches native highlight_screen tool & optional silent TEXT mode when Pointer Mode is active)
    let pointer_cfg = state.pointer_settings.read().clone();
    let effective_prompt = if pointer_cfg.enabled {
        let last_col = crate::pointer::col_letter(pointer_cfg.grid_cols.saturating_sub(1));
        format!(
            "{}\n\nMIRRORBRIDGE POINTER OVERLAY ACTIVE (Grid A–{} × 1–{}): You CAN highlight and point directly on the user's PC screen by calling the `highlight_screen` tool with normalized 0-1000 coordinates (x, y, width, height) and a short label. NEVER say you cannot highlight, draw, or point on screen. Whenever the user asks where something is, how to do something, or asks you to show or point at anything on screen, ALWAYS proactively call `highlight_screen` right away without waiting to be reminded. Never read coordinates aloud.",
            system_prompt, last_col, pointer_cfg.grid_rows
        )
    } else {
        system_prompt
    };

    let modalities = if pointer_cfg.enabled && pointer_cfg.direct_silent_text_only {
        serde_json::json!(["TEXT"])
    } else {
        serde_json::json!(["AUDIO"])
    };

    let setup_msg = if pointer_cfg.enabled {
        serde_json::json!({
            "setup": {
                "model": model,
                "generationConfig": {
                    "responseModalities": modalities
                },
                "systemInstruction": {
                    "parts": [{ "text": effective_prompt }]
                },
                "tools": [{
                    "functionDeclarations": [{
                        "name": "highlight_screen",
                        "description": "Draws a visual click-through highlight box or ring directly on the user's PC screen using normalized 0-1000 coordinates.",
                        "parameters": {
                            "type": "OBJECT",
                            "properties": {
                                "x": { "type": "NUMBER", "description": "Left edge X from 0 to 1000" },
                                "y": { "type": "NUMBER", "description": "Top edge Y from 0 to 1000" },
                                "width": { "type": "NUMBER", "description": "Box width from 30 to 1000" },
                                "height": { "type": "NUMBER", "description": "Box height from 30 to 1000" },
                                "label": { "type": "STRING", "description": "Short 2-5 word action label e.g. Click Save" },
                                "style": { "type": "STRING", "description": "ring or box" }
                            },
                            "required": ["x", "y", "label"]
                        }
                    }]
                }]
            }
        })
    } else {
        serde_json::json!({
            "setup": {
                "model": model,
                "generationConfig": {
                    "responseModalities": modalities
                },
                "systemInstruction": {
                    "parts": [{ "text": effective_prompt }]
                }
            }
        })
    };
    ws_write
        .send(Message::Text(setup_msg.to_string()))
        .await
        .map_err(|e| format!("Failed sending Gemini setup: {}", e))?;

    let mut mic_rx = state.direct_mic_tx.subscribe();
    let mut text_rx = state.direct_text_tx.subscribe();
    let mut frame_tick = tokio::time::interval(Duration::from_millis((1000.0 / fps) as u64));

    loop {
        tokio::select! {
            _ = &mut cancel_rx => {
                let _ = ws_write.close().await;
                return Ok(());
            }
            txt_res = text_rx.recv() => {
                if let Ok(prompt_text) = txt_res {
                    let msg = serde_json::json!({
                        "clientContent": {
                            "turns": [{
                                "role": "user",
                                "parts": [{ "text": prompt_text }]
                            }],
                            "turnComplete": true
                        }
                    });
                    let _ = ws_write.send(Message::Text(msg.to_string())).await;
                }
            }
            mic_res = mic_rx.recv() => {
                if let Ok(samples) = mic_res {
                    let mut bytes = Vec::with_capacity(samples.len() * 2);
                    for s in samples.iter() {
                        bytes.extend_from_slice(&s.to_le_bytes());
                    }
                    let msg = serde_json::json!({
                        "realtimeInput": {
                            "mediaChunks": [{
                                "mimeType": "audio/pcm;rate=16000",
                                "data": BASE64.encode(&bytes)
                            }]
                        }
                    });
                    if ws_write.send(Message::Text(msg.to_string())).await.is_err() {
                        return Err("Gemini Live send closed".to_string());
                    }
                }
            }
            _ = frame_tick.tick() => {
                if !state.config.read().shutter_active {
                    let jpeg_opt = state.latest_frame.read().as_ref().map(|f| f.jpeg.clone());
                    if let Some(jpeg) = jpeg_opt {
                        let msg = serde_json::json!({
                            "realtimeInput": {
                                "mediaChunks": [{
                                    "mimeType": "image/jpeg",
                                    "data": BASE64.encode(&jpeg)
                                }]
                            }
                        });
                        if ws_write.send(Message::Text(msg.to_string())).await.is_ok() {
                            state.direct_live.write().frames_sent += 1;
                        }
                    }
                }
            }
            incoming = ws_read.next() => {
                match incoming {
                    Some(Ok(Message::Text(txt))) => {
                        if let Some(ack) = handle_gemini_server_json(&state, &txt) {
                            let _ = ws_write.send(Message::Text(ack)).await;
                        }
                    }
                    Some(Ok(Message::Binary(bin))) => {
                        if let Ok(txt) = String::from_utf8(bin) {
                            if let Some(ack) = handle_gemini_server_json(&state, &txt) {
                                let _ = ws_write.send(Message::Text(ack)).await;
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => return Ok(()),
                    Some(Err(e)) => return Err(format!("Gemini WS error: {}", e)),
                    _ => {}
                }
            }
        }
    }
}

fn handle_gemini_server_json(state: &BridgeState, txt: &str) -> Option<String> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(txt) else {
        return None;
    };

    // Handle native structured `highlight_screen` tool calls from Gemini Live
    if let Some(calls) = val
        .pointer("/toolCall/functionCalls")
        .and_then(|v| v.as_array())
    {
        let mut responses = Vec::new();
        for call in calls {
            let id = call.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let name = call.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if name == "highlight_screen" {
                if let Some(args) = call.get("args") {
                    let raw_x = (args.get("x").and_then(|v| v.as_f64()).unwrap_or(500.0) as f32 / 1000.0)
                        .clamp(0.0, 1.0);
                    let raw_y = (args.get("y").and_then(|v| v.as_f64()).unwrap_or(500.0) as f32 / 1000.0)
                        .clamp(0.0, 1.0);
                    let raw_w = (args.get("width").and_then(|v| v.as_f64()).unwrap_or(60.0) as f32
                        / 1000.0)
                        .clamp(0.02, 1.0);
                    let raw_h = (args.get("height").and_then(|v| v.as_f64()).unwrap_or(60.0) as f32
                        / 1000.0)
                        .clamp(0.02, 1.0);

                    // Un-project from padded ruler/banner JPEG space back into exact 0..1 monitor space
                    let (cx0, cy0, cw, ch) = *state.last_frame_content_rect.read();
                    let x = ((raw_x - cx0) / cw.max(0.1)).clamp(0.0, 0.96);
                    let y = ((raw_y - cy0) / ch.max(0.1)).clamp(0.0, 0.96);
                    let w = (raw_w / cw.max(0.1)).clamp(0.04, 1.0 - x);
                    let h = (raw_h / ch.max(0.1)).clamp(0.04, 1.0 - y);

                    let label = args
                        .get("label")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Look here")
                        .to_string();
                    let style = args
                        .get("style")
                        .and_then(|v| v.as_str())
                        .unwrap_or("ring")
                        .to_string();

                    state.push_pointer_directive(crate::pointer::ParsedDirective {
                        x,
                        y,
                        width: w,
                        height: h,
                        label,
                        style,
                        raw_key: format!("tool:{:.0},{:.0}", x * 1000.0, y * 1000.0),
                    });
                }
                responses.push(serde_json::json!({
                    "id": id,
                    "name": name,
                    "response": { "status": "highlighted_on_screen" }
                }));
            }
        }
        if !responses.is_empty() {
            return Some(
                serde_json::json!({
                    "toolResponse": { "functionResponses": responses }
                })
                .to_string(),
            );
        }
    }

    if let Some(parts) = val
        .pointer("/serverContent/modelTurn/parts")
        .and_then(|v| v.as_array())
    {
        for part in parts {
            if let Some(text) = part.get("text").and_then(|t| t.as_str()) {
                state.direct_live.write().last_transcript = text.to_string();
                state.append_caption_delta("ai", text, "direct");
            }
            if let Some(inline) = part.get("inlineData") {
                let mime = inline.get("mimeType").and_then(|m| m.as_str()).unwrap_or("");
                if mime.starts_with("audio/pcm") {
                    if let Some(b64) = inline.get("data").and_then(|d| d.as_str()) {
                        if let Ok(raw) = BASE64.decode(b64) {
                            let pcm16k = if mime.contains("24000") {
                                resample_24k_to_16k_pcm16(&raw)
                            } else {
                                raw
                            };
                            state.push_incoming_voice_pcm16(&pcm16k);
                        }
                    }
                }
            }
        }
    }
    None
}

async fn run_openai_realtime(
    state: Arc<BridgeState>,
    api_key: String,
    model: String,
    system_prompt: String,
    mut cancel_rx: oneshot::Receiver<()>,
) -> Result<(), String> {
    let url = format!("wss://api.openai.com/v1/realtime?model={}", model);
    let mut req = url
        .into_client_request()
        .map_err(|e| format!("Invalid OpenAI URL: {}", e))?;
    req.headers_mut().insert(
        "Authorization",
        HeaderValue::from_str(&format!("Bearer {}", api_key))
            .map_err(|e| format!("Invalid API key header: {}", e))?,
    );
    req.headers_mut()
        .insert("OpenAI-Beta", HeaderValue::from_static("realtime=v1"));

    let (ws_stream, _) = tokio_tungstenite::connect_async(req)
        .await
        .map_err(|e| format!("OpenAI Realtime WS connect failed: {}", e))?;

    state.push_log("info", "direct-live", format!("Connected to OpenAI Realtime ({})", model));
    state.direct_live.write().state = "connected".to_string();

    let (mut ws_write, mut ws_read) = ws_stream.split();

    let session_update = serde_json::json!({
        "type": "session.update",
        "session": {
            "modalities": ["audio", "text"],
            "instructions": system_prompt,
            "input_audio_format": "pcm16",
            "output_audio_format": "pcm16",
            "turn_detection": { "type": "server_vad" }
        }
    });
    ws_write
        .send(Message::Text(session_update.to_string()))
        .await
        .map_err(|e| format!("Failed OpenAI session.update: {}", e))?;

    let mut mic_rx = state.direct_mic_tx.subscribe();
    let mut text_rx = state.direct_text_tx.subscribe();

    loop {
        tokio::select! {
            _ = &mut cancel_rx => {
                let _ = ws_write.close().await;
                return Ok(());
            }
            txt_res = text_rx.recv() => {
                if let Ok(prompt_text) = txt_res {
                    let item = serde_json::json!({
                        "type": "conversation.item.create",
                        "item": {
                            "type": "message",
                            "role": "user",
                            "content": [{ "type": "input_text", "text": prompt_text }]
                        }
                    });
                    let _ = ws_write.send(Message::Text(item.to_string())).await;
                    let _ = ws_write.send(Message::Text(serde_json::json!({ "type": "response.create" }).to_string())).await;
                }
            }
            mic_res = mic_rx.recv() => {
                if let Ok(samples) = mic_res {
                    // Upsample 16 kHz -> 24 kHz for OpenAI Realtime pcm16 input
                    let mut out24 = Vec::with_capacity(samples.len() * 3);
                    for i in 0..(samples.len() * 3 / 2) {
                        let pos = (i as f32) * (2.0 / 3.0);
                        let idx = (pos.floor() as usize).min(samples.len().saturating_sub(1));
                        let next = (idx + 1).min(samples.len().saturating_sub(1));
                        let frac = pos - idx as f32;
                        let v = (samples[idx] as f32 + (samples[next] as f32 - samples[idx] as f32) * frac) as i16;
                        out24.extend_from_slice(&v.to_le_bytes());
                    }
                    let msg = serde_json::json!({
                        "type": "input_audio_buffer.append",
                        "audio": BASE64.encode(&out24)
                    });
                    if ws_write.send(Message::Text(msg.to_string())).await.is_err() {
                        return Err("OpenAI Realtime send closed".to_string());
                    }
                }
            }
            incoming = ws_read.next() => {
                match incoming {
                    Some(Ok(Message::Text(txt))) => {
                        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&txt) {
                            match val.get("type").and_then(|t| t.as_str()).unwrap_or("") {
                                "response.audio.delta" => {
                                    if let Some(delta) = val.get("delta").and_then(|d| d.as_str()) {
                                        if let Ok(raw) = BASE64.decode(delta) {
                                            let pcm16k = resample_24k_to_16k_pcm16(&raw);
                                            state.push_incoming_voice_pcm16(&pcm16k);
                                        }
                                    }
                                }
                                "response.audio_transcript.delta" => {
                                    if let Some(delta) = val.get("delta").and_then(|d| d.as_str()) {
                                        state.append_caption_delta("ai", delta, "direct");
                                        let mut dl = state.direct_live.write();
                                        dl.last_transcript.push_str(delta);
                                        trim_transcript(&mut dl.last_transcript);
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => return Ok(()),
                    Some(Err(e)) => return Err(format!("OpenAI WS error: {}", e)),
                    _ => {}
                }
            }
        }
    }
}

fn trim_transcript(text: &mut String) {
    let mut start = text.len().saturating_sub(260);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    if start > 0 {
        text.drain(..start);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcript_keeps_complete_unicode_characters() {
        let suffix = "x".repeat(259);
        for prefix in ["\u{e9}", "\u{2014}", "\u{1f600}"] {
            let mut text = format!("{prefix}{suffix}");
            trim_transcript(&mut text);
            assert_eq!(text, suffix);
        }
    }

    #[test]
    fn resamples_24khz_to_16khz_preserving_duration() {
        // 480 samples @ 24kHz = 20ms -> 320 samples @ 16kHz = 640 bytes
        let mut raw = Vec::with_capacity(480 * 2);
        for i in 0..480 {
            let s = ((i as f32 / 480.0) * 10_000.0) as i16;
            raw.extend_from_slice(&s.to_le_bytes());
        }
        let out = resample_24k_to_16k_pcm16(&raw);
        assert_eq!(out.len(), 320 * 2);
    }
}
