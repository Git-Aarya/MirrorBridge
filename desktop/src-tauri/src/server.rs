use crate::protocol::{
    decode_binary_frame, now_ms, ClientMessage, ServerMessage, MSG_AUDIO_PHONE_AI,
};
use crate::state::{BridgeState, ClientRuntimeStatus, ConnectedClientInfo};
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, State};
use axum::http::header;
use axum::response::{Html, IntoResponse, Json};
use axum::routing::get;
use axum::Router;
use futures_util::{SinkExt, StreamExt};
use mdns_sd::{ServiceDaemon, ServiceInfo};
use qrcode::render::svg;
use qrcode::QrCode;
use serde::Serialize;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use tower_http::cors::CorsLayer;
use uuid::Uuid;

const MOBILE_WEB_HTML: &str = include_str!("../assets/mobile_web.html");

#[derive(Debug, Clone, Serialize)]
pub struct PairingInfo {
    pub lan_ip: String,
    pub port: u16,
    pub pin: String,
    pub web_url: String,
    pub deep_link_uri: String,
    pub usb_ws_url: String,
    pub qr_svg: String,
}

pub fn build_pairing_info(state: &BridgeState) -> PairingInfo {
    let lan_ip = state.lan_ip.read().clone();
    let port = state.port;
    let pin = state.pin.read().clone();
    let web_url = format!("http://{}:{}/?pin={}", lan_ip, port, pin);
    let deep_link_uri = format!(
        "mirrorbridge://connect?host={}&port={}&pin={}&web={}",
        lan_ip, port, pin, web_url
    );
    let usb_ws_url = format!("ws://127.0.0.1:{}/ws", port);

    // Encode direct HTTP URL with embedded PIN so both stock camera apps AND MirrorBridge Mobile work seamlessly
    let qr_svg = QrCode::new(web_url.as_bytes())
        .map(|code| {
            code.render::<svg::Color>()
                .min_dimensions(210, 210)
                .dark_color(svg::Color("#f5f5f7"))
                .light_color(svg::Color("#0f1013"))
                .quiet_zone(true)
                .build()
        })
        .unwrap_or_default();

    PairingInfo {
        lan_ip,
        port,
        pin,
        web_url,
        deep_link_uri,
        usb_ws_url,
        qr_svg,
    }
}

pub fn start_mdns_service(state: Arc<BridgeState>) {
    std::thread::Builder::new()
        .name("mirrorbridge-mdns".into())
        .spawn(move || {
            let Ok(mdns) = ServiceDaemon::new() else {
                state.push_log("warn", "network", "mDNS daemon unavailable (QR & manual connect still work)");
                return;
            };
            let service_type = "_mirrorbridge._tcp.local.";
            let instance_name = format!("MirrorBridge-{}", state.host_name);
            let host_fqdn = format!("{}.local.", state.host_name.replace(' ', "-"));
            let lan_ip = state.lan_ip.read().clone();

            let mut props = HashMap::new();
            props.insert("v".to_string(), "1".to_string());
            props.insert("host".to_string(), state.host_name.clone());
            props.insert("os".to_string(), state.host_os.clone());
            props.insert("port".to_string(), state.port.to_string());

            if let Ok(info) = ServiceInfo::new(
                service_type,
                &instance_name,
                &host_fqdn,
                lan_ip.as_str(),
                state.port,
                props,
            ) {
                if mdns.register(info).is_ok() {
                    state.push_log(
                        "info",
                        "network",
                        format!("Advertising mDNS {} on {}:{}", service_type, lan_ip, state.port),
                    );
                    // Keep daemon alive for lifetime of process
                    loop {
                        std::thread::sleep(Duration::from_secs(60));
                    }
                }
            }
        })
        .ok();
}

pub fn build_router(state: Arc<BridgeState>) -> Router {
    Router::new()
        .route("/", get(serve_mobile_web))
        .route("/health", get(serve_health))
        .route("/ws", get(ws_handler))
        .layer(CorsLayer::permissive())
        .with_state(state)
}

