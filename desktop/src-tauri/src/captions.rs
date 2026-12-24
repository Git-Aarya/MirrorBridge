use crate::audio::{compute_rms, downsample_to_16k_mono};
use crate::protocol::TARGET_AUDIO_SAMPLE_RATE;
use crate::state::{BridgeState, CaptionOverlaySettings};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream, StreamConfig};
use std::io::{BufRead, BufReader, Write};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use std::thread;
use tauri::{AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

const OVERLAY_WINDOW_LABEL: &str = "caption-overlay";
const VAD_OPEN_RMS: f32 = 0.015;
const VAD_SILENCE_CHUNKS: usize = 28; // ~560 ms silence ends utterance
const VAD_MAX_SAMPLES: usize = TARGET_AUDIO_SAMPLE_RATE as usize * 5; // 5 s max utterance chunk
const VAD_MIN_SAMPLES: usize = (TARGET_AUDIO_SAMPLE_RATE as usize * 35) / 100; // 0.35 s minimum speech

pub enum CaptionWorkerCmd {
    SyncState,
    Stop,
}

pub struct CaptionController {
    tx: Sender<CaptionWorkerCmd>,
}

impl CaptionController {
    pub fn spawn(state: Arc<BridgeState>) -> Self {
        let (tx, rx) = mpsc::channel::<CaptionWorkerCmd>();
        thread::Builder::new()
            .name("mirrorbridge-captions".into())
            .spawn(move || {
                let mut loopback_stream: Option<Stream> = None;
                let (utt_tx, utt_rx) = mpsc::sync_channel::<Vec<i16>>(8);

                // Dedicated transcription consumer thread so audio callback never blocks
                let stt_state = state.clone();
                thread::Builder::new()
                    .name("mirrorbridge-stt".into())
                    .spawn(move || run_stt_consumer(stt_state, utt_rx))
                    .ok();

                while let Ok(cmd) = rx.recv() {
                    match cmd {
                        CaptionWorkerCmd::SyncState => {
                            let settings = state.caption_settings.read().clone();
                            let should_listen =
                                settings.visible && settings.stt_mode != "relay_only";
                            if should_listen && loopback_stream.is_none() {
                                match start_loopback_listener(state.clone(), utt_tx.clone()) {
                                    Ok(stream) => {
                                        loopback_stream = Some(stream);
                                        state.stt_active.store(true, Ordering::Relaxed);
                                        *state.stt_status.write() =
                                            format!("Listening ({})", settings.stt_mode);
                                    }
                                    Err(err) => {
                                        state.stt_active.store(false, Ordering::Relaxed);
                                        *state.stt_status.write() =
                                            format!("Relay mode ({})", err);
                                        state.push_log("warn", "captions", err);
                                    }
                                }
                            } else if !should_listen && loopback_stream.is_some() {
                                drop(loopback_stream.take());
                                state.stt_active.store(false, Ordering::Relaxed);
                                state.set_loopback_rms(0.0);
                                *state.stt_status.write() = if settings.visible {
                                    "Relay mode (Direct Live / Phone captions)".to_string()
                                } else {
                                    "Overlay hidden".to_string()
                                };
                            } else if should_listen {
                                *state.stt_status.write() =
                                    format!("Listening ({})", settings.stt_mode);
                            }
                        }
                        CaptionWorkerCmd::Stop => {
                            drop(loopback_stream.take());
                            state.stt_active.store(false, Ordering::Relaxed);
                            state.set_loopback_rms(0.0);
                            break;
                        }
                    }
                }
            })
            .expect("failed to spawn caption worker");

        Self { tx }
    }

    pub fn sync(&self) {
        let _ = self.tx.send(CaptionWorkerCmd::SyncState);
    }

    pub fn stop(&self) {
        let _ = self.tx.send(CaptionWorkerCmd::Stop);
    }
}

/// Shows or hides the optional always-on-top draggable floating PC captions overlay window.
pub fn set_overlay_visibility(
    app: &AppHandle,
    state: &Arc<BridgeState>,
    controller: &CaptionController,
    visible: bool,
) -> Result<CaptionOverlaySettings, String> {
    if visible {
        if let Some(win) = app.get_webview_window(OVERLAY_WINDOW_LABEL) {
            win.show().map_err(|e| e.to_string())?;
            let _ = win.set_always_on_top(true);
        } else {
            let win = WebviewWindowBuilder::new(
                app,
                OVERLAY_WINDOW_LABEL,
                WebviewUrl::App("index.html#overlay".into()),
            )
            .title("MirrorBridge Live Captions")
            .inner_size(560.0, 146.0)
            .min_inner_size(320.0, 96.0)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(true)
            .build()
            .map_err(|e| format!("Failed to create caption overlay window: {}", e))?;

            // Place cleanly near bottom-center of primary monitor on first open
            if let Ok(Some(mon)) = win.primary_monitor() {
                let mon_size = mon.size();
                let mon_pos = mon.position();
                let scale = mon.scale_factor();
                let win_w = (560.0 * scale) as i32;
                let win_h = (146.0 * scale) as i32;
                let x = mon_pos.x + ((mon_size.width as i32 - win_w) / 2).max(0);
                let y = mon_pos.y + (mon_size.height as i32 - win_h - (84.0 * scale) as i32).max(20);
                let _ = win.set_position(PhysicalPosition::new(x, y));
            }
        }
        state.caption_settings.write().visible = true;
        state.push_log("info", "captions", "Floating PC caption overlay enabled");
    } else {
        if let Some(win) = app.get_webview_window(OVERLAY_WINDOW_LABEL) {
            let _ = win.hide();
        }
        state.caption_settings.write().visible = false;
        state.push_log("info", "captions", "Floating PC caption overlay hidden");
    }

    controller.sync();
    Ok(state.caption_settings.read().clone())
}

/// Encodes 16 kHz mono PCM16 samples into a standard RIFF WAVE byte buffer.
pub fn encode_pcm16_wav(samples: &[i16], sample_rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let byte_rate = sample_rate * 2;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for &s in samples {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    wav
}

/// Captures Windows WASAPI output loopback (hears Bluetooth A2DP Sink + headset AI audio).
#[cfg(target_os = "windows")]
fn start_loopback_listener(
    state: Arc<BridgeState>,
    utt_tx: mpsc::SyncSender<Vec<i16>>,
) -> Result<Stream, String> {
    let host = cpal::default_host();
    let wanted_out = state.config.read().audio_output_device.clone();
    let out_dev = wanted_out
        .as_deref()
        .and_then(|name| {
            host.output_devices()
                .ok()?
                .find(|d| d.name().ok().as_deref() == Some(name))
        })
        .or_else(|| host.default_output_device())
        .ok_or_else(|| "No Windows output device for loopback captions".to_string())?;

    let supported = out_dev
        .default_output_config()
        .map_err(|e| format!("Output loopback config unavailable: {}", e))?;
    let sample_format = supported.sample_format();
    let stream_cfg: StreamConfig = supported.into();
    let channels = stream_cfg.channels as usize;
    let src_rate = stream_cfg.sample_rate.0;

    let mut pending_16k = Vec::<f32>::with_capacity(2048);
    let mut utterance = Vec::<i16>::with_capacity(VAD_MAX_SAMPLES);
    let mut in_speech = false;
    let mut silent_chunks = 0usize;

    let err_state = state.clone();
    let err_fn = move |err| {
        err_state.push_log("warn", "captions", format!("Loopback capture error: {}", err));
    };

    let mut on_samples = move |interleaved: &[f32]| {
        downsample_to_16k_mono(interleaved, channels, src_rate, &mut pending_16k);
        while pending_16k.len() >= 320 {
            let chunk: Vec<f32> = pending_16k.drain(..320).collect();
            let rms = compute_rms(&chunk);
            state.set_loopback_rms(rms);

            if rms >= VAD_OPEN_RMS {
                in_speech = true;
                silent_chunks = 0;
            } else if in_speech {
                silent_chunks += 1;
            }

            if in_speech {
                for s in &chunk {
                    utterance.push((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16);
                }
                if silent_chunks >= VAD_SILENCE_CHUNKS || utterance.len() >= VAD_MAX_SAMPLES {
                    if utterance.len() >= VAD_MIN_SAMPLES {
                        let finished = std::mem::take(&mut utterance);
                        let _ = utt_tx.try_send(finished);
                    } else {
                        utterance.clear();
                    }
                    in_speech = false;
                    silent_chunks = 0;
                }
            }
        }
    };

    let stream = match sample_format {
        SampleFormat::F32 => out_dev
            .build_input_stream(&stream_cfg, move |data: &[f32], _| on_samples(data), err_fn, None)
            .map_err(|e| format!("WASAPI loopback build failed: {}", e))?,
        SampleFormat::I16 => out_dev
            .build_input_stream(
                &stream_cfg,
                move |data: &[i16], _| {
                    let buf: Vec<f32> = data.iter().map(|&s| s as f32 / 32768.0).collect();
                    on_samples(&buf);
                },
                err_fn,
                None,
            )
            .map_err(|e| format!("WASAPI loopback build failed: {}", e))?,
        other => return Err(format!("Unsupported loopback format: {:?}", other)),
    };

    stream
        .play()
        .map_err(|e| format!("WASAPI loopback start failed: {}", e))?;
    Ok(stream)
}

#[cfg(not(target_os = "windows"))]
fn start_loopback_listener(
    _state: Arc<BridgeState>,
    _utt_tx: mpsc::SyncSender<Vec<i16>>,
) -> Result<Stream, String> {
    Err("System loopback captions require Windows WASAPI; use Direct Live or Phone Web Live Captions on macOS".to_string())
}

fn run_stt_consumer(state: Arc<BridgeState>, utt_rx: mpsc::Receiver<Vec<i16>>) {
    #[cfg(target_os = "windows")]
    let mut win_worker: Option<WindowsSpeechWorker> = None;

    while let Ok(samples) = utt_rx.recv() {
        let settings = state.caption_settings.read().clone();
        if !settings.visible || settings.stt_mode == "relay_only" {
            continue;
        }

        let wav = encode_pcm16_wav(&samples, TARGET_AUDIO_SAMPLE_RATE);

        // Option A: Ultra-accurate Gemini Flash audio STT (if user configured API key & mode)
        if settings.stt_mode == "gemini_stt" {
            let api_key = state.stt_api_key.read().clone();
            if let Some(key) = api_key.filter(|k| !k.trim().is_empty()) {
                match transcribe_with_gemini_flash(&wav, &key) {
                    Ok(Some(text)) => {
                        state.push_caption("ai", text, true, "gemini-stt");
                        continue;
                    }
                    Ok(None) => continue,
                    Err(err) => {
                        *state.stt_status.write() = format!("Gemini STT error: {}", err);
                        state.push_log("warn", "captions", format!("Gemini STT failed: {}", err));
                    }
                }
            } else {
                *state.stt_status.write() = "Set Gemini API key or switch to Win Local STT".to_string();
                continue;
            }
        }

        // Option B: Built-in offline Windows System.Speech dictation engine (zero API key!)
        #[cfg(target_os = "windows")]
        {
            if win_worker.is_none() {
                match WindowsSpeechWorker::spawn() {
                    Ok(w) => {
                        win_worker = Some(w);
                        *state.stt_status.write() = "Listening (Windows Offline STT)".to_string();
                    }
                    Err(e) => {
                        *state.stt_status.write() = format!("Offline STT unavailable: {}", e);
                        continue;
                    }
                }
            }
            if let Some(ref mut worker) = win_worker {
                match worker.transcribe_wav(&wav) {
                    Ok(Some(text)) => {
                        state.push_caption("ai", text, true, "windows-stt");
                    }
                    Ok(None) => {}
                    Err(_) => {
                        win_worker = None;
                    }
                }
            }
        }
    }
}

/// Persistent headless Windows PowerShell `System.Speech` worker (zero startup lag per utterance).
#[cfg(target_os = "windows")]
struct WindowsSpeechWorker {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    stdout: BufReader<std::process::ChildStdout>,
    temp_path: std::path::PathBuf,
}

#[cfg(target_os = "windows")]
impl WindowsSpeechWorker {
    fn spawn() -> Result<Self, String> {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        const CREATE_NO_WINDOW: u32 = 0x08000000;

        let script = r#"
Add-Type -AssemblyName System.Speech
$engine = New-Object System.Speech.Recognition.SpeechRecognitionEngine
$engine.LoadGrammar((New-Object System.Speech.Recognition.DictationGrammar))
[Console]::Out.WriteLine("READY")
[Console]::Out.Flush()
while ($null -ne ($line = [Console]::In.ReadLine())) {
    if ($line -eq "QUIT") { break }
    $txt = ""
    try {
        $engine.SetInputToWaveFile($line)
        $parts = New-Object System.Collections.Generic.List[string]
        while ($true) {
            $res = $engine.Recognize()
            if ($null -eq $res) { break }
            if ($res.Confidence -ge 0.25 -and -not [string]::IsNullOrWhiteSpace($res.Text)) {
                $parts.Add($res.Text)
            }
        }
        $engine.SetInputToNull()
        $txt = ($parts -join " ").Trim()
    } catch { $txt = "" }
    [Console]::Out.WriteLine("TEXT:" + $txt)
    [Console]::Out.Flush()
}
"#;
        let mut child = Command::new("powershell")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Failed spawning Windows speech worker: {}", e))?;

        let stdin = child.stdin.take().ok_or("Missing worker stdin")?;
        let mut stdout = BufReader::new(child.stdout.take().ok_or("Missing worker stdout")?);
        let mut ready = String::new();
        stdout
            .read_line(&mut ready)
            .map_err(|e| format!("Speech worker handshake failed: {}", e))?;
        if !ready.trim().eq_ignore_ascii_case("READY") {
            let _ = child.kill();
            return Err("Windows Speech recognizer failed to initialize".to_string());
        }

        let temp_path = std::env::temp_dir().join(format!(
            "mirrorbridge_stt_{}.wav",
            std::process::id()
        ));

        Ok(Self {
            child,
            stdin,
            stdout,
            temp_path,
        })
    }

    fn transcribe_wav(&mut self, wav_bytes: &[u8]) -> Result<Option<String>, String> {
        std::fs::write(&self.temp_path, wav_bytes).map_err(|e| e.to_string())?;
        let path_str = self.temp_path.to_string_lossy();
        writeln!(self.stdin, "{}", path_str).map_err(|e| e.to_string())?;
        self.stdin.flush().map_err(|e| e.to_string())?;

        let mut line = String::new();
        self.stdout.read_line(&mut line).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(&self.temp_path);

        if let Some(rest) = line.trim().strip_prefix("TEXT:") {
            let clean = rest.trim();
            if !clean.is_empty() {
                return Ok(Some(clean.to_string()));
            }
        }
        Ok(None)
    }
}

#[cfg(target_os = "windows")]
impl Drop for WindowsSpeechWorker {
    fn drop(&mut self) {
        let _ = writeln!(self.stdin, "QUIT");
        let _ = self.child.kill();
        let _ = std::fs::remove_file(&self.temp_path);
    }
}

/// Lightweight native-TLS HTTPS POST to Gemini Flash for high-accuracy live audio transcription
/// (works identically on Windows and macOS with zero extra HTTP client crate bloat).
fn transcribe_with_gemini_flash(wav_bytes: &[u8], api_key: &str) -> Result<Option<String>, String> {
    use std::io::Read;
    use std::net::TcpStream;

    let body = serde_json::json!({
        "contents": [{
            "parts": [
                { "text": "Transcribe the spoken speech verbatim in plain text. If there is only noise or silence, return an empty string." },
                { "inline_data": { "mime_type": "audio/wav", "data": BASE64.encode(wav_bytes) } }
            ]
        }],
        "generationConfig": { "temperature": 0.0, "maxOutputTokens": 120 }
    })
    .to_string();

    let host = "generativelanguage.googleapis.com";
    let tcp = TcpStream::connect((host, 443)).map_err(|e| e.to_string())?;
    let _ = tcp.set_read_timeout(Some(std::time::Duration::from_secs(6)));
    let _ = tcp.set_write_timeout(Some(std::time::Duration::from_secs(4)));

    let connector = native_tls::TlsConnector::new().map_err(|e| e.to_string())?;
    let mut tls = connector
        .connect(host, tcp)
        .map_err(|e| format!("TLS failed: {}", e))?;

    let req = format!(
        "POST /v1beta/models/gemini-2.0-flash:generateContent?key={} HTTP/1.1\r\n\
         Host: {}\r\n\
         Content-Type: application/json\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\r\n{}",
        api_key.trim(),
        host,
        body.len(),
        body
    );
    tls.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    tls.flush().map_err(|e| e.to_string())?;

    let mut raw_resp = String::new();
    tls.read_to_string(&mut raw_resp).map_err(|e| e.to_string())?;
    let (_, resp_body) = raw_resp
        .split_once("\r\n\r\n")
        .ok_or_else(|| "Malformed HTTPS response".to_string())?;

    // Handle chunked transfer encoding if present
    let json_str = if let Some(start) = resp_body.find('{') {
        if let Some(end) = resp_body.rfind('}') {
            &resp_body[start..=end]
        } else {
            resp_body
        }
    } else {
        resp_body
    };

    let val: serde_json::Value =
        serde_json::from_str(json_str).map_err(|e| format!("JSON parse error: {}", e))?;
    if let Some(err_msg) = val.pointer("/error/message").and_then(|v| v.as_str()) {
        return Err(err_msg.to_string());
    }
    let text = val
        .pointer("/candidates/0/content/parts/0/text")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_valid_pcm16_wav_header() {
        let samples = vec![0i16, 1000, -1000, 500];
        let wav = encode_pcm16_wav(&samples, 16_000);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(wav.len(), 44 + samples.len() * 2);
    }
}
