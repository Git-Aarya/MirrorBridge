//! macOS-only glue: privacy permissions (TCC), ScreenCaptureKit still capture, and a small watcher
//! that reacts to permission grants and audio devices (AirPods, Bluetooth headsets) appearing.
//!
//! Why this exists: without Screen Recording permission, the legacy CoreGraphics call used by `xcap`
//! does NOT fail. It returns a full-size image holding only the wallpaper and our own windows, which
//! looks like "MirrorBridge only mirrors itself". Always check permission before capturing.

use crate::capture::WindowInfo;
use crate::state::BridgeState;
use block2::RcBlock;
use image::RgbaImage;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, Bool};
use objc2::AnyThread;
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use objc2_core_graphics::{
    CGDataProvider, CGImage, CGMainDisplayID, CGPreflightScreenCaptureAccess,
    CGRequestScreenCaptureAccess,
};
use objc2_foundation::{NSArray, NSError};
use objc2_screen_capture_kit::{
    SCContentFilter, SCScreenshotManager, SCShareableContent, SCStreamConfiguration, SCWindow,
};
use parking_lot::Mutex;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

const SCK_TIMEOUT: Duration = Duration::from_secs(5);
/// Display filters are live (new windows appear in them), so the window list only needs a slow refresh.
const FILTER_TTL: Duration = Duration::from_secs(2);

pub fn screen_capture_allowed() -> bool {
    CGPreflightScreenCaptureAccess()
}

/// Shows the system prompt the first time, and lists the app under Screen Recording in System Settings.
pub fn request_screen_capture() -> bool {
    CGRequestScreenCaptureAccess()
}

pub fn microphone_permission() -> &'static str {
    let Some(audio) = (unsafe { AVMediaTypeAudio }) else {
        return "unknown";
    };
    match unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio) } {
        AVAuthorizationStatus::Authorized => "granted",
        AVAuthorizationStatus::NotDetermined => "not_determined",
        _ => "denied",
    }
}

pub fn request_microphone() {
    if let Some(audio) = unsafe { AVMediaTypeAudio } {
        let done = RcBlock::new(|_granted: Bool| {});
        unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(audio, &done) };
    }
}

/// Opens one known System Settings page. Only fixed identifiers are accepted.
pub fn open_settings(pane: &str) -> Result<(), String> {
    let url = match pane {
        "screen" => "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
        "microphone" => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
        }
        "airplay" => "x-apple.systempreferences:com.apple.AirDrop-Handoff-Settings.extension",
        "bluetooth" => "x-apple.systempreferences:com.apple.BluetoothSettings",
        other => return Err(format!("Unknown settings page: {}", other)),
    };
    let status = std::process::Command::new("/usr/bin/open")
        .arg(url)
        .status()
        .map_err(|e| format!("Could not open System Settings: {}", e))?;
    if status.success() {
        Ok(())
    } else {
        Err("Could not open System Settings".to_string())
    }
}

/// `SCScreenshotManager` needs macOS 14; older systems keep using the `xcap` path.
pub fn has_screenshot_manager() -> bool {
    AnyClass::get(c"SCScreenshotManager").is_some()
}

struct CachedFilter {
    filter: Retained<SCContentFilter>,
    display_id: u32,
    is_window: bool,
    hide_pointer_overlay: bool,
    created: Instant,
}
// SCContentFilter is immutable once built and is only touched while the mutex is held.
unsafe impl Send for CachedFilter {}

struct SendContent(Retained<SCShareableContent>);
// Handed over exactly once from the completion queue to the waiting thread.
unsafe impl Send for SendContent {}

static FILTER: Mutex<Option<CachedFilter>> = Mutex::new(None);

fn describe(err: *mut NSError) -> String {
    match unsafe { err.as_ref() } {
        Some(e) => e.localizedDescription().to_string(),
        None => "unknown error".to_string(),
    }
}

fn shareable_content() -> Result<Retained<SCShareableContent>, String> {
    let (tx, rx) = mpsc::channel();
    let handler = RcBlock::new(move |content: *mut SCShareableContent, err: *mut NSError| {
        let res = unsafe { Retained::retain(content) }
            .map(SendContent)
            .ok_or_else(|| describe(err));
        let _ = tx.send(res);
    });
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
            false, true, &handler,
        );
    }
    let content = rx
        .recv_timeout(SCK_TIMEOUT)
        .map_err(|_| "ScreenCaptureKit did not list displays in time".to_string())??
        .0;
    Ok(content)
}