pub fn spawn_bridge_server(state: Arc<BridgeState>) {
    let port = state.port;
    let router = build_router(state.clone());

    tokio::spawn(async move {
        let addr = SocketAddr::from(([0, 0, 0, 0], port));
        match tokio::net::TcpListener::bind(addr).await {
            Ok(listener) => {
                state.push_log(
                    "info",
                    "server",
                    format!("Bridge server listening on http://{}:{} & ws://.../ws", state.lan_ip.read(), port),
                );
                if let Err(e) = axum::serve(
                    listener,
                    router.into_make_service_with_connect_info::<SocketAddr>(),
                )
                .await
                {
                    state.push_log("error", "server", format!("Bridge server error: {}", e));
                }
            }
            Err(e) => {
                state.push_log(
                    "error",
                    "server",
                    format!("Could not bind port {}: {}", port, e),
                );
            }
        }
    });
}

async fn serve_mobile_web() -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Html(MOBILE_WEB_HTML),
    )
}

async fn serve_health(State(state): State<Arc<BridgeState>>) -> impl IntoResponse {
    Json(serde_json::json!({
        "service": "mirrorbridge",
        "version": "0.1.0",
        "host_os": state.host_os,
        "host_name": state.host_name,
        "port": state.port,
        "connected": state.connected_client.read().is_some(),
    }))
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Arc<BridgeState>>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, addr, state))
}

