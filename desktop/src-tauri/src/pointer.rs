use crate::protocol::{encode_binary_frame, now_ms, MSG_AUDIO_PC_MIC, TARGET_AUDIO_SAMPLE_RATE};
use crate::state::{BridgeState, PointerHighlight, PointerSettings};
use image::RgbImage;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};
use xcap::Monitor;

pub const POINTER_WINDOW_LABEL: &str = "pointer-overlay";
const CHUNK_SAMPLES_16K: usize = 320; // 20 ms @ 16 kHz mono

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedDirective {
    pub x: f32,      // normalized 0.0..=1.0 (top-left of highlight box)
    pub y: f32,      // normalized 0.0..=1.0
    pub width: f32,  // normalized 0.0..=1.0
    pub height: f32, // normalized 0.0..=1.0
    pub label: String,
    pub style: String, // "box" | "ring"
    pub raw_key: String,
}

#[derive(Debug, Clone)]
pub struct FilteredCaption {
    pub clean_text: String,
    pub directives: Vec<ParsedDirective>,
}

/// Computes dynamic grid `(cols, rows)` cleanly adapted to any screen aspect ratio
/// (16:9, 16:10, 21:9 ultrawide, 4:3, portrait) so each grid cell stays roughly square.
pub fn compute_grid_dimensions(width: u32, height: u32) -> (u8, u8) {
    if width == 0 || height == 0 {
        return (10, 6);
    }
    let aspect = width as f32 / height as f32;
    if aspect >= 1.0 {
        let rows: u8 = 6;
        let cols = ((rows as f32) * aspect).round().clamp(6.0, 16.0) as u8;
        (cols, rows)
    } else {
        let cols: u8 = 6;
        let rows = ((cols as f32) / aspect).round().clamp(6.0, 12.0) as u8;
        (cols, rows)
    }
}

pub fn col_letter(col_idx: u8) -> char {
    (b'A' + col_idx.min(25)) as char
}

/// Generates dynamic, concise priming instructions tailored to the active monitor's grid.
pub fn build_priming_prompt(cols: u8, rows: u8) -> String {
    let last_col = col_letter(cols.saturating_sub(1));
    format!(
        "Pointer mode is active. My screen has a faint reference grid labeled A through {} across the top and 1 through {} down the left side. \
         Whenever you tell me where to click, type, or look, include the grid tag in double brackets like [[C4]] for a single cell or [[B2:D3]] for an area, followed by a short clear instruction. \
         Keep answers brief and always include the double-bracket grid tag when pointing at something. Say Ready when you understand.",
        last_col, rows
    )
}

/// Parses a single grid cell like `C4` into `(col_idx, row_idx)` (0-based).
fn parse_grid_cell(token: &str, cols: u8, rows: u8) -> Option<(u8, u8)> {
    let t = token.trim().to_ascii_uppercase();
    let bytes = t.as_bytes();
    if bytes.len() < 2 || bytes.len() > 3 {
        return None;
    }
    if !bytes[0].is_ascii_uppercase() {
        return None;
    }
    let col = bytes[0] - b'A';
    if col >= cols {
        return None;
    }
    let row_num: u8 = t[1..].parse().ok()?;
    if row_num == 0 || row_num > rows {
        return None;
    }
    Some((col, row_num - 1))
}

fn grid_box_directive(
    c1: u8,
    r1: u8,
    c2: u8,
    r2: u8,
    cols: u8,
    rows: u8,
    label: String,
) -> ParsedDirective {
    let min_c = c1.min(c2);
    let max_c = c1.max(c2);
    let min_r = r1.min(r2);
    let max_r = r1.max(r2);

    let x = min_c as f32 / cols as f32;
    let y = min_r as f32 / rows as f32;
    let w = (max_c - min_c + 1) as f32 / cols as f32;
    let h = (max_r - min_r + 1) as f32 / rows as f32;
    let is_single = min_c == max_c && min_r == max_r;
    let raw_key = if is_single {
        format!("{}{}", col_letter(min_c), min_r + 1)
    } else {
        format!(
            "{}{}:{}{}",
            col_letter(min_c),
            min_r + 1,
            col_letter(max_c),
            max_r + 1
        )
    };
    ParsedDirective {
        x,
        y,
        width: w,
        height: h,
        label,
        style: if is_single {
            "ring".to_string()
        } else {
            "box".to_string()
        },
        raw_key,
    }
}