fn build_filter(
    display_id: u32,
    is_window: bool,
    hide_pointer_overlay: bool,
) -> Result<Retained<SCContentFilter>, String> {
    let content = shareable_content()?;
    if is_window {
        let windows = unsafe { content.windows() };
        let window = windows
            .iter()
            .find(|w| unsafe { w.windowID() } == display_id)
            .ok_or_else(|| {
                "The selected window is no longer available. Choose another window or a display."
                    .to_string()
            })?;
        if !unsafe { window.isOnScreen() } {
            return Err(
                "The selected window is minimized or hidden. Restore it or choose another source."
                    .to_string(),
            );
        }
        return Ok(unsafe {
            SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), &window)
        });
    }
    unsafe {
        let displays = content.displays();
        let main_id = CGMainDisplayID();
        let display = displays
            .iter()
            .find(|d| d.displayID() == display_id)
            .or_else(|| displays.iter().find(|d| d.displayID() == main_id))
            .or_else(|| displays.iter().next())
            .ok_or_else(|| "No displays detected".to_string())?;

        // ScreenCaptureKit ignores NSWindow.sharingType, so content protection alone no longer hides
        // the pointer overlay. Leave it out of the capture explicitly.
        let hidden: Vec<Retained<SCWindow>> = if hide_pointer_overlay {
            content
                .windows()
                .iter()
                .filter(|w| {
                    w.title().map(|t| t.to_string()).as_deref()
                        == Some(crate::pointer::POINTER_WINDOW_TITLE)
                })
                .collect()
        } else {
            Vec::new()
        };
        Ok(SCContentFilter::initWithDisplay_excludingWindows(
            SCContentFilter::alloc(),
            &display,
            &NSArray::from_retained_slice(&hidden),
        ))
    }
}

pub fn list_windows() -> Result<Vec<WindowInfo>, String> {
    let content = shareable_content()?;
    let windows = unsafe { content.windows() };
    let mut out = Vec::new();
    for window in windows.iter() {
        let (id, title, app_name, frame, on_screen, layer) = unsafe {
            (
                window.windowID(),
                window.title().map(|t| t.to_string()).unwrap_or_default(),
                window
                    .owningApplication()
                    .map(|a| a.applicationName().to_string())
                    .unwrap_or_default(),
                window.frame(),
                window.isOnScreen(),
                window.windowLayer(),
            )
        };
        if !on_screen || layer != 0 || frame.size.width <= 0.0 || frame.size.height <= 0.0 {
            continue;
        }
        if title.trim().is_empty() && app_name.trim().is_empty() {
            continue;
        }
        out.push(WindowInfo {
            id,
            title,
            app_name,
            width: frame.size.width.round() as u32,
            height: frame.size.height.round() as u32,
        });
    }
    Ok(out)
}

pub fn capture_window_image(
    window_id: u32,
    hide_pointer_overlay: bool,
) -> Result<RgbaImage, String> {
    capture_source(window_id, true, hide_pointer_overlay)
}

/// Captures a whole display, at native pixel resolution, including every app's windows.
pub fn capture_display(
    monitor_id: Option<u32>,
    hide_pointer_overlay: bool,
) -> Result<RgbaImage, String> {
    let display_id = monitor_id.unwrap_or_else(|| CGMainDisplayID());
    capture_source(display_id, false, hide_pointer_overlay)
}

fn capture_source(
    display_id: u32,
    is_window: bool,
    hide_pointer_overlay: bool,
) -> Result<RgbaImage, String> {
    let mut cache = FILTER.lock();
    let reusable = cache.as_ref().is_some_and(|c| {
        c.display_id == display_id
            && c.is_window == is_window
            && c.hide_pointer_overlay == hide_pointer_overlay
            && c.created.elapsed() < FILTER_TTL
    });
    if !reusable {
        *cache = None;
        *cache = Some(CachedFilter {
            filter: build_filter(display_id, is_window, hide_pointer_overlay)?,
            display_id,
            is_window,
            hide_pointer_overlay,
            created: Instant::now(),
        });
    }
    let filter = &cache.as_ref().expect("filter was just cached").filter;

    let (tx, rx) = mpsc::channel();
    let handler = RcBlock::new(move |img: *mut CGImage, err: *mut NSError| {
        let res = match unsafe { img.as_ref() } {
            Some(i) => cgimage_to_rgba(i),
            None => Err(describe(err)),
        };
        let _ = tx.send(res);
    });
    unsafe {
        let rect = filter.contentRect();
        let scale = f64::from(filter.pointPixelScale());
        let cfg = SCStreamConfiguration::new();
        cfg.setWidth((rect.size.width * scale).round() as usize);
        cfg.setHeight((rect.size.height * scale).round() as usize);
        cfg.setShowsCursor(true);
        SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
            filter,
            &cfg,
            Some(&handler),
        );
    }
    let result = rx
        .recv_timeout(SCK_TIMEOUT)
        .unwrap_or_else(|_| Err("ScreenCaptureKit did not return a frame in time".to_string()));
    if result.is_err() {
        *cache = None; // display unplugged, resolution changed, or permission revoked
    }
    result
}

