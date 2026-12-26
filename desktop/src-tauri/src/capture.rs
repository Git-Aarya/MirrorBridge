use crate::protocol::{encode_binary_frame, now_ms, MSG_VIDEO_JPEG};
use crate::state::{BridgeState, LatestFrame};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, RgbaImage};
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use xcap::Monitor;
#[cfg(not(target_os = "macos"))]
use xcap::Window;

const DELTA_GRID_W: usize = 48;
const DELTA_GRID_H: usize = 27;
const DELTA_THRESHOLD: f32 = 1.65;
const KEYFRAME_INTERVAL_MS: u64 = 2000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitorInfo {
    pub id: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub x: i32,
    pub y: i32,
    pub is_primary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowInfo {
    pub id: u32,
    pub title: String,
    pub app_name: String,
    pub width: u32,
    pub height: u32,
}

pub fn list_monitors() -> Result<Vec<MonitorInfo>, String> {
    let monitors = Monitor::all().map_err(|e| format!("Failed to enumerate monitors: {}", e))?;
    let mut out = Vec::with_capacity(monitors.len());
    for (idx, m) in monitors.into_iter().enumerate() {
        let id = m.id().unwrap_or(idx as u32);
        let name = m
            .name()
            .ok()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| format!("Display {}", idx + 1));
        let width = m.width().unwrap_or(1920);
        let height = m.height().unwrap_or(1080);
        let x = m.x().unwrap_or(0);
        let y = m.y().unwrap_or(0);
        let is_primary = m.is_primary().unwrap_or(idx == 0);
        out.push(MonitorInfo {
            id,
            name,
            width,
            height,
            x,
            y,
            is_primary,
        });
    }
    Ok(out)
}

/// Computes a compact luma fingerprint on a 48x27 grid for ultra-fast change detection.
pub fn compute_luma_grid(img: &RgbaImage) -> Vec<u8> {
    let w = img.width() as usize;
    let h = img.height() as usize;
    if w == 0 || h == 0 {
        return vec![0; DELTA_GRID_W * DELTA_GRID_H];
    }
    let raw = img.as_raw();
    let mut grid = Vec::with_capacity(DELTA_GRID_W * DELTA_GRID_H);
    for gy in 0..DELTA_GRID_H {
        let y = (gy * h) / DELTA_GRID_H;
        for gx in 0..DELTA_GRID_W {
            let x = (gx * w) / DELTA_GRID_W;
            let idx = (y * w + x) * 4;
            let r = raw[idx] as u32;
            let g = raw[idx + 1] as u32;
            let b = raw[idx + 2] as u32;
            let luma = ((r * 77 + g * 150 + b * 29) >> 8) as u8;
            grid.push(luma);
        }
    }
    grid
}

/// Mean absolute difference across the sampled luma fingerprint (0.0..=255.0).
pub fn luma_grid_diff(prev: &[u8], curr: &[u8]) -> f32 {
    if prev.len() != curr.len() || prev.is_empty() {
        return 255.0;
    }
    let sum: u64 = prev
        .iter()
        .zip(curr.iter())
        .map(|(&a, &b)| (a as i32 - b as i32).unsigned_abs() as u64)
        .sum();
    sum as f32 / prev.len() as f32
}

pub fn encode_frame_jpeg(
    rgba: RgbaImage,
    max_width: u32,
    quality: u8,
) -> Result<(Vec<u8>, u32, u32), String> {
    let (jpeg, w, h, _) = encode_frame_jpeg_with_grid(rgba, max_width, quality, None)?;
    Ok((jpeg, w, h))
}