/// Parses bracket body like `C4`, `B2:D3 "Save"`, `45, 72`, `450, 720, 120, 60 "Click"`.
fn parse_bracket_body(body: &str, cols: u8, rows: u8) -> Option<ParsedDirective> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Optional label in quotes ("Click Save") or after pipe (`C4 | Click Save`)
    let (coord_part, label) = if let Some(q1) = trimmed.find('"') {
        let rest = &trimmed[q1 + 1..];
        if let Some(q2) = rest.find('"') {
            (trimmed[..q1].trim(), rest[..q2].trim().to_string())
        } else {
            (trimmed, String::new())
        }
    } else if let Some((left, right)) = trimmed.split_once('|') {
        (left.trim(), right.trim().to_string())
    } else {
        (trimmed, String::new())
    };

    // Strip optional prefix like `POINT:` or `BOX:` or `CELL:`
    let coord_clean = coord_part
        .strip_prefix("POINT:")
        .or_else(|| coord_part.strip_prefix("point:"))
        .or_else(|| coord_part.strip_prefix("BOX:"))
        .or_else(|| coord_part.strip_prefix("box:"))
        .or_else(|| coord_part.strip_prefix("CELL:"))
        .or_else(|| coord_part.strip_prefix("cell:"))
        .unwrap_or(coord_part)
        .trim();

    // 1. Grid cell range: `B2:D3`, `B2-D3`, `B2 to D3`
    for sep in [":", "-", " to ", " TO "] {
        if let Some((a, b)) = coord_clean.split_once(sep) {
            if let (Some((c1, r1)), Some((c2, r2))) =
                (parse_grid_cell(a, cols, rows), parse_grid_cell(b, cols, rows))
            {
                return Some(grid_box_directive(c1, r1, c2, r2, cols, rows, label));
            }
        }
    }

    // 2. Single grid cell: `C4`
    if let Some((c, r)) = parse_grid_cell(coord_clean, cols, rows) {
        return Some(grid_box_directive(c, r, c, r, cols, rows, label));
    }

    // 3. Numeric normalized coordinates: `x,y` or `x,y,w,h` (auto-detects 0..100 vs 0..1000)
    let nums: Vec<f32> = coord_clean
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.trim_end_matches('%').parse::<f32>().ok())
        .collect();

    if nums.len() == 2 {
        let scale = if nums[0] > 100.0 || nums[1] > 100.0 {
            1000.0
        } else {
            100.0
        };
        let cx = (nums[0] / scale).clamp(0.02, 0.98);
        let cy = (nums[1] / scale).clamp(0.02, 0.98);
        let w = (1.0 / cols as f32).clamp(0.06, 0.14);
        let h = (1.0 / rows as f32).clamp(0.08, 0.16);
        return Some(ParsedDirective {
            x: (cx - w * 0.5).clamp(0.0, 1.0 - w),
            y: (cy - h * 0.5).clamp(0.0, 1.0 - h),
            width: w,
            height: h,
            label,
            style: "ring".to_string(),
            raw_key: format!("pt:{:.0},{:.0}", cx * 1000.0, cy * 1000.0),
        });
    }

    if nums.len() == 4 {
        let max_v = nums.iter().copied().fold(0.0f32, f32::max);
        let scale = if max_v > 100.0 { 1000.0 } else { 100.0 };
        let x = (nums[0] / scale).clamp(0.0, 0.98);
        let y = (nums[1] / scale).clamp(0.0, 0.98);
        let w = (nums[2] / scale).clamp(0.03, 1.0 - x);
        let h = (nums[3] / scale).clamp(0.03, 1.0 - y);
        return Some(ParsedDirective {
            x,
            y,
            width: w,
            height: h,
            label,
            style: "box".to_string(),
            raw_key: format!(
                "box:{:.0},{:.0},{:.0},{:.0}",
                x * 1000.0,
                y * 1000.0,
                w * 1000.0,
                h * 1000.0
            ),
        });
    }

    None
}