async fn handle_socket(socket: WebSocket, addr: SocketAddr, state: Arc<BridgeState>) {
    let (mut ws_tx, mut ws_rx) = socket.split();

    // Step 1: Expect authenticated Hello within 10 seconds
    let hello_timeout = tokio::time::timeout(Duration::from_secs(10), ws_rx.next()).await;
    let first_msg = match hello_timeout {
        Ok(Some(Ok(Message::Text(txt)))) => txt,
        _ => {
            let _ = ws_tx.close().await;
            return;
        }
    };

    let parsed: ClientMessage = match serde_json::from_str(&first_msg) {
        Ok(m) => m,
        Err(_) => {
            let err = serde_json::to_string(&ServerMessage::AuthErr {
                reason: "invalid_hello".to_string(),
            })
            .unwrap_or_default();
            let _ = ws_tx.send(Message::Text(err)).await;
            let _ = ws_tx.close().await;
            return;
        }
    };

    let (device_name, platform, capabilities) = match parsed {
        ClientMessage::Hello {
            pin,
            device_name,
            platform,
            capabilities,
        } => {
            let expected_pin = state.pin.read().clone();
            if pin.trim() != expected_pin {
                state.push_log(
                    "warn",
                    "security",
                    format!("Rejected connection from {} (invalid PIN)", addr),
                );
                let err = serde_json::to_string(&ServerMessage::AuthErr {
                    reason: "invalid_pin".to_string(),
                })
                .unwrap_or_default();
                let _ = ws_tx.send(Message::Text(err)).await;
                let _ = ws_tx
                    .send(Message::Close(Some(CloseFrame {
                        code: 4001,
                        reason: "invalid_pin".into(),
                    })))
                    .await;
                return;
            }
            (device_name, platform, capabilities)
        }
        _ => {
            let _ = ws_tx.close().await;
            return;
        }
    };

    let session_id = Uuid::new_v4().to_string();
    let via_usb_adb = addr.ip().is_loopback();

    let auth_ok = ServerMessage::AuthOk {
        session_id: session_id.clone(),
        host_name: state.host_name.clone(),
        host_os: state.host_os.clone(),
        config: state.config.read().to_wire(),
    };
    if ws_tx
        .send(Message::Text(serde_json::to_string(&auth_ok).unwrap()))
        .await
        .is_err()
    {
        return;
    }

    // The iOS broadcast extension opens a second, audio-only connection next to the viewer. Keep
    // the viewer as the connected client, and don't send video the extension has no use for.
    let audio_only = !capabilities.screen_viewer && capabilities.audio_playback_capture;
    {
        let mut client = state.connected_client.write();
        match client.as_mut() {
            Some(viewer) if audio_only => viewer.status.audio_capture_active = true,
            _ => {
                *client = Some(ConnectedClientInfo {
                    session_id: session_id.clone(),
                    device_name: device_name.clone(),
                    platform: platform.clone(),
                    remote_addr: addr.to_string(),
                    via_usb_adb,
                    connected_at_ms: now_ms(),
                    capabilities,
                    status: ClientRuntimeStatus::default(),
                });
            }
        }
    }

    state.push_log(
        "info",
        "client",
        format!(
            "Paired {} ({}) via {}",
            device_name,
            platform,
            if via_usb_adb { "USB ADB Tunnel" } else { "LAN Wi-Fi" }
        ),
    );

    // Send latest frame immediately so mobile viewer renders instantly without waiting for screen motion
    if !audio_only && !state.config.read().shutter_active {
        let initial_frame = state.latest_frame.read().as_ref().map(|f| {
            crate::protocol::encode_binary_frame(
                crate::protocol::MSG_VIDEO_JPEG,
                f.timestamp_ms,
                &f.jpeg,
            )
        });
        if let Some(frame) = initial_frame {
            let _ = ws_tx.send(Message::Binary(frame)).await;
        }
    }

    let mut video_rx = state.video_tx.subscribe();
    let mut mic_rx = state.pc_mic_tx.subscribe();
    let mut ctrl_rx = state.control_tx.subscribe();
    let mut last_rx_ms = now_ms();
    let mut ping_interval = tokio::time::interval(Duration::from_secs(2));

    loop {
        tokio::select! {
            _ = ping_interval.tick() => {
                if now_ms().saturating_sub(last_rx_ms) > 15_000 {
                    state.push_log("warn", "server", "Mobile heartbeat timed out");
                    break;
                }
                let ping = ServerMessage::Ping { ts_ms: now_ms() };
                if let Ok(txt) = serde_json::to_string(&ping) {
                    if ws_tx.send(Message::Text(txt)).await.is_err() {
                        break;
                    }
                }
            }
            v = video_rx.recv(), if !audio_only => {
                match v {
                    Ok(frame) => {
                        if ws_tx.send(Message::Binary((*frame).clone())).await.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
            a = mic_rx.recv(), if !audio_only => {
                match a {
                    Ok(chunk) => {
                        if ws_tx.send(Message::Binary((*chunk).clone())).await.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
            c = ctrl_rx.recv() => {
                match c {
                    Ok(txt) => {
                        if ws_tx.send(Message::Text(txt)).await.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
            incoming = ws_rx.next() => {
                if let Some(Ok(_)) = &incoming {
                    last_rx_ms = now_ms();
                }
                match incoming {
                    Some(Ok(Message::Ping(payload))) => {
                        if ws_tx.send(Message::Pong(payload)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Binary(bin))) => {
                        if let Ok((msg_type, _ts, payload)) = decode_binary_frame(&bin) {
                            if msg_type == MSG_AUDIO_PHONE_AI {
                                state.push_incoming_voice_pcm16(payload);
                                state.audio_rx_packets.fetch_add(1, Ordering::Relaxed);
                                state.audio_bytes_window.fetch_add(payload.len() as u64, Ordering::Relaxed);
                            }
                        }
                    }
                    Some(Ok(Message::Text(txt))) => {
                        if let Ok(msg) = serde_json::from_str::<ClientMessage>(&txt) {
                            match msg {
                                ClientMessage::Ping { ts_ms } => {
                                    let pong = ServerMessage::Pong { ts_ms };
                                    if let Ok(p) = serde_json::to_string(&pong) {
                                        let _ = ws_tx.send(Message::Text(p)).await;
                                    }
                                }
                                ClientMessage::Pong { ts_ms } => {
                                    let rtt = now_ms().saturating_sub(ts_ms);
                                    state.rtt_ms.store(rtt, Ordering::Relaxed);
                                }
                                ClientMessage::ClientStatus {
                                    audio_capture_active,
                                    youtube_excluded,
                                    lsposed_connected,
                                    pip_active,
                                    target_app,
                                } => {
                                    if let Some(ref mut c) = *state.connected_client.write() {
                                        if c.session_id == session_id {
                                            c.status = ClientRuntimeStatus {
                                                audio_capture_active,
                                                youtube_excluded,
                                                lsposed_connected,
                                                pip_active,
                                                target_app,
                                            };
                                        }
                                    }
                                }
                                ClientMessage::Caption {
                                    speaker,
                                    text,
                                    is_final,
                                } => {
                                    state.push_caption(speaker, text, is_final, "phone");
                                }
                                ClientMessage::Hello { .. } => {}
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Err(_)) => break,
                    _ => {}
                }
            }
        }
    }

    // Clear connected client if it is still this session
    {
        let mut guard = state.connected_client.write();
        if guard.as_ref().map(|c| c.session_id.as_str()) == Some(session_id.as_str()) {
            *guard = None;
            state.rtt_ms.store(0, Ordering::Relaxed);
        } else if audio_only {
            if let Some(viewer) = guard.as_mut() {
                viewer.status.audio_capture_active = false;
            }
        }
    }
    state.push_log("info", "client", format!("Disconnected {}", device_name));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{encode_binary_frame, MSG_AUDIO_PHONE_AI, MSG_VIDEO_JPEG};
    use tokio_tungstenite::tungstenite::Message as TMsg;

    #[tokio::test]
    async fn end_to_end_ws_auth_video_and_audio_bridge() {
        let state = BridgeState::new(0);
        *state.pin.write() = "654321".to_string();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = build_router(state.clone());

        tokio::spawn(async move {
            let _ = axum::serve(
                listener,
                router.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await;
        });

        let ws_url = format!("ws://{}/ws", addr);

        // 1. Verify bad PIN gets rejected with auth_err
        let (mut bad_ws, _) = tokio_tungstenite::connect_async(&ws_url).await.unwrap();
        bad_ws
            .send(TMsg::Text(
                r#"{"type":"hello","pin":"000000","device_name":"BadPhone","platform":"android"}"#
                    .into(),
            ))
            .await
            .unwrap();
        let reply = bad_ws.next().await.unwrap().unwrap().into_text().unwrap();
        assert!(reply.contains("invalid_pin"));

        // 2. Verify valid PIN authenticates and transfers binary video & audio frames
        let (mut ws, _) = tokio_tungstenite::connect_async(&ws_url).await.unwrap();
        ws.send(TMsg::Text(
            r#"{"type":"hello","pin":"654321","device_name":"PixelTest","platform":"android"}"#
                .into(),
        ))
        .await
        .unwrap();
        let auth_reply = ws.next().await.unwrap().unwrap().into_text().unwrap();
        assert!(auth_reply.contains("auth_ok"));

        // Push a video frame from PC -> Phone
        let sample_jpeg = vec![0xFF, 0xD8, 0xAA, 0xBB, 0xFF, 0xD9];
        let _ = state.video_tx.send(Arc::new(encode_binary_frame(
            MSG_VIDEO_JPEG,
            123456,
            &sample_jpeg,
        )));

        // Receive video frame on client (skipping ping if interleaved)
        let mut got_video = false;
        for _ in 0..4 {
            if let Some(Ok(TMsg::Binary(bin))) = ws.next().await {
                let (t, ts, payload) = decode_binary_frame(&bin).unwrap();
                if t == MSG_VIDEO_JPEG {
                    assert_eq!(ts, 123456);
                    assert_eq!(payload, sample_jpeg.as_slice());
                    got_video = true;
                    break;
                }
            }
        }
        assert!(got_video, "client should receive pushed JPEG frame");

        // Send phone AI voice PCM16 back to PC headset ring buffer
        let fake_voice: Vec<u8> = [1200i16, -1200i16, 2400i16, -2400i16]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        ws.send(TMsg::Binary(encode_binary_frame(
            MSG_AUDIO_PHONE_AI,
            999,
            &fake_voice,
        )))
        .await
        .unwrap();

        tokio::time::sleep(Duration::from_millis(80)).await;
        assert_eq!(state.audio_rx_packets.load(Ordering::Relaxed), 1);
        assert_eq!(state.phone_audio_ring.lock().len(), 4);

        // Send live caption from phone Accessibility relay -> desktop overlay state
        ws.send(TMsg::Text(
            r#"{"type":"caption","speaker":"ai","text":"Check line 42 in main.rs","is_final":false}"#
                .into(),
        ))
        .await
        .unwrap();
        tokio::time::sleep(Duration::from_millis(60)).await;
        let snap = state.caption_snapshot();
        assert_eq!(snap.entries.len(), 1);
        assert_eq!(snap.entries[0].text, "Check line 42 in main.rs");

        // Enable Pointer Mode & verify coordinate directive creates highlight AND strips cleanly from captions
        state.pointer_settings.write().enabled = true;
        ws.send(TMsg::Text(
            r#"{"type":"caption","speaker":"ai","text":"Tap Save [[C4 \"Save\"]] now.","is_final":true}"#
                .into(),
        ))
        .await
        .unwrap();
        tokio::time::sleep(Duration::from_millis(60)).await;
        let cap_after = state.caption_snapshot();
        assert_eq!(cap_after.entries.last().unwrap().text, "Tap Save now.");
        let ptr_snap = state.pointer_snapshot();
        assert_eq!(ptr_snap.highlights.len(), 1);
        assert_eq!(ptr_snap.highlights[0].raw_key, "C4");
        assert_eq!(ptr_snap.highlights[0].label, "Save");

        // Verify streaming spoken cue ("Okay, point at" -> "Okay, point at H3.") creates H3 highlight
        // AND clears the partial coordinate chatter from captions completely
        ws.send(TMsg::Text(
            r#"{"type":"caption","speaker":"ai","text":"Okay, point at","is_final":false}"#.into(),
        ))
        .await
        .unwrap();
        tokio::time::sleep(Duration::from_millis(40)).await;
        ws.send(TMsg::Text(
            r#"{"type":"caption","speaker":"ai","text":"Okay, point at H3.","is_final":true}"#
                .into(),
        ))
        .await
        .unwrap();
        tokio::time::sleep(Duration::from_millis(60)).await;
        let cap_final = state.caption_snapshot();
        assert_eq!(cap_final.entries.last().unwrap().text, "Tap Save now.");
        let ptr_after = state.pointer_snapshot();
        assert!(ptr_after.highlights.iter().any(|h| h.raw_key == "H3"));
    }

    #[tokio::test]
    async fn ios_audio_connection_keeps_the_viewer_paired() {
        let state = BridgeState::new(0);
        *state.pin.write() = "654321".to_string();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ws_url = format!("ws://{}/ws", listener.local_addr().unwrap());
        let router = build_router(state.clone());
        tokio::spawn(async move {
            let _ = axum::serve(
                listener,
                router.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await;
        });

        let hello = |name: &str, viewer: bool| {
            TMsg::Text(format!(
                r#"{{"type":"hello","pin":"654321","device_name":"{name}","platform":"ios","capabilities":{{"screen_viewer":{viewer},"audio_playback_capture":true}}}}"#
            ))
        };
        let client = || state.connected_client.read().clone();

        let (mut viewer, _) = tokio_tungstenite::connect_async(&ws_url).await.unwrap();
        viewer.send(hello("Viewer", true)).await.unwrap();
        viewer.next().await.unwrap().unwrap();
        let (mut audio, _) = tokio_tungstenite::connect_async(&ws_url).await.unwrap();
        audio.send(hello("Audio", false)).await.unwrap();
        audio.next().await.unwrap().unwrap();
        tokio::time::sleep(Duration::from_millis(80)).await;
        let paired = client().unwrap();
        assert_eq!(paired.device_name, "Viewer");
        assert!(paired.status.audio_capture_active);

        // Video goes to the viewer only, and the extension's audio reaches the headset buffer.
        let frame = encode_binary_frame(MSG_VIDEO_JPEG, 1, &[0xFF, 0xD8]);
        let _ = state.video_tx.send(Arc::new(frame));
        audio
            .send(TMsg::Binary(encode_binary_frame(MSG_AUDIO_PHONE_AI, 1, &[1, 0, 2, 0])))
            .await
            .unwrap();
        let mut audio_got_video = false;
        while let Ok(Some(Ok(msg))) =
            tokio::time::timeout(Duration::from_millis(200), audio.next()).await
        {
            audio_got_video |= matches!(msg, TMsg::Binary(_));
        }
        assert!(!audio_got_video);
        assert_eq!(state.phone_audio_ring.lock().len(), 2);

        audio.close(None).await.unwrap();
        tokio::time::sleep(Duration::from_millis(80)).await;
        let paired = client().expect("stopping audio must not unpair the viewer");
        assert_eq!(paired.device_name, "Viewer");
        assert!(!paired.status.audio_capture_active);
    }
}
