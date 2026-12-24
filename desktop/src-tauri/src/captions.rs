use crate::state::{BridgeState, CaptionOverlaySettings};
use std::sync::Arc;
use tauri::{AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

const OVERLAY_WINDOW_LABEL: &str = "caption-overlay";

/// Shows or hides the optional always-on-top draggable floating PC captions overlay window.
/// Captions arrive directly as exact text from the Android app (Gemini/ChatGPT Accessibility relay),
/// Direct Live mode, or optional mobile web relay — zero local STT overhead.
pub fn set_overlay_visibility(
    app: &AppHandle,
    state: &Arc<BridgeState>,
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
            .inner_size(580.0, 112.0)
            .min_inner_size(260.0, 64.0)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(true)
            .build()
            .map_err(|e| format!("Failed to create caption overlay window: {}", e))?;

            // Place cleanly near bottom-center of primary monitor above taskbar
            if let Ok(Some(mon)) = win.primary_monitor() {
                let mon_size = mon.size();
                let mon_pos = mon.position();
                let scale = mon.scale_factor();
                let win_w = (580.0 * scale) as i32;
                let win_h = (112.0 * scale) as i32;
                let x = mon_pos.x + ((mon_size.width as i32 - win_w) / 2).max(0);
                let y = mon_pos.y + (mon_size.height as i32 - win_h - (76.0 * scale) as i32).max(20);
                let _ = win.set_position(PhysicalPosition::new(x, y));
            }
        }
        state.caption_settings.write().visible = true;
        state.push_log("info", "captions", "Floating caption overlay enabled");
    } else {
        if let Some(win) = app.get_webview_window(OVERLAY_WINDOW_LABEL) {
            let _ = win.hide();
        }
        state.caption_settings.write().visible = false;
        state.push_log("info", "captions", "Floating caption overlay hidden");
    }

    Ok(state.caption_settings.read().clone())
}