/// Extracts all coordinate/grid directives from incoming AI text and returns a clean caption
/// with all bracketed coordinate syntax stripped out.
pub fn parse_and_strip_directives(text: &str, cols: u8, rows: u8) -> FilteredCaption {
    let mut directives = Vec::new();
    let mut cleaned = String::with_capacity(text.len());
    let mut cursor = 0usize;

    // Pass 1: Extract explicit `[[...]]` and `[POINT:...]` / `[BOX:...]` tags
    while cursor < text.len() {
        if text[cursor..].starts_with("[[") {
            if let Some(end_rel) = text[cursor + 2..].find("]]") {
                let inner = &text[cursor + 2..cursor + 2 + end_rel];
                if let Some(dir) = parse_bracket_body(inner, cols, rows) {
                    directives.push(dir);
                    cursor = cursor + 2 + end_rel + 2;
                    continue;
                }
            }
        } else if text[cursor..].starts_with("[POINT:")
            || text[cursor..].starts_with("[BOX:")
            || text[cursor..].starts_with("[CELL:")
        {
            if let Some(end_rel) = text[cursor + 1..].find(']') {
                let inner = &text[cursor + 1..cursor + 1 + end_rel];
                if let Some(dir) = parse_bracket_body(inner, cols, rows) {
                    directives.push(dir);
                    cursor = cursor + 1 + end_rel + 1;
                    continue;
                }
            }
        }
        let ch = text[cursor..].chars().next().unwrap();
        cleaned.push(ch);
        cursor += ch.len_utf8();
    }

    // Pass 2: Handle spoken Gemini Live captions like "bracket bracket C4 bracket bracket"
    // or "cell C4" / "grid B2 to D3" when brackets were transcribed as words.
    let lower = cleaned.to_lowercase();
    if lower.contains("bracket bracket") {
        let mut rebuilt = String::with_capacity(cleaned.len());
        let mut pos = 0usize;
        while pos < cleaned.len() {
            if cleaned[pos..].to_lowercase().starts_with("bracket bracket") {
                let after_open = pos + "bracket bracket".len();
                if let Some(close_rel) = cleaned[after_open..].to_lowercase().find("bracket bracket")
                {
                    let inner = &cleaned[after_open..after_open + close_rel];
                    if let Some(dir) = parse_bracket_body(inner, cols, rows) {
                        directives.push(dir);
                        pos = after_open + close_rel + "bracket bracket".len();
                        continue;
                    }
                }
            }
            let ch = cleaned[pos..].chars().next().unwrap();
            rebuilt.push(ch);
            pos += ch.len_utf8();
        }
        cleaned = rebuilt;
    }

    // Pass 3: Natural cue fallback if no bracket tags found ("grid C4", "cell B3", "highlight G5")
    if directives.is_empty() {
        let tokens: Vec<&str> = cleaned.split_whitespace().collect();
        for i in 0..tokens.len() {
            let cue = tokens[i]
                .trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase();
            if matches!(cue.as_str(), "cell" | "grid" | "square" | "box" | "highlight") {
                if let Some(tok1) = tokens.get(i + 1) {
                    let clean1 = tok1.trim_matches(|c: char| !c.is_alphanumeric());
                    if let Some((c1, r1)) = parse_grid_cell(clean1, cols, rows) {
                        // Check for "to D3" range
                        if let (Some(mid), Some(tok2)) = (tokens.get(i + 2), tokens.get(i + 3)) {
                            if mid.eq_ignore_ascii_case("to") || *mid == "-" {
                                let clean2 = tok2.trim_matches(|c: char| !c.is_alphanumeric());
                                if let Some((c2, r2)) = parse_grid_cell(clean2, cols, rows) {
                                    directives.push(grid_box_directive(
                                        c1,
                                        r1,
                                        c2,
                                        r2,
                                        cols,
                                        rows,
                                        String::new(),
                                    ));
                                    break;
                                }
                            }
                        }
                        directives.push(grid_box_directive(
                            c1,
                            r1,
                            c1,
                            r1,
                            cols,
                            rows,
                            String::new(),
                        ));
                        break;
                    }
                }
            }
        }
    }

    // Collapse redundant whitespace and tidy leading/trailing punctuation left behind by stripped tags
    let normalized = cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace(" ,", ",")
        .replace(" .", ".")
        .replace(" !", "!")
        .replace(" ?", "?")
        .trim()
        .to_string();

    // Attach concise caption snippet as default label if directive didn't supply an explicit one
    if !normalized.is_empty() {
        let short_label: String = normalized.chars().take(46).collect();
        for d in &mut directives {
            if d.label.is_empty() {
                d.label = if normalized.chars().count() > 46 {
                    format!("{}…", short_label.trim_end())
                } else {
                    short_label.clone()
                };
            }
        }
    }

    FilteredCaption {
        clean_text: normalized,
        directives,
    }
}