fn cgimage_to_rgba(img: &CGImage) -> Result<RgbaImage, String> {
    let width = CGImage::width(Some(img));
    let height = CGImage::height(Some(img));
    let stride = CGImage::bytes_per_row(Some(img));
    let provider = CGImage::data_provider(Some(img));
    let data = CGDataProvider::data(provider.as_deref())
        .ok_or_else(|| "Captured frame had no pixel data".to_string())?
        .to_vec();
    bgra_to_rgba(&data, width, height, stride)
}

/// Drops row padding and converts BGRA to opaque RGBA.
fn bgra_to_rgba(
    data: &[u8],
    width: usize,
    height: usize,
    stride: usize,
) -> Result<RgbaImage, String> {
    let row_len = width * 4;
    if width == 0 || height == 0 || stride < row_len || data.len() < stride * (height - 1) + row_len
    {
        return Err("Captured frame had an unexpected pixel layout".to_string());
    }
    let mut out = Vec::with_capacity(row_len * height);
    for y in 0..height {
        let start = y * stride;
        for px in data[start..start + row_len].chunks_exact(4) {
            out.extend_from_slice(&[px[2], px[1], px[0], 255]);
        }
    }
    RgbaImage::from_raw(width as u32, height as u32, out)
        .ok_or_else(|| "Captured frame had an unexpected size".to_string())
}

/// Requests permissions at launch, then keeps permission state and audio routing current.
/// `reconfigure_audio` runs when mic access is granted, or when the input/output device MirrorBridge
/// should be using changes (e.g. a Bluetooth headset connects after launch).
pub fn spawn_watcher(state: Arc<BridgeState>, reconfigure_audio: impl Fn() + Send + 'static) {
    std::thread::Builder::new()
        .name("mirrorbridge-macos".into())
        .spawn(move || {
            if !screen_capture_allowed() {
                request_screen_capture();
            }
            if microphone_permission() == "not_determined" {
                request_microphone();
            }

            let mut last_mic = state.mic_permission.read().clone();
            let mut last_topo = crate::audio::resolved_audio_topology(&state.config.read().clone());
            loop {
                std::thread::sleep(Duration::from_secs(2));

                let allowed = screen_capture_allowed();
                if state.screen_permission.swap(allowed, Ordering::Relaxed) != allowed {
                    state.push_log(
                        if allowed { "info" } else { "warn" },
                        "capture",
                        if allowed {
                            "Screen Recording permission granted — mirroring the full display"
                        } else {
                            "Screen Recording permission was turned off"
                        },
                    );
                }

                let mut restart_audio = false;
                let mic = microphone_permission();
                if mic != last_mic {
                    restart_audio = mic == "granted";
                    last_mic = mic.to_string();
                    *state.mic_permission.write() = last_mic.clone();
                }

                let topo = crate::audio::resolved_audio_topology(&state.config.read().clone());
                let routing_changed = topo.input != last_topo.input
                    || topo.output != last_topo.output
                    || topo.passthrough != last_topo.passthrough;
                let list_changed = topo.input_count != last_topo.input_count
                    || topo.output_count != last_topo.output_count;

                if list_changed || routing_changed {
                    state.audio_device_rev.fetch_add(1, Ordering::Relaxed);
                }
                if routing_changed {
                    state.push_log(
                        "info",
                        "audio",
                        format!(
                            "Audio devices changed — mic: {}, output: {}{}",
                            topo.input.as_deref().unwrap_or("none"),
                            topo.output.as_deref().unwrap_or("none"),
                            topo.passthrough
                                .as_deref()
                                .map(|p| format!(", pass-through: {}", p))
                                .unwrap_or_default()
                        ),
                    );
                    restart_audio = true;
                }
                last_topo = topo;
                if restart_audio {
                    reconfigure_audio();
                }
            }
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bgra_rows_are_unpadded_and_swapped() {
        // 1x2 image with 4 bytes of padding per row
        let data = [1, 2, 3, 0, 9, 9, 9, 9, 4, 5, 6, 0, 9, 9, 9, 9];
        let img = bgra_to_rgba(&data, 1, 2, 8).unwrap();
        assert_eq!(img.as_raw(), &[3, 2, 1, 255, 6, 5, 4, 255]);
        assert!(bgra_to_rgba(&data, 4, 2, 8).is_err());
        assert!(bgra_to_rgba(&[], 0, 0, 0).is_err());
    }

    #[test]
    fn settings_pages_are_allowlisted() {
        assert!(open_settings("https://example.com").is_err());
    }

    /// With permission this must yield a native-size frame; without it, a clear error rather than a
    /// wallpaper-only image.
    #[test]
    fn capture_never_silently_returns_a_partial_screen() {
        if !has_screenshot_manager() {
            return;
        }
        match capture_display(None, false) {
            Ok(img) => {
                assert!(screen_capture_allowed());
                assert!(img.width() > 0 && img.height() > 0);
            }
            Err(e) => assert!(!e.is_empty()),
        }
    }
}