pub fn encode_frame_jpeg_with_grid(
    rgba: RgbaImage,
    max_width: u32,
    quality: u8,
    grid: Option<(&str, u8, u8, bool)>,
) -> Result<(Vec<u8>, u32, u32, (f32, f32, f32, f32)), String> {
    let orig_w = rgba.width();
    let orig_h = rgba.height();
    let target_max = max_width.clamp(320, 2560);

    let dyn_img = DynamicImage::ImageRgba8(rgba);
    let resized = if orig_w > target_max {
        let ratio = target_max as f32 / orig_w as f32;
        let new_h = ((orig_h as f32 * ratio).round() as u32).max(2);
        dyn_img.resize_exact(target_max, new_h, FilterType::Triangle)
    } else {
        dyn_img
    };

    let rgb = resized.to_rgb8();
    let (rgb, content_rect) = if let Some((coord_mode, cols, rows, show_banner)) = grid {
        crate::pointer::stamp_reference_grid(&rgb, coord_mode, cols, rows, show_banner)
    } else {
        (rgb, (0.0, 0.0, 1.0, 1.0))
    };
    let out_w = rgb.width();
    let out_h = rgb.height();

    let mut jpeg = Vec::with_capacity((out_w * out_h / 12) as usize);
    let mut encoder = JpegEncoder::new_with_quality(&mut jpeg, quality.clamp(35, 95));
    encoder
        .encode(rgb.as_raw(), out_w, out_h, image::ExtendedColorType::Rgb8)
        .map_err(|e| format!("JPEG encode failed: {}", e))?;

    Ok((jpeg, out_w, out_h, content_rect))
}

pub fn list_windows() -> Result<Vec<WindowInfo>, String> {
    #[cfg(target_os = "macos")]
    {
        return crate::macos::list_windows();
    }
    #[cfg(not(target_os = "macos"))]
    {
        let windows = Window::all().map_err(|e| format!("Failed to enumerate windows: {}", e))?;
        let mut out = Vec::new();
        for window in windows {
            if window.is_minimized().unwrap_or(false) {
                continue;
            }
            let width = window.width().unwrap_or(0);
            let height = window.height().unwrap_or(0);
            if width == 0 || height == 0 {
                continue;
            }
            let title = window.title().unwrap_or_default();
            let app_name = window.app_name().unwrap_or_default();
            if title.trim().is_empty() && app_name.trim().is_empty() {
                continue;
            }
            let Ok(id) = window.id() else {
                continue;
            };
            out.push(WindowInfo {
                id,
                title,
                app_name,
                width,
                height,
            });
        }
        Ok(out)
    }
}

fn capture_selected_window(
    window_id: u32,
    hide_pointer_overlay: bool,
) -> Result<RgbaImage, String> {
    #[cfg(target_os = "macos")]
    {
        if !crate::macos::has_screenshot_manager() {
            return Err(
                "Single window capture needs macOS 14 or later. Choose a display instead."
                    .to_string(),
            );
        }
        return crate::macos::capture_window_image(window_id, hide_pointer_overlay);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = hide_pointer_overlay;
        let windows = Window::all().map_err(|e| format!("Failed to enumerate windows: {}", e))?;
        let window = windows
            .into_iter()
            .find(|w| w.id().ok() == Some(window_id))
            .ok_or_else(|| {
                "The selected window is no longer available. Choose another window or a display."
                    .to_string()
            })?;
        if window.is_minimized().unwrap_or(false) {
            return Err(
                "The selected window is minimized. Restore it or choose another source."
                    .to_string(),
            );
        }
        window
            .capture_image()
            .map_err(|e| format!("Window capture failed: {}", e))
    }
}