/// Stamps a clean, subtle dynamic coordinate grid (`A..J` × `1..6`) strictly onto the outbound
/// RGB frame sent to the phone / AI — never displayed on the user's physical PC monitor.
pub fn stamp_reference_grid(rgb: &mut RgbImage, cols: u8, rows: u8) {
    let w = rgb.width();
    let h = rgb.height();
    if w < 160 || h < 120 || cols == 0 || rows == 0 {
        return;
    }

    let line_rgb = [34u8, 211u8, 238u8]; // crisp cyan
    let alpha = 0.24f32;

    // Vertical grid lines
    for c in 1..cols {
        let x = ((c as u32 * w) / cols as u32).min(w - 1);
        for y in 0..h {
            blend_pixel(rgb, x, y, line_rgb, alpha);
        }
    }
    // Horizontal grid lines
    for r in 1..rows {
        let y = ((r as u32 * h) / rows as u32).min(h - 1);
        for x in 0..w {
            blend_pixel(rgb, x, y, line_rgb, alpha);
        }
    }

    let scale = if w >= 1200 { 2 } else { 1 };
    let pad = 4 * scale;

    // Top column labels (A, B, C...) centered in each column
    for c in 0..cols {
        let cx = ((c as u32 * w) + (w / 2)) / cols as u32;
        let ch = col_letter(c);
        draw_label_badge(rgb, cx.saturating_sub(5 * scale), pad, &[ch], scale);
    }

    // Left row labels (1, 2, 3...) centered in each row
    for r in 0..rows {
        let cy = ((r as u32 * h) + (h / 2)) / rows as u32;
        let label = format!("{}", r + 1);
        let chars: Vec<char> = label.chars().collect();
        draw_label_badge(rgb, pad, cy.saturating_sub(5 * scale), &chars, scale);
    }

    // Subtle cell coordinates at each cell top-left corner so Gemini never loses track mid-screen
    for r in 0..rows {
        let cell_y = (r as u32 * h) / rows as u32 + 4;
        for c in 0..cols {
            let cell_x = (c as u32 * w) / cols as u32 + 5;
            if r == 0 || c == 0 {
                continue; // keep border badges crisp without overlap
            }
            let tag = format!("{}{}", col_letter(c), r + 1);
            let chars: Vec<char> = tag.chars().collect();
            draw_subtle_tag(rgb, cell_x, cell_y, &chars, 1);
        }
    }
}

fn blend_pixel(rgb: &mut RgbImage, x: u32, y: u32, color: [u8; 3], alpha: f32) {
    if x >= rgb.width() || y >= rgb.height() {
        return;
    }
    let p = rgb.get_pixel_mut(x, y);
    let inv = 1.0 - alpha;
    p[0] = (p[0] as f32 * inv + color[0] as f32 * alpha) as u8;
    p[1] = (p[1] as f32 * inv + color[1] as f32 * alpha) as u8;
    p[2] = (p[2] as f32 * inv + color[2] as f32 * alpha) as u8;
}

fn draw_label_badge(rgb: &mut RgbImage, x: u32, y: u32, chars: &[char], scale: u32) {
    let char_w = 5 * scale;
    let char_h = 7 * scale;
    let gap = scale;
    let total_w = (chars.len() as u32) * (char_w + gap) + 4 * scale;
    let total_h = char_h + 4 * scale;

    for dy in 0..total_h {
        for dx in 0..total_w {
            blend_pixel(rgb, x + dx, y + dy, [7, 12, 20], 0.82);
        }
    }
    for (idx, &ch) in chars.iter().enumerate() {
        let gx = x + 2 * scale + (idx as u32) * (char_w + gap);
        let gy = y + 2 * scale;
        draw_glyph(rgb, gx, gy, ch, scale, [103, 232, 249], 0.98);
    }
}

fn draw_subtle_tag(rgb: &mut RgbImage, x: u32, y: u32, chars: &[char], scale: u32) {
    let char_w = 5 * scale;
    let gap = scale;
    let total_w = (chars.len() as u32) * (char_w + gap) + 4;
    let total_h = 7 * scale + 4;
    for dy in 0..total_h {
        for dx in 0..total_w {
            blend_pixel(rgb, x + dx, y + dy, [7, 12, 20], 0.48);
        }
    }
    for (idx, &ch) in chars.iter().enumerate() {
        draw_glyph(
            rgb,
            x + 2 + (idx as u32) * (char_w + gap),
            y + 2,
            ch,
            scale,
            [165, 243, 252],
            0.72,
        );
    }
}

fn draw_glyph(
    rgb: &mut RgbImage,
    x: u32,
    y: u32,
    ch: char,
    scale: u32,
    color: [u8; 3],
    alpha: f32,
) {
    let rows = glyph_5x7(ch);
    for (ry, bits) in rows.iter().enumerate() {
        for rx in 0..5u32 {
            if (bits & (1 << (4 - rx))) != 0 {
                for sy in 0..scale {
                    for sx in 0..scale {
                        blend_pixel(
                            rgb,
                            x + rx * scale + sx,
                            y + (ry as u32) * scale + sy,
                            color,
                            alpha,
                        );
                    }
                }
            }
        }
    }
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x0E, 0x10, 0x1E, 0x11, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x1C],
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        _ => [0x00; 7],
    }
}

/// Resolves the physical screen geometry `(x, y, width, height)` of the active captured monitor.
pub fn resolve_active_monitor_rect(monitor_id: Option<u32>) -> (i32, i32, u32, u32) {
    if let Ok(monitors) = Monitor::all() {
        let chosen = if let Some(wanted) = monitor_id {
            monitors
                .iter()
                .find(|m| m.id().ok() == Some(wanted))
                .or_else(|| monitors.first())
        } else {
            monitors
                .iter()
                .find(|m| m.is_primary().unwrap_or(false))
                .or_else(|| monitors.first())
        };
        if let Some(m) = chosen {
            return (
                m.x().unwrap_or(0),
                m.y().unwrap_or(0),
                m.width().unwrap_or(1920),
                m.height().unwrap_or(1080),
            );
        }
    }
    (0, 0, 1920, 1080)
}