fn capture_selected_monitor(
    monitor_id: Option<u32>,
    hide_pointer_overlay: bool,
) -> Result<RgbaImage, String> {
    #[cfg(target_os = "macos")]
    if crate::macos::has_screenshot_manager() {
        return crate::macos::capture_display(monitor_id, hide_pointer_overlay);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = hide_pointer_overlay; // honoured by the OS through window content protection

    let monitors = Monitor::all().map_err(|e| format!("Monitor::all failed: {}", e))?;
    if monitors.is_empty() {
        return Err("No displays detected".to_string());
    }
    let target = if let Some(wanted) = monitor_id {
        monitors
            .into_iter()
            .find(|m| m.id().ok() == Some(wanted))
    } else {
        monitors
            .iter()
            .position(|m| m.is_primary().unwrap_or(false))
            .map(|idx| monitors.into_iter().nth(idx).unwrap())
            .or_else(|| Monitor::all().ok().and_then(|v| v.into_iter().next()))
    };

    let monitor = target.ok_or_else(|| "Selected monitor unavailable".to_string())?;
    monitor
        .capture_image()
        .map_err(|e| format!("Screen capture error: {}", e))
}

pub fn spawn_capture_loop(state: Arc<BridgeState>) {
    tokio::spawn(async move {
        let mut last_grid: Option<Vec<u8>> = None;
        let mut last_sent_ms: u64 = 0;
        let mut last_pointer_rev: u64 = u64::MAX;
        let mut rate_window_start = Instant::now();
        let mut frames_in_window: u64 = 0;
        let mut permission_warned = false;
        let mut last_capture_error: Option<String> = None;

        loop {
            let tick_start = Instant::now();
            let cfg = state.config.read().clone();
            let fps = cfg.fps.clamp(1, 15);
            let frame_interval = Duration::from_millis((1000 / fps) as u64);

            // Update 1-second telemetry rolling stats
            let elapsed = rate_window_start.elapsed();
            if elapsed >= Duration::from_secs(1) {
                let secs = elapsed.as_secs_f32().max(0.001);
                let actual_fps = (frames_in_window as f32) / secs;
                let vbytes = state.video_bytes_window.swap(0, Ordering::Relaxed);
                let abytes = state.audio_bytes_window.swap(0, Ordering::Relaxed);
                let vkbps = (vbytes as f32 * 8.0) / 1000.0 / secs;
                let akbps = (abytes as f32 * 8.0) / 1000.0 / secs;

                state
                    .actual_fps_x10
                    .store((actual_fps * 10.0) as u64, Ordering::Relaxed);
                state
                    .video_kbps_x10
                    .store((vkbps * 10.0) as u64, Ordering::Relaxed);
                state
                    .audio_kbps_x10
                    .store((akbps * 10.0) as u64, Ordering::Relaxed);

                frames_in_window = 0;
                rate_window_start = Instant::now();
            }

            if !state.streaming_active.load(Ordering::Relaxed)
                || cfg.shutter_active
                || cfg.frame_frozen
            {
                tokio::time::sleep(Duration::from_millis(120)).await;
                continue;
            }

            // macOS hands back a wallpaper-only image instead of an error when permission is missing.
            if !state.screen_permission.load(Ordering::Relaxed) {
                if !permission_warned {
                    permission_warned = true;
                    state.push_log(
                        "warn",
                        "capture",
                        "Screen Recording permission is off — allow MirrorBridge in System Settings, then restart it",
                    );
                }
                *state.latest_frame.write() = None;
                last_grid = None;
                tokio::time::sleep(Duration::from_millis(400)).await;
                continue;
            }
            permission_warned = false;

            let monitor_id = cfg.monitor_id;
            let capture_mode = cfg.capture_mode.clone();
            let window_id = cfg.window_id;
            let max_width = cfg.max_width;
            let jpeg_quality = cfg.jpeg_quality;
            let delta_skip = cfg.delta_skip_enabled;
            let prev_grid = last_grid.clone();
            let curr_pointer_rev = state.pointer_frame_rev.load(Ordering::Relaxed);
            let pointer_changed = curr_pointer_rev != last_pointer_rev;
            let force_keyframe =
                pointer_changed || now_ms().saturating_sub(last_sent_ms) >= KEYFRAME_INTERVAL_MS;
            let pointer_grid_opt = {
                let p = state.pointer_settings.read();
                if p.enabled && p.send_grid_to_ai && cfg.capture_mode != "window" {
                    Some((
                        p.coord_mode.clone(),
                        p.grid_density.clone(),
                        p.show_ai_banner,
                    ))
                } else {
                    None
                }
            };

            let (pointer_density, hide_pointer_overlay) = {
                let p = state.pointer_settings.read();
                (p.grid_density.clone(), p.enabled && p.hide_from_capture)
            };
            let result = tokio::task::spawn_blocking(move || {
                let img = if capture_mode == "window" {
                    match window_id {
                        Some(id) => capture_selected_window(id, hide_pointer_overlay)?,
                        None => {
                            return Err("Choose a window to capture, or switch back to a display."
                                .to_string())
                        }
                    }
                } else {
                    capture_selected_monitor(monitor_id, hide_pointer_overlay)?
                };
                let (live_cols, live_rows) = crate::pointer::compute_grid_dimensions(
                    img.width(),
                    img.height(),
                    &pointer_density,
                );
                let curr_grid = compute_luma_grid(&img);
                if delta_skip && !force_keyframe {
                    if let Some(ref prev) = prev_grid {
                        let diff = luma_grid_diff(prev, &curr_grid);
                        if diff < DELTA_THRESHOLD {
                            return Ok::<_, String>((None, curr_grid, (live_cols, live_rows)));
                        }
                    }
                }
                let (jpeg, w, h, content_rect) =
                    if let Some((ref coord_mode, _, show_banner)) = pointer_grid_opt {
                        encode_frame_jpeg_with_grid(
                            img,
                            max_width,
                            jpeg_quality,
                            Some((coord_mode.as_str(), live_cols, live_rows, show_banner)),
                        )?
                    } else {
                        encode_frame_jpeg_with_grid(img, max_width, jpeg_quality, None)?
                    };
                Ok((
                    Some((jpeg, w, h, content_rect)),
                    curr_grid,
                    (live_cols, live_rows),
                ))
            })
            .await;

            match result {
                Ok(Ok((Some((jpeg, w, h, content_rect)), grid, (live_cols, live_rows)))) => {
                    {
                        let mut ps = state.pointer_settings.write();
                        if ps.grid_cols != live_cols || ps.grid_rows != live_rows {
                            ps.grid_cols = live_cols;
                            ps.grid_rows = live_rows;
                        }
                    }
                    *state.last_frame_content_rect.write() = content_rect;
                    last_capture_error = None;
                    last_grid = Some(grid);
                    last_pointer_rev = curr_pointer_rev;
                    let ts = now_ms();
                    last_sent_ms = ts;

                    let frame_len = jpeg.len() as u64;
                    let packet = Arc::new(encode_binary_frame(MSG_VIDEO_JPEG, ts, &jpeg));

                    *state.latest_frame.write() = Some(LatestFrame {
                        jpeg,
                        width: w,
                        height: h,
                        timestamp_ms: ts,
                    });

                    let _ = state.video_tx.send(packet);
                    state.frames_sent.fetch_add(1, Ordering::Relaxed);
                    state
                        .video_bytes_window
                        .fetch_add(frame_len, Ordering::Relaxed);
                    frames_in_window += 1;
                }
                Ok(Ok((None, grid, (live_cols, live_rows)))) => {
                    {
                        let mut ps = state.pointer_settings.write();
                        if ps.grid_cols != live_cols || ps.grid_rows != live_rows {
                            ps.grid_cols = live_cols;
                            ps.grid_rows = live_rows;
                        }
                    }
                    last_capture_error = None;
                    last_grid = Some(grid);
                    state.frames_skipped.fetch_add(1, Ordering::Relaxed);
                }
                Ok(Err(err)) => {
                    if last_capture_error.as_deref() != Some(err.as_str()) {
                        state.push_log("warn", "capture", err.clone());
                        last_capture_error = Some(err);
                    }
                    *state.latest_frame.write() = None;
                    last_grid = None;
                    tokio::time::sleep(Duration::from_millis(750)).await;
                }
                Err(join_err) => {
                    let err = format!("Capture worker panicked: {}", join_err);
                    if last_capture_error.as_deref() != Some(err.as_str()) {
                        state.push_log("error", "capture", err.clone());
                        last_capture_error = Some(err);
                    }
                    *state.latest_frame.write() = None;
                    last_grid = None;
                    tokio::time::sleep(Duration::from_millis(750)).await;
                }
            }

            let spent = tick_start.elapsed();
            if spent < frame_interval {
                tokio::time::sleep(frame_interval - spent).await;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delta_detector_distinguishes_static_and_changed_frames() {
        let frame_a = RgbaImage::from_pixel(320, 180, image::Rgba([20, 24, 32, 255]));
        let frame_b = frame_a.clone();
        let mut frame_c = frame_a.clone();
        for y in 40..140 {
            for x in 40..260 {
                frame_c.put_pixel(x, y, image::Rgba([230, 240, 250, 255]));
            }
        }

        let ga = compute_luma_grid(&frame_a);
        let gb = compute_luma_grid(&frame_b);
        let gc = compute_luma_grid(&frame_c);

        assert_eq!(luma_grid_diff(&ga, &gb), 0.0);
        assert!(luma_grid_diff(&ga, &gc) > 25.0);
    }

    #[test]
    fn jpeg_encoder_resizes_proportionally() {
        let img = RgbaImage::from_pixel(1920, 1080, image::Rgba([30, 144, 255, 255]));
        let (jpeg, w, h) = encode_frame_jpeg(img, 960, 70).unwrap();
        assert_eq!(w, 960);
        assert_eq!(h, 540);
        assert!(jpeg.starts_with(&[0xFF, 0xD8]));
    }
}