/// Creates, positions, shows, or hides the full-monitor transparent click-through highlight overlay.
pub fn sync_pointer_overlay(
    app: &AppHandle,
    state: &Arc<BridgeState>,
) -> Result<PointerSettings, String> {
    let settings = state.pointer_settings.read().clone();
    let monitor_id = state.config.read().monitor_id;
    let (mx, my, mw, mh) = resolve_active_monitor_rect(monitor_id);
    let (cols, rows) = compute_grid_dimensions(mw, mh);
    {
        let mut s = state.pointer_settings.write();
        s.grid_cols = cols;
        s.grid_rows = rows;
    }

    if settings.enabled {
        let win = if let Some(existing) = app.get_webview_window(POINTER_WINDOW_LABEL) {
            existing
        } else {
            WebviewWindowBuilder::new(
                app,
                POINTER_WINDOW_LABEL,
                WebviewUrl::App("index.html#pointer".into()),
            )
            .title("MirrorBridge Pointer Overlay")
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .focusable(false)
            .focused(false)
            .resizable(false)
            .content_protected(settings.hide_from_capture)
            .build()
            .map_err(|e| format!("Failed to create pointer overlay window: {}", e))?
        };

        let _ = win.set_position(PhysicalPosition::new(mx, my));
        let _ = win.set_size(PhysicalSize::new(mw, mh));
        let _ = win.set_always_on_top(true);
        let _ = win.set_ignore_cursor_events(true);
        let _ = win.show();
        state.push_log(
            "info",
            "pointer",
            format!(
                "Pointer Mode enabled ({}x{}, dynamic {}x{} grid A–{} / 1–{}, click-through active)",
                mw,
                mh,
                cols,
                rows,
                col_letter(cols - 1),
                rows
            ),
        );
    } else {
        if let Some(existing) = app.get_webview_window(POINTER_WINDOW_LABEL) {
            let _ = existing.hide();
        }
        state.clear_pointer_highlights();
        state.push_log("info", "pointer", "Pointer Mode disabled");
    }

    Ok(state.pointer_settings.read().clone())
}

/// Synthesizes the dynamic priming instructions silently to 16 kHz mono PCM16 (never played on PC speakers)
/// and streams them over `pc_mic_tx` + `direct_mic_tx` so Gemini Live hears the exact instructions.
pub fn spawn_silent_mic_instruction_injection(
    state: Arc<BridgeState>,
    custom_prompt: Option<String>,
) -> Result<String, String> {
    if state.mic_injecting.load(Ordering::Relaxed) {
        return Err("Silent instruction injection is already in progress".to_string());
    }

    let (cols, rows) = {
        let s = state.pointer_settings.read();
        (s.grid_cols, s.grid_rows)
    };
    let prompt = custom_prompt
        .filter(|p| !p.trim().is_empty())
        .unwrap_or_else(|| build_priming_prompt(cols, rows));

    state.mic_injecting.store(true, Ordering::Relaxed);
    *state.mic_inject_status.write() = "Synthesizing silent priming audio...".to_string();

    let state_bg = state.clone();
    std::thread::Builder::new()
        .name("mirrorbridge-mic-inject".into())
        .spawn(move || {
            let result = synthesize_silent_pcm16_16k(&prompt);
            match result {
                Ok(samples) if !samples.is_empty() => {
                    let duration_s = samples.len() as f32 / TARGET_AUDIO_SAMPLE_RATE as f32;
                    state_bg.push_log(
                        "info",
                        "pointer",
                        format!(
                            "Injecting silent priming audio into AI mic stream ({:.1}s — muted locally)",
                            duration_s
                        ),
                    );
                    let total_chunks = (samples.len() + CHUNK_SAMPLES_16K - 1) / CHUNK_SAMPLES_16K;
                    for (idx, chunk) in samples.chunks(CHUNK_SAMPLES_16K).enumerate() {
                        if !state_bg.mic_injecting.load(Ordering::Relaxed) {
                            break;
                        }
                        let mut pcm_bytes = Vec::with_capacity(CHUNK_SAMPLES_16K * 2);
                        let mut pcm_i16 = Vec::with_capacity(CHUNK_SAMPLES_16K);
                        for &s in chunk {
                            pcm_i16.push(s);
                            pcm_bytes.extend_from_slice(&s.to_le_bytes());
                        }
                        while pcm_i16.len() < CHUNK_SAMPLES_16K {
                            pcm_i16.push(0);
                            pcm_bytes.extend_from_slice(&0i16.to_le_bytes());
                        }
                        let frame =
                            Arc::new(encode_binary_frame(MSG_AUDIO_PC_MIC, now_ms(), &pcm_bytes));
                        let _ = state_bg.pc_mic_tx.send(frame);
                        let _ = state_bg.direct_mic_tx.send(Arc::new(pcm_i16));
                        state_bg.audio_tx_packets.fetch_add(1, Ordering::Relaxed);

                        let pct = (((idx + 1) * 100) / total_chunks.max(1)).min(100);
                        *state_bg.mic_inject_status.write() =
                            format!("Injecting instructions via mic ({}%)...", pct);
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    *state_bg.mic_inject_status.write() =
                        "Priming instructions sent — ready".to_string();
                    state_bg.push_log(
                        "info",
                        "pointer",
                        "Silent mic priming complete — live mic restored",
                    );
                }
                Ok(_) => {
                    *state_bg.mic_inject_status.write() =
                        "TTS produced empty audio".to_string();
                }
                Err(err) => {
                    *state_bg.mic_inject_status.write() = format!("Injection failed: {}", err);
                    state_bg.push_log("warn", "pointer", format!("Silent TTS failed: {}", err));
                }
            }
            state_bg.mic_injecting.store(false, Ordering::Relaxed);
        })
        .map_err(|e| format!("Failed spawning mic injector: {}", e))?;

    Ok("Injecting Pointer Mode instructions silently through mic channel...".to_string())
}

/// Parses raw 16-bit mono WAV bytes into `Vec<i16>` samples by locating the RIFF `data` chunk.
pub fn extract_wav_pcm16_samples(wav: &[u8]) -> Result<Vec<i16>, String> {
    if wav.len() < 44 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return Err("Invalid WAV header".to_string());
    }
    let mut offset = 12usize;
    while offset + 8 <= wav.len() {
        let tag = &wav[offset..offset + 4];
        let size = u32::from_le_bytes([
            wav[offset + 4],
            wav[offset + 5],
            wav[offset + 6],
            wav[offset + 7],
        ]) as usize;
        offset += 8;
        if tag == b"data" {
            let end = (offset + size).min(wav.len());
            let mut out = Vec::with_capacity((end - offset) / 2);
            for pair in wav[offset..end].chunks_exact(2) {
                out.push(i16::from_le_bytes([pair[0], pair[1]]));
            }
            return Ok(out);
        }
        offset = offset.saturating_add(size + (size & 1));
    }
    Err("No data chunk in synthesized WAV".to_string())
}

#[cfg(target_os = "windows")]
fn synthesize_silent_pcm16_16k(text: &str) -> Result<Vec<i16>, String> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    let tmp_wav = std::env::temp_dir().join(format!(
        "mirrorbridge_prime_{}_{}.wav",
        std::process::id(),
        now_ms()
    ));
    let tmp_txt = std::env::temp_dir().join(format!(
        "mirrorbridge_prime_{}_{}.txt",
        std::process::id(),
        now_ms()
    ));
    std::fs::write(&tmp_txt, text).map_err(|e| e.to_string())?;

    let ps = format!(
        r#"
Add-Type -AssemblyName System.Speech
$synth = New-Object System.Speech.Synthesis.SpeechSynthesizer
$synth.Rate = 2
$fmt = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(16000, [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen, [System.Speech.AudioFormat.AudioChannel]::Mono)
$synth.SetOutputToWaveFile('{}', $fmt)
$prompt = Get-Content -Raw -Path '{}'
$synth.Speak($prompt)
$synth.SetOutputToNull()
$synth.Dispose()
"#,
        tmp_wav.to_string_lossy().replace('\'', "''"),
        tmp_txt.to_string_lossy().replace('\'', "''")
    );

    let output = Command::new("powershell")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
        .output()
        .map_err(|e| format!("Failed running Windows TTS: {}", e))?;

    let _ = std::fs::remove_file(&tmp_txt);
    if !output.status.success() {
        let _ = std::fs::remove_file(&tmp_wav);
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }

    let wav_bytes = std::fs::read(&tmp_wav).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&tmp_wav);
    extract_wav_pcm16_samples(&wav_bytes)
}

#[cfg(target_os = "macos")]
fn synthesize_silent_pcm16_16k(text: &str) -> Result<Vec<i16>, String> {
    use std::process::Command;
    let tmp_wav = std::env::temp_dir().join(format!(
        "mirrorbridge_prime_{}_{}.wav",
        std::process::id(),
        now_ms()
    ));
    let output = Command::new("say")
        .args([
            "-r",
            "215",
            "--file-format=WAVE",
            "--data-format=LEI16@16000",
            "-o",
            &tmp_wav.to_string_lossy(),
            text,
        ])
        .output()
        .map_err(|e| format!("Failed running macOS say TTS: {}", e))?;
    if !output.status.success() {
        let _ = std::fs::remove_file(&tmp_wav);
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    let wav_bytes = std::fs::read(&tmp_wav).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&tmp_wav);
    extract_wav_pcm16_samples(&wav_bytes)
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn synthesize_silent_pcm16_16k(_text: &str) -> Result<Vec<i16>, String> {
    Err("Silent OS TTS injection is supported on Windows and macOS; use Copy Gem Prompt or Direct Live mode.".to_string())
}

/// Converts a parsed directive into a live `PointerHighlight` with expiry timestamp.
pub fn directive_to_highlight(
    id: u64,
    dir: ParsedDirective,
    ttl_ms: u64,
) -> PointerHighlight {
    let created = now_ms();
    PointerHighlight {
        id,
        x: dir.x,
        y: dir.y,
        width: dir.width,
        height: dir.height,
        label: dir.label,
        style: dir.style,
        raw_key: dir.raw_key,
        created_at_ms: created,
        expires_at_ms: created + ttl_ms.max(2000),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamic_grid_adapts_across_aspect_ratios() {
        assert_eq!(compute_grid_dimensions(1920, 1200), (10, 6)); // 16:10
        assert_eq!(compute_grid_dimensions(1920, 1080), (11, 6)); // 16:9
        assert_eq!(compute_grid_dimensions(3440, 1440), (14, 6)); // 21:9 ultrawide
        assert_eq!(compute_grid_dimensions(1080, 1920), (6, 11)); // portrait
    }

    #[test]
    fn parses_grid_cells_ranges_and_strips_clean_caption() {
        let res = parse_and_strip_directives(
            "Click the Save icon right here [[C4 \"Save\"]] to apply changes.",
            10,
            6,
        );
        assert_eq!(res.clean_text, "Click the Save icon right here to apply changes.");
        assert_eq!(res.directives.len(), 1);
        let d = &res.directives[0];
        assert_eq!(d.raw_key, "C4");
        assert_eq!(d.label, "Save");
        assert!((d.x - 0.2).abs() < 0.001);
        assert!((d.y - 0.5).abs() < 0.001);

        let range = parse_and_strip_directives("Look at [[B2:D3]] for the toolbar.", 10, 6);
        assert_eq!(range.clean_text, "Look at for the toolbar.");
        assert_eq!(range.directives[0].raw_key, "B2:D3");
        assert!((range.directives[0].width - 0.3).abs() < 0.001);
        assert!((range.directives[0].height - (2.0 / 6.0)).abs() < 0.001);
    }

    #[test]
    fn recovers_spoken_brackets_and_numeric_1000_coordinates() {
        let spoken = parse_and_strip_directives(
            "Tap the gear icon bracket bracket G2 bracket bracket now.",
            10,
            6,
        );
        assert_eq!(spoken.clean_text, "Tap the gear icon now.");
        assert_eq!(spoken.directives.len(), 1);
        assert_eq!(spoken.directives[0].raw_key, "G2");

        let box1000 = parse_and_strip_directives("[[250, 400, 150, 100 \"Run\"]]", 10, 6);
        assert!(box1000.clean_text.is_empty());
        assert_eq!(box1000.directives.len(), 1);
        assert!((box1000.directives[0].x - 0.25).abs() < 0.001);
        assert!((box1000.directives[0].y - 0.40).abs() < 0.001);
        assert_eq!(box1000.directives[0].label, "Run");
    }

    #[test]
    fn reference_grid_stamps_without_panic() {
        let mut img = RgbImage::from_pixel(1280, 800, image::Rgb([15, 20, 28]));
        stamp_reference_grid(&mut img, 10, 6);
        // Verify grid line pixels were blended at x = 1280 / 10 = 128
        assert_ne!(*img.get_pixel(128, 400), image::Rgb([15, 20, 28]));
    }
}
