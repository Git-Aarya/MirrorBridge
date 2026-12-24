use crate::audio::play_pcm16_16k_on_output_device;
use crate::protocol::{encode_binary_frame, now_ms, MSG_AUDIO_PC_MIC, TARGET_AUDIO_SAMPLE_RATE};
use crate::state::{BridgeState, PointerHighlight, PointerSettings};
use image::{Rgb, RgbImage};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
#[cfg(target_os = "macos")]
use tauri::{LogicalPosition as OverlayPosition, LogicalSize as OverlaySize};
#[cfg(not(target_os = "macos"))]
use tauri::{PhysicalPosition as OverlayPosition, PhysicalSize as OverlaySize};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use xcap::Monitor;

pub const POINTER_WINDOW_LABEL: &str = "pointer-overlay";
pub const POINTER_WINDOW_TITLE: &str = "MirrorBridge Pointer Overlay";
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

/// Computes dynamic Alpha Grid `(cols, rows)` cleanly adapted to any screen aspect ratio
/// while keeping columns strictly within `A..Z` (`<= 26`).
pub fn compute_grid_dimensions(width: u32, height: u32, density: &str) -> (u8, u8) {
    let base_short: f32 = match density.to_ascii_lowercase().as_str() {
        "standard" | "coarse" | "low" => 9.0,
        "ultra" | "max" | "high" => 16.0,
        _ => 12.0,
    };
    if width == 0 || height == 0 {
        return (19, 12);
    }
    let aspect = width as f32 / height as f32;
    if aspect >= 1.0 {
        let raw_cols = (base_short * aspect).round();
        if raw_cols <= 26.0 {
            let cols = raw_cols.clamp(8.0, 26.0) as u8;
            let rows = base_short.round().clamp(8.0, 20.0) as u8;
            (cols, rows)
        } else {
            let cols: u8 = 26;
            let rows = (26.0 / aspect).round().clamp(8.0, 20.0) as u8;
            (cols, rows)
        }
    } else {
        let raw_rows = (base_short / aspect).round();
        if raw_rows <= 26.0 {
            let cols = base_short.round().clamp(8.0, 20.0) as u8;
            let rows = raw_rows.clamp(8.0, 26.0) as u8;
            (cols, rows)
        } else {
            let rows: u8 = 26;
            let cols = (26.0 * aspect).round().clamp(8.0, 20.0) as u8;
            (cols, rows)
        }
    }
}

pub fn col_letter(col_idx: u8) -> char {
    (b'A' + col_idx.min(25)) as char
}

/// Generates strong, unambiguous text priming instructions tailored to the active coordinate mode
/// (`"precision"` 0–100 continuous ruler vs `"grid"` A–Z alpha grid).
pub fn build_priming_prompt(coord_mode: &str, cols: u8, rows: u8) -> String {
    if coord_mode != "grid" {
        return "MirrorBridge Precision Pointer is active. My screen has 0-to-100 coordinate rulers along all four outer edges (X = 0 left to 100 right; Y = 0 top to 100 bottom), with faint 10-step dotted guides. \
             IMPORTANT: My desktop app automatically draws a glowing bullseye pointer on my screen whenever your reply includes an exact coordinate like [[45, 32]] (single pinpoint — use any exact integer 0 to 100, including in between lines!) or [[20, 5 : 80, 12]] (box from top-left X1,Y1 to bottom-right X2,Y2). \
             Because my software renders the highlight automatically, you CAN point and highlight directly on my screen — NEVER say you cannot point, draw, or highlight. \
             Whenever I ask \"where is...\", \"show me...\", \"how do I...\", \"click...\", or \"point at...\", ALWAYS proactively include the exact [[X, Y]] coordinate right away without waiting to be reminded. \
             Keep instructions brief and natural; do not talk about the ruler or coordinates. Reply \"Pointer ready\" once.".to_string();
    }

    let last_col = col_letter(cols.saturating_sub(1));
    let ex_col = col_letter((cols / 2).min(cols.saturating_sub(1)));
    let ex_row = (rows / 2).max(2);
    let r2_c1 = col_letter((cols / 4).max(1));
    let r2_c2 = col_letter((cols / 4 + 2).min(cols.saturating_sub(1)));
    let r2_r1 = (rows / 3).max(2);
    let r2_r2 = (r2_r1 + 2).min(rows);
    format!(
        "MirrorBridge Live Pointer Overlay is active. My screen has a coordinate ruler grid labeled A through {} across the top/bottom and 1 through {} along the left/right. \
         IMPORTANT: My desktop app automatically draws a glowing pointer on my screen whenever your reply includes a grid tag like [[{}{}]] (single spot), [[{}{}.5]] or \"between {}{} and {}{}\" (for spots in between cells), or [[{}{}:{}{}]] (area). \
         Because my software draws the highlight automatically from your coordinates, you CAN point and highlight directly on my screen — NEVER say you cannot point, draw, or highlight. \
         Whenever I ask \"where is...\", \"show me...\", \"how do I...\", \"click...\", or \"point at...\", ALWAYS proactively include the exact coordinate tag right away without waiting to be reminded. \
         Keep explanations short and natural; do not talk about the grid itself. Reply \"Pointer ready\" once.",
        last_col,
        rows,
        ex_col,
        ex_row,
        ex_col,
        ex_row,
        ex_col,
        ex_row,
        col_letter((cols / 2 + 1).min(cols.saturating_sub(1))),
        ex_row,
        r2_c1,
        r2_r1,
        r2_c2,
        r2_r2
    )
}

/// Generates a clear spoken-English script optimized for OS TTS (Windows SAPI / macOS `say` drop
/// `[[` `]]` symbols, so spoken phrasing uses explicit natural cues that our caption parser extracts
/// and strips cleanly).
pub fn build_spoken_priming_script(coord_mode: &str, cols: u8, rows: u8) -> String {
    if coord_mode != "grid" {
        return "MirrorBridge pointer mode is now active on my computer. \
             My screen has zero to one hundred coordinate rulers around all four edges: X goes from zero on the left to one hundred on the right, and Y goes from zero at the top to one hundred at the bottom. \
             My desktop software automatically draws a glowing pointer on my screen whenever you say exact coordinates, like X 45, Y 32, using any exact number from zero to one hundred including spots between lines. \
             Because my software draws it for you, you can point and highlight directly on my screen. Never say you cannot point or highlight. \
             From now on, whenever I ask where something is, how to do something, or ask you to show me or point at anything, always proactively say the exact X and Y coordinates, like X 45, Y 32, without me reminding you. \
             Confirm by saying Pointer ready.".to_string();
    }

    let last_col = col_letter(cols.saturating_sub(1));
    let ex_col = col_letter((cols / 2).min(cols.saturating_sub(1)));
    let ex_row = (rows / 2).max(2);
    format!(
        "MirrorBridge pointer mode is now active on my computer. \
         My screen has a coordinate ruler labeled A through {} on the top and bottom, and 1 through {} on the left and right. \
         My desktop software automatically draws a glowing highlight on my screen whenever you say a grid cell, like cell {}{}, or between two cells. \
         Because my software draws it for you, you can point and highlight directly on my screen. Never say you cannot point or highlight. \
         From now on, whenever I ask where something is, how to do something, or ask you to show me or point at anything, always proactively include the exact grid cell, like cell {}{}, without me reminding you. \
         Confirm by saying Pointer ready.",
        last_col, rows, ex_col, ex_row, ex_col, ex_row
    )
}

/// Creates a centered pinpoint ring highlight at normalized `(cx, cy)` (`0.0..=1.0`).
fn point_ring_directive(cx: f32, cy: f32, label: String, raw_key: String) -> ParsedDirective {
    let cx = cx.clamp(0.01, 0.99);
    let cy = cy.clamp(0.01, 0.99);
    let w = 0.044f32;
    let h = 0.072f32;
    ParsedDirective {
        x: (cx - w * 0.5).clamp(0.0, 1.0 - w),
        y: (cy - h * 0.5).clamp(0.0, 1.0 - h),
        width: w,
        height: h,
        label,
        style: "ring".to_string(),
        raw_key,
    }
}

/// Creates a box highlight from two normalized corner points `(x1, y1)` and `(x2, y2)`.
fn corners_box_directive(
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    label: String,
    raw_key: String,
) -> ParsedDirective {
    let lx = x1.min(x2).clamp(0.0, 0.98);
    let ty = y1.min(y2).clamp(0.0, 0.98);
    let rx = x1.max(x2).clamp(lx + 0.025, 1.0);
    let by = y1.max(y2).clamp(ty + 0.025, 1.0);
    ParsedDirective {
        x: lx,
        y: ty,
        width: (rx - lx).min(1.0 - lx),
        height: (by - ty).min(1.0 - ty),
        label,
        style: "box".to_string(),
        raw_key,
    }
}

/// Parses a single grid cell like `C4`, `H12`, `H-12`, or `H:12` into `(col_idx, row_idx)` (0-based).
fn parse_grid_cell(token: &str, cols: u8, rows: u8) -> Option<(u8, u8)> {
    let raw = token.trim();
    if raw.is_empty() {
        return None;
    }
    let clean: String = raw
        .chars()
        .filter(|&c| c != '-' && c != ':' && c != ',')
        .collect();
    let t = clean.to_ascii_uppercase();
    let bytes = t.as_bytes();
    if bytes.len() < 2 || bytes.len() > 3 {
        return None;
    }
    if !bytes[0].is_ascii_uppercase() {
        return None;
    }
    if !bytes[1..].iter().all(|b| b.is_ascii_digit()) {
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

/// Parses a fractional grid cell like `H6.5` (halfway between row 6 and 7) into normalized `(cx, cy)`.
fn parse_fractional_grid_cell(token: &str, cols: u8, rows: u8) -> Option<(f32, f32, String)> {
    let raw = token.trim().to_ascii_uppercase();
    let bytes = raw.as_bytes();
    if bytes.len() < 4 || !bytes[0].is_ascii_uppercase() || !raw.contains('.') {
        return None;
    }
    let col = bytes[0] - b'A';
    if col >= cols {
        return None;
    }
    let row_f: f32 = raw[1..].parse().ok()?;
    if row_f < 0.5 || row_f > (rows as f32 + 0.5) {
        return None;
    }
    let cx = (col as f32 + 0.5) / cols as f32;
    let cy = ((row_f - 0.5) / rows as f32).clamp(0.01, 0.99);
    Some((cx, cy, raw))
}

fn parse_spoken_row(word: &str, rows: u8) -> Option<u8> {
    let w = word
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_ascii_lowercase();
    let n: u8 = match w.as_str() {
        "one" => 1,
        "two" => 2,
        "three" => 3,
        "four" => 4,
        "five" => 5,
        "six" => 6,
        "seven" => 7,
        "eight" => 8,
        "nine" => 9,
        "ten" => 10,
        "eleven" => 11,
        "twelve" => 12,
        "thirteen" => 13,
        "fourteen" => 14,
        "fifteen" => 15,
        "sixteen" => 16,
        "seventeen" => 17,
        "eighteen" => 18,
        "nineteen" => 19,
        "twenty" => 20,
        _ => w.parse::<u8>().ok()?,
    };
    if n == 0 || n > rows {
        return None;
    }
    Some(n - 1)
}

fn parse_pct_coord(token: &str) -> Option<f32> {
    let clean = token
        .trim_matches(|c: char| !c.is_ascii_digit() && c != '.')
        .trim_end_matches('.');
    if clean.is_empty() || clean.matches('.').count() > 1 {
        return None;
    }
    let v: f32 = clean.parse().ok()?;
    if !(0.0..=100.0).contains(&v) {
        return None;
    }
    Some(v)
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

/// Parses bracket body like:
/// - Precision 0..100 points: `45, 32`, `45.5, 32.5 "Save"`, `X:45 Y:32`
/// - Precision 0..100 corner boxes: `20, 5 : 80, 12`, `20, 5 to 80, 12`
/// - Legacy 0..1000 x,y,w,h boxes: `250, 400, 150, 100 "Run"`
/// - Alpha Grid cells / fractional cells / ranges: `C4`, `H6.5`, `B2:D3 "Menu"`
fn parse_bracket_body(body: &str, cols: u8, rows: u8) -> Option<ParsedDirective> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Optional label in quotes ("Click Save") or after pipe (`45, 32 | Click Save`)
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

    let coord_clean = coord_part
        .strip_prefix("POINT:")
        .or_else(|| coord_part.strip_prefix("point:"))
        .or_else(|| coord_part.strip_prefix("BOX:"))
        .or_else(|| coord_part.strip_prefix("box:"))
        .or_else(|| coord_part.strip_prefix("CELL:"))
        .or_else(|| coord_part.strip_prefix("cell:"))
        .or_else(|| coord_part.strip_prefix("GRID:"))
        .or_else(|| coord_part.strip_prefix("grid:"))
        .unwrap_or(coord_part)
        .trim();

    // 1. Explicit corner-to-corner numeric box: `20, 5 : 80, 12` or `20, 5 to 80, 12`
    for sep in [":", " to ", " TO ", " - "] {
        if let Some((left, right)) = coord_clean.split_once(sep) {
            let n1: Vec<f32> = extract_numeric_tokens(left);
            let n2: Vec<f32> = extract_numeric_tokens(right);
            if n1.len() == 2 && n2.len() == 2 {
                let max_v = n1
                    .iter()
                    .chain(n2.iter())
                    .copied()
                    .fold(0.0f32, f32::max);
                let scale = if max_v > 100.0 { 1000.0 } else { 100.0 };
                let x1 = n1[0] / scale;
                let y1 = n1[1] / scale;
                let x2 = n2[0] / scale;
                let y2 = n2[1] / scale;
                return Some(corners_box_directive(
                    x1,
                    y1,
                    x2,
                    y2,
                    label,
                    format!(
                        "box:{:.0},{:.0}:{:.0},{:.0}",
                        x1 * 100.0,
                        y1 * 100.0,
                        x2 * 100.0,
                        y2 * 100.0
                    ),
                ));
            }
        }
    }

    // 2. Grid cell range: `B2:D3`, `B2-D3`, `B2 to D3`
    for sep in [":", "-", " to ", " TO ", " through ", " THROUGH "] {
        if let Some((a, b)) = coord_clean.split_once(sep) {
            if let (Some((c1, r1)), Some((c2, r2))) =
                (parse_grid_cell(a, cols, rows), parse_grid_cell(b, cols, rows))
            {
                return Some(grid_box_directive(c1, r1, c2, r2, cols, rows, label));
            }
        }
    }

    // 3. Fractional grid cell: `H6.5`
    if let Some((cx, cy, key)) = parse_fractional_grid_cell(coord_clean, cols, rows) {
        return Some(point_ring_directive(cx, cy, label, key));
    }

    // 4. Single grid cell: `C4`, `H12`
    if let Some((c, r)) = parse_grid_cell(coord_clean, cols, rows) {
        return Some(grid_box_directive(c, r, c, r, cols, rows, label));
    }

    // 5. Space-separated grid cell inside brackets: `[[H 7]]` or `[[H seven]]`
    let parts: Vec<&str> = coord_clean.split_whitespace().collect();
    if parts.len() == 2 && parts[0].len() == 1 {
        let ch = parts[0].as_bytes()[0].to_ascii_uppercase();
        if ch.is_ascii_uppercase() && (ch - b'A') < cols {
            if let Some(r) = parse_spoken_row(parts[1], rows) {
                return Some(grid_box_directive(
                    ch - b'A',
                    r,
                    ch - b'A',
                    r,
                    cols,
                    rows,
                    label,
                ));
            }
        }
    }

    // 6. Numeric coordinates (`45, 32`, `X=45 Y=32`, `250, 400, 150, 100`)
    let nums = extract_numeric_tokens(coord_clean);
    if nums.len() == 2 {
        let scale = if nums[0] > 100.0 || nums[1] > 100.0 {
            1000.0
        } else {
            100.0
        };
        let cx = (nums[0] / scale).clamp(0.01, 0.99);
        let cy = (nums[1] / scale).clamp(0.01, 0.99);
        return Some(point_ring_directive(
            cx,
            cy,
            label,
            format!("pt:{:.0},{:.0}", cx * 1000.0, cy * 1000.0),
        ));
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

/// Extracts numeric values from a string like `"45, 32"` or `"X=45, Y=32"` or `"x: 45% y: 32%"`.
fn extract_numeric_tokens(s: &str) -> Vec<f32> {
    let mut out = Vec::new();
    for raw in s.split(|c: char| c == ',' || c.is_whitespace()) {
        let t = raw.trim();
        if t.is_empty() {
            continue;
        }
        let stripped = t
            .strip_prefix("x=")
            .or_else(|| t.strip_prefix("X="))
            .or_else(|| t.strip_prefix("y="))
            .or_else(|| t.strip_prefix("Y="))
            .or_else(|| t.strip_prefix("x:"))
            .or_else(|| t.strip_prefix("X:"))
            .or_else(|| t.strip_prefix("y:"))
            .or_else(|| t.strip_prefix("Y:"))
            .unwrap_or(t)
            .trim_end_matches('%');
        if stripped.eq_ignore_ascii_case("x") || stripped.eq_ignore_ascii_case("y") {
            continue;
        }
        if let Ok(v) = stripped.parse::<f32>() {
            if v >= 0.0 && v <= 1000.0 {
                out.push(v);
            }
        } else {
            // Non-numeric word inside body -> not a pure numeric coordinate tuple
            return Vec::new();
        }
    }
    out
}

#[derive(Debug, Clone)]
struct WordSpan<'a> {
    raw: &'a str,
    lower: String,
    start: usize,
    end: usize,
}

fn tokenize_spans(text: &str) -> Vec<WordSpan<'_>> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for (idx, ch) in text.char_indices() {
        if ch.is_whitespace() {
            if let Some(s) = start.take() {
                let raw = &text[s..idx];
                let lower = raw
                    .trim_matches(|c: char| {
                        !c.is_alphanumeric() && c != '-' && c != ':' && c != '\'' && c != '.'
                    })
                    .trim_end_matches('.')
                    .to_ascii_lowercase();
                out.push(WordSpan {
                    raw,
                    lower,
                    start: s,
                    end: idx,
                });
            }
        } else if start.is_none() {
            start = Some(idx);
        }
    }
    if let Some(s) = start {
        let raw = &text[s..];
        let lower = raw
            .trim_matches(|c: char| {
                !c.is_alphanumeric() && c != '-' && c != ':' && c != '\'' && c != '.'
            })
            .trim_end_matches('.')
            .to_ascii_lowercase();
        out.push(WordSpan {
            raw,
            lower,
            start: s,
            end: text.len(),
        });
    }
    out
}

fn is_unit_word(w: &str) -> bool {
    matches!(
        w,
        "minute"
            | "minutes"
            | "min"
            | "second"
            | "seconds"
            | "sec"
            | "hour"
            | "hours"
            | "day"
            | "days"
            | "week"
            | "weeks"
            | "month"
            | "months"
            | "year"
            | "years"
            | "am"
            | "pm"
            | "step"
            | "steps"
            | "percent"
            | "px"
            | "pixels"
            | "dollars"
            | "bucks"
            | "times"
            | "way"
            | "ways"
            | "part"
            | "parts"
            | "item"
            | "items"
            | "page"
            | "pages"
            | "line"
            | "lines"
    )
}

/// Attempts to parse a spoken numeric `(x, y)` 0..100 pair starting at token `idx`:
/// - `45, 32` / `45 32` / `45 comma 32` / `45 by 32`
/// - `X 45, Y 32` / `X equals 45, Y equals 32` / `X is 45 and Y is 32`
/// Returns `(cx_norm, cy_norm, tokens_consumed)`.
fn try_parse_xy_pair(spans: &[WordSpan<'_>], idx: usize) -> Option<(f32, f32, usize)> {
    let mut k = idx;
    let mut explicit_x = false;
    if spans.get(k)?.lower == "x" {
        explicit_x = true;
        k += 1;
        if let Some(sp) = spans.get(k) {
            if matches!(sp.lower.as_str(), "is" | "equals" | "at" | "=") {
                k += 1;
            }
        }
    }
    let tok_x = spans.get(k)?;
    // Reject time formats like `10:30`
    if tok_x.raw.contains(':') {
        return None;
    }
    let x_val = parse_pct_coord(tok_x.raw)?;
    k += 1;

    // Optional separator between X and Y (`comma`, `by`, `and`, `y`, `y equals`, `y is`)
    let mut explicit_y = false;
    if let Some(sp) = spans.get(k) {
        if matches!(sp.lower.as_str(), "comma" | "by" | "and") {
            k += 1;
        }
    }
    if let Some(sp) = spans.get(k) {
        if sp.lower == "y" {
            explicit_y = true;
            k += 1;
            if let Some(sp2) = spans.get(k) {
                if matches!(sp2.lower.as_str(), "is" | "equals" | "at" | "=") {
                    k += 1;
                }
            }
        }
    }

    if explicit_x && !explicit_y {
        return None;
    }

    let tok_y = spans.get(k)?;
    if tok_y.raw.contains(':') {
        return None;
    }
    let y_val = parse_pct_coord(tok_y.raw)?;
    k += 1;

    // Guard against trailing time/unit words ("45 32 minutes", "10 30 am") or 3-number lists ("10, 20, 30")
    if let Some(after) = spans.get(k) {
        if is_unit_word(&after.lower) {
            return None;
        }
        if !explicit_x && parse_pct_coord(after.raw).is_some() && tok_y.raw.ends_with(',') {
            return None; // looks like a list "10, 20, 30"
        }
    }

    Some((x_val / 100.0, y_val / 100.0, k - idx))
}

/// Attempts to parse a grid cell/range starting at `idx`.
/// Returns `(c1, r1, c2, r2, tokens_consumed)`.
fn try_parse_coord_tokens(
    spans: &[WordSpan<'_>],
    idx: usize,
    cols: u8,
    rows: u8,
    allow_split: bool,
    allow_lowercase_split_a_i: bool,
) -> Option<(u8, u8, u8, u8, usize)> {
    let (c1, r1, used1) = try_parse_single_coord_token(
        spans,
        idx,
        cols,
        rows,
        allow_split,
        allow_lowercase_split_a_i,
    )?;

    let single_clean = spans[idx]
        .raw
        .trim_matches(|c: char| !c.is_alphanumeric() && c != ':' && c != '-');
    for sep in [':', '-'] {
        if let Some((a, b)) = single_clean.split_once(sep) {
            if let (Some((rc1, rr1)), Some((rc2, rr2))) =
                (parse_grid_cell(a, cols, rows), parse_grid_cell(b, cols, rows))
            {
                return Some((rc1, rr1, rc2, rr2, 1));
            }
        }
    }

    let next_idx = idx + used1;
    if next_idx + 1 < spans.len() {
        let sep = spans[next_idx].lower.as_str();
        if matches!(sep, "to" | "through" | "thru" | "-") {
            if let Some((c2, r2, used2)) = try_parse_single_coord_token(
                spans,
                next_idx + 1,
                cols,
                rows,
                allow_split,
                allow_lowercase_split_a_i,
            ) {
                return Some((c1, r1, c2, r2, used1 + 1 + used2));
            }
        }
    }

    Some((c1, r1, c1, r1, used1))
}

fn try_parse_single_coord_token(
    spans: &[WordSpan<'_>],
    idx: usize,
    cols: u8,
    rows: u8,
    allow_split: bool,
    allow_lowercase_split_a_i: bool,
) -> Option<(u8, u8, usize)> {
    let tok = spans.get(idx)?;
    let trimmed = tok
        .raw
        .trim_matches(|c: char| !c.is_alphanumeric() && c != '-' && c != ':');

    if trimmed.contains(':') {
        let parts: Vec<&str> = trimmed.split(':').collect();
        if parts.len() == 2
            && parse_grid_cell(parts[0], cols, rows).is_some()
            && parse_grid_cell(parts[1], cols, rows).is_some()
        {
            let (c, r) = parse_grid_cell(parts[0], cols, rows)?;
            return Some((c, r, 1));
        }
    }

    if let Some((c, r)) = parse_grid_cell(trimmed, cols, rows) {
        return Some((c, r, 1));
    }

    if allow_split && idx + 1 < spans.len() {
        let first_clean = tok.raw.trim_matches(|c: char| !c.is_alphabetic());
        if first_clean.len() == 1 {
            let b = first_clean.as_bytes()[0];
            if b.is_ascii_alphabetic() {
                let upper = b.to_ascii_uppercase();
                let is_lower_article = first_clean == "a" || first_clean == "i";
                if (!is_lower_article || allow_lowercase_split_a_i) && (upper - b'A') < cols {
                    let second = &spans[idx + 1];
                    if let Some(r) = parse_spoken_row(&second.lower, rows) {
                        if let Some(after) = spans.get(idx + 2) {
                            if is_unit_word(&after.lower) {
                                return None;
                            }
                        }
                        return Some((upper - b'A', r, 2));
                    }
                }
            }
        }
    }

    None
}

fn is_pointing_verb(w: &str) -> bool {
    matches!(
        w,
        "point"
            | "pointing"
            | "pointed"
            | "highlight"
            | "highlighting"
            | "highlighted"
            | "mark"
            | "marking"
            | "tag"
            | "tagging"
            | "pinpoint"
            | "pinpointing"
    )
}

fn is_grid_noun(w: &str) -> bool {
    matches!(
        w,
        "cell"
            | "grid"
            | "square"
            | "box"
            | "tile"
            | "coordinate"
            | "coordinates"
            | "coords"
            | "coord"
    )
}

fn is_location_noun(w: &str) -> bool {
    matches!(
        w,
        "area" | "region" | "spot" | "section" | "target" | "location" | "position"
    )
}

fn is_leading_filler(w: &str) -> bool {
    matches!(
        w,
        "ok" | "okay"
            | "alright"
            | "sure"
            | "right"
            | "yes"
            | "yeah"
            | "so"
            | "now"
            | "here"
            | "well"
            | "got"
            | "it"
            | "let"
            | "me"
            | "let's"
            | "i'll"
            | "i'm"
            | "i"
            | "will"
            | "can"
    )
}

fn is_key_press_verb(w: &str) -> bool {
    matches!(
        w,
        "press" | "hit" | "push" | "key" | "shortcut" | "hold" | "tap"
    )
}

/// Extracts all coordinate directives (0–100 Precision Ruler `[[45, 32]]`, boxes `[[20, 5 : 80, 12]]`,
/// Alpha Grid `[[H6]]`, fractional `[[H6.5]]`, `"between H6 and I6"`, and spoken cues like
/// `"Okay, point at 45, 32"`, `"at X 45, Y 32"`, `"Okay, point at H3"`) and returns a clean caption
/// with ALL coordinate chatter stripped out.
pub fn parse_and_strip_directives(text: &str, cols: u8, rows: u8) -> FilteredCaption {
    let mut directives = Vec::new();
    let mut cleaned = String::with_capacity(text.len());
    let mut cursor = 0usize;

    // Pass 1: Extract & strip explicit `[[...]]`, `[...]`, and strict `(...)` coordinate tags
    while cursor < text.len() {
        let rest = &text[cursor..];
        if rest.starts_with("[[") {
            if let Some(end_rel) = rest[2..].find("]]") {
                let inner = &rest[2..2 + end_rel];
                if let Some(dir) = parse_bracket_body(inner, cols, rows) {
                    directives.push(dir);
                    cursor += 2 + end_rel + 2;
                    continue;
                }
            }
        } else if rest.starts_with('[') {
            if let Some(end_rel) = rest[1..].find(']') {
                let inner = &rest[1..1 + end_rel];
                if let Some(dir) = parse_bracket_body(inner, cols, rows) {
                    directives.push(dir);
                    cursor += 1 + end_rel + 1;
                    continue;
                }
            }
        } else if rest.starts_with('(') {
            if let Some(end_rel) = rest[1..].find(')') {
                let inner = &rest[1..1 + end_rel];
                let trimmed = inner.trim();
                let is_strict = parse_grid_cell(trimmed, cols, rows).is_some()
                    || parse_fractional_grid_cell(trimmed, cols, rows).is_some()
                    || extract_numeric_tokens(trimmed).len() == 2
                    || [":", "-", " to "].iter().any(|sep| {
                        trimmed.split_once(sep).map_or(false, |(a, b)| {
                            (parse_grid_cell(a, cols, rows).is_some()
                                && parse_grid_cell(b, cols, rows).is_some())
                                || (extract_numeric_tokens(a).len() == 2
                                    && extract_numeric_tokens(b).len() == 2)
                        })
                    });
                if is_strict {
                    if let Some(dir) = parse_bracket_body(trimmed, cols, rows) {
                        directives.push(dir);
                        cursor += 1 + end_rel + 1;
                        continue;
                    }
                }
            }
        }
        let ch = rest.chars().next().unwrap();
        cleaned.push(ch);
        cursor += ch.len_utf8();
    }

    // Pass 2: Handle spoken Gemini Live bracket phrases
    let lower_check = cleaned.to_ascii_lowercase();
    if lower_check.contains("bracket") {
        let mut rebuilt = String::with_capacity(cleaned.len());
        let mut pos = 0usize;
        while pos < cleaned.len() {
            let sub = &cleaned[pos..];
            let sub_low = sub.to_ascii_lowercase();
            let mut matched_len = 0usize;

            for (open_pat, close_pat) in [
                ("bracket bracket", "bracket bracket"),
                ("open bracket", "close bracket"),
                ("left bracket", "right bracket"),
                ("double bracket", "double bracket"),
                ("double brackets", "double brackets"),
            ] {
                if sub_low.starts_with(open_pat) {
                    let after_open = open_pat.len();
                    if let Some(close_rel) = sub_low[after_open..].find(close_pat) {
                        let inner = &sub[after_open..after_open + close_rel];
                        if let Some(dir) = parse_bracket_body(inner, cols, rows) {
                            directives.push(dir);
                            matched_len = after_open + close_rel + close_pat.len();
                            break;
                        }
                    }
                }
            }

            if matched_len == 0 {
                for single_open in ["double bracket ", "double brackets ", "bracket "] {
                    if sub_low.starts_with(single_open) {
                        let rest_after = &sub[single_open.len()..];
                        let first_word = rest_after.split_whitespace().next().unwrap_or("");
                        let first_clean = first_word
                            .trim_matches(|c: char| !c.is_alphanumeric() && c != ':' && c != '-');
                        if let Some(dir) = parse_bracket_body(first_clean, cols, rows) {
                            directives.push(dir);
                            let mut end_rel = single_open.len() + first_word.len();
                            let after_word = &sub[end_rel..].trim_start();
                            if after_word.to_ascii_lowercase().starts_with("bracket") {
                                let ws = sub[end_rel..].len() - after_word.len();
                                end_rel += ws + "bracket".len();
                            }
                            matched_len = end_rel;
                            break;
                        }
                    }
                }
            }

            if matched_len > 0 {
                pos += matched_len;
                continue;
            }
            let ch = sub.chars().next().unwrap();
            rebuilt.push(ch);
            pos += ch.len_utf8();
        }
        cleaned = rebuilt;
    }

    // Pass 3: Natural spoken coordinate phrases — handles BOTH Precision `0..100` (`X 45, Y 32`,
    // `point at 45, 32`, `from 20, 5 to 80, 12`) AND Alpha Grid (`point at H3`, `between H6 and I6`,
    // `cell H6.5`, `in cell K 12`, `grid B4 to D6`), extracting & stripping ALL matches cleanly.
    let mut stripped_from_start = false;
    {
        let spans = tokenize_spans(&cleaned);
        let mut removals: Vec<(usize, usize)> = Vec::new();
        let mut i = 0usize;

        while i < spans.len() {
            let w = spans[i].lower.as_str();

            // Group 0: Midpoint between two grid cells ("between H6 and I6", "halfway between cell H6 and cell H7")
            if w == "between" {
                let mut j = i + 1;
                if j < spans.len() && is_grid_noun(&spans[j].lower) {
                    j += 1;
                }
                if let Some((c1, r1, used1)) =
                    try_parse_single_coord_token(&spans, j, cols, rows, true, false)
                {
                    let mut k = j + used1;
                    if k < spans.len() && spans[k].lower == "and" {
                        k += 1;
                        if k < spans.len() && is_grid_noun(&spans[k].lower) {
                            k += 1;
                        }
                        if let Some((c2, r2, used2)) =
                            try_parse_single_coord_token(&spans, k, cols, rows, true, false)
                        {
                            let cx = ((c1 as f32 + 0.5) + (c2 as f32 + 0.5)) * 0.5 / cols as f32;
                            let cy = ((r1 as f32 + 0.5) + (r2 as f32 + 0.5)) * 0.5 / rows as f32;
                            let key = format!(
                                "mid:{}{}-{}{}",
                                col_letter(c1),
                                r1 + 1,
                                col_letter(c2),
                                r2 + 1
                            );
                            directives.push(point_ring_directive(cx, cy, String::new(), key));

                            let mut strip_start_idx = i;
                            if strip_start_idx > 0
                                && matches!(
                                    spans[strip_start_idx - 1].lower.as_str(),
                                    "halfway" | "right" | "in" | "at"
                                )
                            {
                                strip_start_idx -= 1;
                            }
                            if strip_start_idx == 0 {
                                stripped_from_start = true;
                            }
                            let strip_end_idx = k + used2 - 1;
                            let rem_start = spans[strip_start_idx].start;
                            let mut rem_end = spans[strip_end_idx].end;
                            if spans[strip_end_idx].raw.ends_with('.')
                                || spans[strip_end_idx].raw.ends_with('!')
                                || spans[strip_end_idx].raw.ends_with('?')
                                || spans[strip_end_idx].raw.ends_with(',')
                            {
                                rem_end = rem_end.saturating_sub(1);
                            }
                            removals.push((rem_start, rem_end));
                            i = strip_end_idx + 1;
                            continue;
                        }
                    }
                }
            }

            // Group 0b: Explicit `X 45, Y 32` / `X equals 45, Y equals 32` anywhere
            if w == "x" {
                if let Some((cx, cy, used)) = try_parse_xy_pair(&spans, i) {
                    directives.push(point_ring_directive(
                        cx,
                        cy,
                        String::new(),
                        format!("pt:{:.0},{:.0}", cx * 1000.0, cy * 1000.0),
                    ));
                    let mut strip_start_idx = i;
                    if strip_start_idx > 0
                        && matches!(
                            spans[strip_start_idx - 1].lower.as_str(),
                            "at" | "in" | "on" | "to" | "near" | "coordinates" | "coordinate"
                        )
                    {
                        strip_start_idx -= 1;
                    }
                    if strip_start_idx > 0 && is_pointing_verb(&spans[strip_start_idx - 1].lower) {
                        strip_start_idx -= 1;
                    }
                    if strip_start_idx == 0 {
                        stripped_from_start = true;
                    }
                    let strip_end_idx = i + used - 1;
                    let rem_start = spans[strip_start_idx].start;
                    let mut rem_end = spans[strip_end_idx].end;
                    if spans[strip_end_idx].raw.ends_with('.')
                        || spans[strip_end_idx].raw.ends_with('!')
                        || spans[strip_end_idx].raw.ends_with('?')
                        || spans[strip_end_idx].raw.ends_with(',')
                    {
                        rem_end = rem_end.saturating_sub(1);
                    }
                    removals.push((rem_start, rem_end));
                    i = strip_end_idx + 1;
                    continue;
                }
            }

            // Group A: Pointing / highlighting verbs (`point at 45, 32`, `point at H3`, `highlight from 20, 5 to 80, 12`)
            if is_pointing_verb(w) {
                let mut j = i + 1;
                let mut saw_grid_noun = false;
                while j < spans.len() && j <= i + 5 {
                    let nw = spans[j].lower.as_str();
                    if matches!(
                        nw,
                        "at" | "to" | "out" | "on" | "in" | "the" | "you" | "me" | "from"
                    ) {
                        j += 1;
                    } else if is_grid_noun(nw) || is_location_noun(nw) {
                        saw_grid_noun = true;
                        j += 1;
                    } else {
                        break;
                    }
                }

                // Try numeric `(x, y)` or box `x1, y1 to x2, y2` first, then fractional/alpha grid
                let matched_dir: Option<(ParsedDirective, usize)> = if let Some((x1, y1, used1)) =
                    try_parse_xy_pair(&spans, j)
                {
                    let next_k = j + used1;
                    if next_k + 1 < spans.len()
                        && matches!(spans[next_k].lower.as_str(), "to" | "through" | "-")
                    {
                        if let Some((x2, y2, used2)) = try_parse_xy_pair(&spans, next_k + 1) {
                            Some((
                                corners_box_directive(
                                    x1,
                                    y1,
                                    x2,
                                    y2,
                                    String::new(),
                                    format!(
                                        "box:{:.0},{:.0}:{:.0},{:.0}",
                                        x1 * 100.0,
                                        y1 * 100.0,
                                        x2 * 100.0,
                                        y2 * 100.0
                                    ),
                                ),
                                used1 + 1 + used2,
                            ))
                        } else {
                            Some((
                                point_ring_directive(
                                    x1,
                                    y1,
                                    String::new(),
                                    format!("pt:{:.0},{:.0}", x1 * 1000.0, y1 * 1000.0),
                                ),
                                used1,
                            ))
                        }
                    } else {
                        Some((
                            point_ring_directive(
                                x1,
                                y1,
                                String::new(),
                                format!("pt:{:.0},{:.0}", x1 * 1000.0, y1 * 1000.0),
                            ),
                            used1,
                        ))
                    }
                } else if let Some((cx, cy, key)) = spans
                    .get(j)
                    .and_then(|t| parse_fractional_grid_cell(t.raw.trim_matches(|c: char| !c.is_alphanumeric() && c != '.'), cols, rows))
                {
                    Some((point_ring_directive(cx, cy, String::new(), key), 1))
                } else if let Some((c1, r1, c2, r2, used)) =
                    try_parse_coord_tokens(&spans, j, cols, rows, true, saw_grid_noun)
                {
                    Some((
                        grid_box_directive(c1, r1, c2, r2, cols, rows, String::new()),
                        used,
                    ))
                } else {
                    None
                };

                if let Some((dir, used)) = matched_dir {
                    directives.push(dir);

                    let mut strip_start_idx = i;
                    let mut back = i;
                    let mut back_steps = 0usize;
                    while back > 0 && back_steps < 4 {
                        let prev = &spans[back - 1];
                        if prev.raw.ends_with('.')
                            || prev.raw.ends_with('!')
                            || prev.raw.ends_with('?')
                        {
                            break;
                        }
                        if is_leading_filler(&prev.lower) {
                            strip_start_idx = back - 1;
                            back -= 1;
                            back_steps += 1;
                        } else {
                            break;
                        }
                    }

                    let mut strip_end_idx = j + used - 1;
                    if strip_end_idx + 2 < spans.len() {
                        let t1 = spans[strip_end_idx + 1].lower.as_str();
                        let t2 = spans[strip_end_idx + 2].lower.as_str();
                        if (t1 == "right" && (t2 == "now" || t2 == "here"))
                            || (t1 == "for" && t2 == "you")
                        {
                            strip_end_idx += 2;
                        }
                    }

                    if strip_start_idx == 0 {
                        stripped_from_start = true;
                    }
                    let rem_start = spans[strip_start_idx].start;
                    let mut rem_end = spans[strip_end_idx].end;
                    if strip_start_idx > 0 && spans[strip_end_idx].raw.ends_with('.') {
                        rem_end = rem_end.saturating_sub(1);
                    }
                    removals.push((rem_start, rem_end));
                    i = strip_end_idx + 1;
                    continue;
                }
            }

            // Group B: Grid / coordinate noun phrases (`coordinates 45, 32`, `in cell H12`, `cell H6.5`, `grid B4 to D6`)
            if is_grid_noun(w) {
                let mut j = i + 1;
                if j < spans.len() && is_grid_noun(&spans[j].lower) {
                    j += 1;
                }
                if j < spans.len()
                    && matches!(spans[j].lower.as_str(), "at" | "in" | "on" | "is" | "are")
                {
                    j += 1;
                }

                let matched_dir: Option<(ParsedDirective, usize)> = if let Some((x1, y1, used1)) =
                    try_parse_xy_pair(&spans, j)
                {
                    Some((
                        point_ring_directive(
                            x1,
                            y1,
                            String::new(),
                            format!("pt:{:.0},{:.0}", x1 * 1000.0, y1 * 1000.0),
                        ),
                        used1,
                    ))
                } else if let Some((cx, cy, key)) = spans
                    .get(j)
                    .and_then(|t| parse_fractional_grid_cell(t.raw.trim_matches(|c: char| !c.is_alphanumeric() && c != '.'), cols, rows))
                {
                    Some((point_ring_directive(cx, cy, String::new(), key), 1))
                } else if let Some((c1, r1, c2, r2, used)) =
                    try_parse_coord_tokens(&spans, j, cols, rows, true, true)
                {
                    Some((
                        grid_box_directive(c1, r1, c2, r2, cols, rows, String::new()),
                        used,
                    ))
                } else {
                    None
                };

                if let Some((dir, used)) = matched_dir {
                    directives.push(dir);
                    let mut strip_start_idx = i;
                    if strip_start_idx > 0 && spans[strip_start_idx - 1].lower == "the" {
                        strip_start_idx -= 1;
                    }
                    if strip_start_idx > 0
                        && matches!(
                            spans[strip_start_idx - 1].lower.as_str(),
                            "in" | "at"
                                | "on"
                                | "to"
                                | "under"
                                | "near"
                                | "around"
                                | "inside"
                                | "over"
                        )
                    {
                        strip_start_idx -= 1;
                    }
                    if strip_start_idx == 0 {
                        stripped_from_start = true;
                    }
                    let strip_end_idx = j + used - 1;
                    let rem_start = spans[strip_start_idx].start;
                    let mut rem_end = spans[strip_end_idx].end;
                    if spans[strip_end_idx].raw.ends_with('.')
                        || spans[strip_end_idx].raw.ends_with('!')
                        || spans[strip_end_idx].raw.ends_with('?')
                        || spans[strip_end_idx].raw.ends_with(',')
                    {
                        rem_end = rem_end.saturating_sub(1);
                    }
                    removals.push((rem_start, rem_end));
                    i = strip_end_idx + 1;
                    continue;
                }
            }

            // Group C: Preposition + coordinate (`at 45, 32`, `at H3`, `in K12`, `on B4 to D6`)
            if matches!(
                w,
                "at" | "in" | "on" | "to" | "near" | "around" | "over" | "location"
            ) {
                let prev_is_key_verb = i > 0 && is_key_press_verb(&spans[i - 1].lower);
                if !prev_is_key_verb {
                    // For preposition + numeric pair, require comma/explicit separator (`at 45, 32` or `at X 45 Y 32`)
                    let numeric_ok = spans
                        .get(i + 1)
                        .map_or(false, |t| t.raw.ends_with(',') || t.lower == "x")
                        || spans
                            .get(i + 2)
                            .map_or(false, |t| matches!(t.lower.as_str(), "comma" | "by"));

                    let matched_dir: Option<(ParsedDirective, usize)> = if numeric_ok {
                        try_parse_xy_pair(&spans, i + 1).map(|(x1, y1, used)| {
                            (
                                point_ring_directive(
                                    x1,
                                    y1,
                                    String::new(),
                                    format!("pt:{:.0},{:.0}", x1 * 1000.0, y1 * 1000.0),
                                ),
                                used,
                            )
                        })
                    } else if let Some((cx, cy, key)) = spans.get(i + 1).and_then(|t| {
                        parse_fractional_grid_cell(
                            t.raw.trim_matches(|c: char| !c.is_alphanumeric() && c != '.'),
                            cols,
                            rows,
                        )
                    }) {
                        Some((point_ring_directive(cx, cy, String::new(), key), 1))
                    } else {
                        try_parse_coord_tokens(&spans, i + 1, cols, rows, true, false).map(
                            |(c1, r1, c2, r2, used)| {
                                (
                                    grid_box_directive(c1, r1, c2, r2, cols, rows, String::new()),
                                    used,
                                )
                            },
                        )
                    };

                    if let Some((dir, used)) = matched_dir {
                        directives.push(dir);
                        let strip_end_idx = i + used;
                        if i == 0 {
                            stripped_from_start = true;
                        }
                        let rem_start = spans[i].start;
                        let mut rem_end = spans[strip_end_idx].end;
                        if spans[strip_end_idx].raw.ends_with('.')
                            || spans[strip_end_idx].raw.ends_with('!')
                            || spans[strip_end_idx].raw.ends_with('?')
                            || spans[strip_end_idx].raw.ends_with(',')
                        {
                            rem_end = rem_end.saturating_sub(1);
                        }
                        removals.push((rem_start, rem_end));
                        i = strip_end_idx + 1;
                        continue;
                    }
                }
            }

            i += 1;
        }

        if !removals.is_empty() {
            let mut out = String::with_capacity(cleaned.len());
            let mut last = 0usize;
            for (s, e) in removals {
                if s >= last && e <= cleaned.len() {
                    out.push_str(&cleaned[last..s]);
                    last = e;
                }
            }
            out.push_str(&cleaned[last..]);
            cleaned = out;
        }
    }

    let mut normalized = cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace(" ,", ",")
        .replace(" .", ".")
        .replace(" !", "!")
        .replace(" ?", "?")
        .replace(",.", ".")
        .replace(", .", ".")
        .replace("..", ".")
        .trim()
        .to_string();

    if !directives.is_empty() {
        let trimmed_lead = normalized
            .trim_start_matches(|c: char| matches!(c, ',' | ';' | ':' | '-' | '.' | ' '))
            .to_string();
        if trimmed_lead.len() != normalized.len() {
            stripped_from_start = true;
            normalized = trimmed_lead;
        }
        if stripped_from_start {
            let mut chars = normalized.chars();
            if let Some(first) = chars.next() {
                normalized = format!("{}{}", first.to_uppercase(), chars.as_str());
            }
        }

        let filler_check = normalized
            .trim_matches(|c: char| !c.is_alphanumeric() && !c.is_whitespace() && c != '\'')
            .to_ascii_lowercase();
        if matches!(
            filler_check.as_str(),
            "" | "ok"
                | "okay"
                | "alright"
                | "sure"
                | "right"
                | "yes"
                | "yeah"
                | "got it"
                | "here"
                | "there"
                | "it's"
                | "it is"
                | "that's"
                | "that is"
                | "right here"
                | "right there"
                | "here it is"
                | "look"
                | "look here"
                | "point"
                | "pointing"
                | "highlighted"
        ) {
            normalized.clear();
        }
    }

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

/// Stamps either:
/// - **`"precision"` (Default)**: Clean 4-edge outer `0..100` coordinate rulers (ticks at every 2 / 5 / 10)
///   with ultra-light **dotted** 10% hairlines and only 9 subtle quarter-point calibration anchors —
///   leaving ~99% of your screen completely clear while enabling exact pinpoint targeting anywhere!
/// - **`"grid"`**: 4-edge outer `A..Z × 1..16` rulers with clean dotted interior gridlines and sparse anchors.
///
/// Returns `(framed_rgb, content_rect_norm)` where `content_rect_norm = (x0, y0, w, h)` in `0..1`
/// of the returned image so Direct Live tool calls un-project with zero offset.
pub fn stamp_reference_grid(
    src: &RgbImage,
    coord_mode: &str,
    cols: u8,
    rows: u8,
    show_banner: bool,
) -> (RgbImage, (f32, f32, f32, f32)) {
    let w = src.width();
    let h = src.height();
    if w < 160 || h < 120 || cols == 0 || rows == 0 {
        return (src.clone(), (0.0, 0.0, 1.0, 1.0));
    }

    let large = w >= 960;
    let is_precision = coord_mode != "grid";
    let ruler_top: u32 = if large { 24 } else { 16 };
    let ruler_bot: u32 = if large { 24 } else { 16 };
    let ruler_side: u32 = if is_precision {
        if large { 36 } else { 22 }
    } else if large {
        28
    } else {
        18
    };
    let banner_h: u32 = if show_banner {
        if large { 24 } else { 16 }
    } else {
        0
    };

    let out_w = w + ruler_side * 2;
    let out_h = h + banner_h + ruler_top + ruler_bot;
    let mut canvas = RgbImage::from_pixel(out_w, out_h, Rgb([8, 14, 24]));

    let screen_x0 = ruler_side;
    let screen_y0 = banner_h + ruler_top;

    // 1. Copy full untouched PC screen into center region
    for y in 0..h {
        for x in 0..w {
            canvas.put_pixel(screen_x0 + x, screen_y0 + y, *src.get_pixel(x, y));
        }
    }

    // 2. Persistent top AI instruction banner
    if show_banner {
        for y in 0..banner_h {
            for x in 0..out_w {
                canvas.put_pixel(x, y, Rgb([12, 30, 48]));
            }
        }
        for x in 0..out_w {
            canvas.put_pixel(x, banner_h - 1, Rgb([34, 211, 238]));
        }

        let banner_text = if is_precision {
            "POINTER ON (X/Y 0-100): OUTPUT [[45,32]] TO HIGHLIGHT MY SCREEN. NEVER SAY YOU CANT POINT."
                .to_string()
        } else {
            let last_col = col_letter(cols.saturating_sub(1));
            let ex_col = col_letter((cols / 2).min(cols.saturating_sub(1)));
            let ex_row = (rows / 2).max(2);
            format!(
                "POINTER ACTIVE (A-{},1-{}): OUTPUT [[{}{}]] TO HIGHLIGHT MY SCREEN. NEVER SAY YOU CANT POINT.",
                last_col, rows, ex_col, ex_row
            )
        };
        let chars: Vec<char> = banner_text.chars().collect();
        let b_scale = if (chars.len() as u32) * 12 + 16 <= out_w && banner_h >= 22 {
            2
        } else {
            1
        };
        let text_w = (chars.len() as u32) * (6 * b_scale);
        let tx = out_w.saturating_sub(text_w) / 2;
        let ty = banner_h.saturating_sub(7 * b_scale) / 2;
        for (idx, &ch) in chars.iter().enumerate() {
            draw_glyph(
                &mut canvas,
                tx + (idx as u32) * (6 * b_scale),
                ty,
                ch,
                b_scale,
                [224, 247, 250],
                1.0,
            );
        }
    }

    let line_rgb = [34u8, 211u8, 238u8];
    let tick_rgb = [103u8, 232u8, 249u8];

    // Crisp outer cyan border hugging the exact screen content rect
    for x in screen_x0..(screen_x0 + w) {
        blend_pixel(&mut canvas, x, screen_y0, line_rgb, 0.55);
        blend_pixel(&mut canvas, x, screen_y0 + h - 1, line_rgb, 0.55);
    }
    for y in screen_y0..(screen_y0 + h) {
        blend_pixel(&mut canvas, screen_x0, y, line_rgb, 0.55);
        blend_pixel(&mut canvas, screen_x0 + w - 1, y, line_rgb, 0.55);
    }

    if is_precision {
        // --- PRECISION 0..100 CONTINUOUS RULER MODE (99% UNOBSTRUCTED SCREEN) ---
        // Ultra-light DOTTED 10% interior guide lines (1 cyan dot every 6 px -> never obscures UI text!)
        for pct in (10..100).step_by(10) {
            let x = screen_x0 + ((pct as u32 * w) / 100).min(w - 1);
            let alpha = if pct == 50 { 0.34 } else { 0.22 };
            let step = if pct == 50 { 4 } else { 6 };
            for y in (screen_y0..(screen_y0 + h)).step_by(step) {
                blend_pixel(&mut canvas, x, y, line_rgb, alpha);
            }
        }
        for pct in (10..100).step_by(10) {
            let y = screen_y0 + ((pct as u32 * h) / 100).min(h - 1);
            let alpha = if pct == 50 { 0.34 } else { 0.22 };
            let step = if pct == 50 { 4 } else { 6 };
            for x in (screen_x0..(screen_x0 + w)).step_by(step) {
                blend_pixel(&mut canvas, x, y, line_rgb, alpha);
            }
        }

        // Subtle 5% midpoint micro-crosshairs (`+` 3px) inside the screen
        for yp in (5..100).step_by(10) {
            let y = screen_y0 + ((yp as u32 * h) / 100).min(h - 1);
            for xp in (5..100).step_by(10) {
                let x = screen_x0 + ((xp as u32 * w) / 100).min(w - 1);
                blend_pixel(&mut canvas, x, y, tick_rgb, 0.28);
                blend_pixel(&mut canvas, x.saturating_sub(1), y, tick_rgb, 0.20);
                blend_pixel(&mut canvas, x + 1, y, tick_rgb, 0.20);
                blend_pixel(&mut canvas, x, y.saturating_sub(1), tick_rgb, 0.20);
                blend_pixel(&mut canvas, x, y + 1, tick_rgb, 0.20);
            }
        }

        // Top & Bottom X-Axis Rulers (0..100 with 2-unit micro-ticks, 5-unit mid-ticks, 10-unit labels)
        let label_scale = if large { 2 } else { 1 };
        for pct in (0..=100).step_by(2) {
            let x = screen_x0 + ((pct as u32 * (w - 1)) / 100);
            let tick_len = if pct % 10 == 0 {
                7
            } else if pct % 5 == 0 {
                5
            } else {
                3
            };
            let t_alpha = if pct % 10 == 0 { 0.85 } else if pct % 5 == 0 { 0.55 } else { 0.28 };
            for dy in 1..=tick_len {
                blend_pixel(&mut canvas, x, screen_y0.saturating_sub(dy), tick_rgb, t_alpha);
                blend_pixel(&mut canvas, x, screen_y0 + h - 1 + dy, tick_rgb, t_alpha);
            }
        }

        for pct in (0..=100).step_by(10) {
            let x = screen_x0 + ((pct as u32 * (w - 1)) / 100);
            let label = format!("{}", pct);
            let chars: Vec<char> = label.chars().collect();
            let text_w = (chars.len() as u32) * (6 * label_scale);
            let gx = x
                .saturating_sub(text_w / 2)
                .clamp(screen_x0.saturating_sub(8), out_w.saturating_sub(text_w + 2));
            let top_gy = banner_h + 2;
            let bot_gy = screen_y0 + h + ruler_bot.saturating_sub(7 * label_scale + 2);
            for (idx, &ch) in chars.iter().enumerate() {
                let col = if pct == 50 { [255, 255, 255] } else { [103, 232, 249] };
                draw_glyph(&mut canvas, gx + (idx as u32) * (6 * label_scale), top_gy, ch, label_scale, col, 1.0);
                draw_glyph(&mut canvas, gx + (idx as u32) * (6 * label_scale), bot_gy, ch, label_scale, col, 1.0);
            }
        }

        // Left & Right Y-Axis Rulers (0..100 with 2-unit micro-ticks, 5-unit mid-ticks, 10-unit labels)
        for pct in (0..=100).step_by(2) {
            let y = screen_y0 + ((pct as u32 * (h - 1)) / 100);
            let tick_len = if pct % 10 == 0 {
                7
            } else if pct % 5 == 0 {
                5
            } else {
                3
            };
            let t_alpha = if pct % 10 == 0 { 0.85 } else if pct % 5 == 0 { 0.55 } else { 0.28 };
            for dx in 1..=tick_len {
                blend_pixel(&mut canvas, screen_x0.saturating_sub(dx), y, tick_rgb, t_alpha);
                blend_pixel(&mut canvas, screen_x0 + w - 1 + dx, y, tick_rgb, t_alpha);
            }
        }

        let y_scale = if large && h >= 640 { 2 } else { 1 };
        for pct in (0..=100).step_by(10) {
            let y = screen_y0 + ((pct as u32 * (h - 1)) / 100);
            let label = format!("{}", pct);
            let chars: Vec<char> = label.chars().collect();
            let text_w = (chars.len() as u32) * (5 * y_scale)
                + chars.len().saturating_sub(1) as u32 * y_scale;
            let gy = y
                .saturating_sub((7 * y_scale) / 2)
                .clamp(banner_h + 2, out_h.saturating_sub(7 * y_scale + 2));
            let left_gx = ruler_side.saturating_sub(text_w + 8);
            let right_gx = screen_x0 + w + 8;
            let col = if pct == 50 { [255, 255, 255] } else { [103, 232, 249] };
            for (idx, &ch) in chars.iter().enumerate() {
                draw_glyph(&mut canvas, left_gx + (idx as u32) * (6 * y_scale), gy, ch, y_scale, col, 1.0);
                draw_glyph(&mut canvas, right_gx + (idx as u32) * (6 * y_scale), gy, ch, y_scale, col, 1.0);
            }
        }

        // Only 9 tiny subtle quarter/center calibration anchors (`25,25`..`75,75`) — keeps UI 99% clean!
        for &yp in &[25u32, 50, 75] {
            let y = screen_y0 + (yp * h) / 100;
            for &xp in &[25u32, 50, 75] {
                let x = screen_x0 + (xp * w) / 100;
                let tag = format!("{},{}", xp, yp);
                let chars: Vec<char> = tag.chars().collect();
                draw_subtle_tag(&mut canvas, x + 3, y + 3, &chars, 1);
            }
        }
    } else {
        // --- CLASSIC ALPHA GRID MODE (DOTTED INTERIOR LINES FOR LOW CLUTTER) ---
        for c in 1..cols {
            let x = screen_x0 + ((c as u32 * w) / cols as u32).min(w - 1);
            let alpha = if c % 4 == 0 { 0.34 } else { 0.22 };
            let step = if c % 4 == 0 { 3 } else { 5 };
            for y in (screen_y0..(screen_y0 + h)).step_by(step) {
                blend_pixel(&mut canvas, x, y, line_rgb, alpha);
            }
        }
        for r in 1..rows {
            let y = screen_y0 + ((r as u32 * h) / rows as u32).min(h - 1);
            let alpha = if r % 4 == 0 { 0.34 } else { 0.22 };
            let step = if r % 4 == 0 { 3 } else { 5 };
            for x in (screen_x0..(screen_x0 + w)).step_by(step) {
                blend_pixel(&mut canvas, x, y, line_rgb, alpha);
            }
        }

        let cell_w = w / (cols as u32).max(1);
        let cell_h = h / (rows as u32).max(1);
        let col_scale = if large && cell_w >= 34 { 2 } else { 1 };
        let row_scale = if large && cell_h >= 28 { 2 } else { 1 };

        for c in 0..cols {
            let cx = screen_x0 + ((c as u32 * w) + (w / 2)) / cols as u32;
            let gx = cx.saturating_sub((5 * col_scale) / 2);
            let ch = col_letter(c);
            let top_gy = banner_h + ruler_top.saturating_sub(7 * col_scale) / 2;
            let bot_gy = screen_y0 + h + ruler_bot.saturating_sub(7 * col_scale) / 2;
            draw_glyph(&mut canvas, gx, top_gy, ch, col_scale, [103, 232, 249], 1.0);
            draw_glyph(&mut canvas, gx, bot_gy, ch, col_scale, [103, 232, 249], 1.0);
            if c > 0 {
                let tx = screen_x0 + (c as u32 * w) / cols as u32;
                for ty in banner_h..(banner_h + ruler_top) {
                    blend_pixel(&mut canvas, tx, ty, line_rgb, 0.30);
                }
                for ty in (screen_y0 + h)..out_h {
                    blend_pixel(&mut canvas, tx, ty, line_rgb, 0.30);
                }
            }
        }

        for r in 0..rows {
            let cy = screen_y0 + ((r as u32 * h) + (h / 2)) / rows as u32;
            let gy = cy.saturating_sub((7 * row_scale) / 2);
            let label = format!("{}", r + 1);
            let chars: Vec<char> = label.chars().collect();
            let text_w = (chars.len() as u32) * (5 * row_scale)
                + chars.len().saturating_sub(1) as u32 * row_scale;
            let left_gx = ruler_side.saturating_sub(text_w) / 2;
            let right_gx = screen_x0 + w + ruler_side.saturating_sub(text_w) / 2;
            for (idx, &ch) in chars.iter().enumerate() {
                draw_glyph(&mut canvas, left_gx + (idx as u32) * (6 * row_scale), gy, ch, row_scale, [103, 232, 249], 1.0);
                draw_glyph(&mut canvas, right_gx + (idx as u32) * (6 * row_scale), gy, ch, row_scale, [103, 232, 249], 1.0);
            }
            if r > 0 {
                let ty = screen_y0 + (r as u32 * h) / rows as u32;
                for tx in 0..ruler_side {
                    blend_pixel(&mut canvas, tx, ty, line_rgb, 0.30);
                }
                for tx in (screen_x0 + w)..out_w {
                    blend_pixel(&mut canvas, tx, ty, line_rgb, 0.30);
                }
            }
        }

        // Very sparse anchors (every 4th col × every 3rd row) to keep UI clean
        for r in (2..rows).step_by(3) {
            let cell_y = screen_y0 + (r as u32 * h) / rows as u32 + 3;
            for c in (3..cols).step_by(4) {
                let cell_x = screen_x0 + (c as u32 * w) / cols as u32 + 4;
                let tag = format!("{}{}", col_letter(c), r + 1);
                let chars: Vec<char> = tag.chars().collect();
                draw_subtle_tag(&mut canvas, cell_x, cell_y, &chars, 1);
            }
        }
    }

    let content_rect = (
        screen_x0 as f32 / out_w as f32,
        screen_y0 as f32 / out_h as f32,
        w as f32 / out_w as f32,
        h as f32 / out_h as f32,
    );
    (canvas, content_rect)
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
            0.78,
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
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '[' => [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        ']' => [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        ':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '\'' => [0x04, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00],
        '"' => [0x0A, 0x0A, 0x00, 0x00, 0x00, 0x00, 0x00],
        _ => [0x00; 7],
    }
}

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

pub fn sync_pointer_overlay(
    app: &AppHandle,
    state: &Arc<BridgeState>,
) -> Result<PointerSettings, String> {
    let settings = state.pointer_settings.read().clone();
    let monitor_id = state.config.read().monitor_id;
    let (mx, my, mw, mh) = resolve_active_monitor_rect(monitor_id);
    let (cols, rows) = compute_grid_dimensions(mw, mh, &settings.grid_density);
    {
        let mut s = state.pointer_settings.write();
        s.grid_cols = cols;
        s.grid_rows = rows;
    }
    state.pointer_frame_rev.fetch_add(1, Ordering::Relaxed);

    if settings.enabled {
        let win = if let Some(existing) = app.get_webview_window(POINTER_WINDOW_LABEL) {
            existing
        } else {
            WebviewWindowBuilder::new(
                app,
                POINTER_WINDOW_LABEL,
                WebviewUrl::App("index.html#pointer".into()),
            )
            .title(POINTER_WINDOW_TITLE)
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

        // xcap reports points on macOS and pixels on Windows; using pixels on a Retina Mac would make
        // the overlay cover only a quarter of the display.
        let _ = win.set_position(OverlayPosition::new(mx, my));
        let _ = win.set_size(OverlaySize::new(mw, mh));
        let _ = win.set_always_on_top(true);
        let _ = win.set_content_protected(settings.hide_from_capture);
        let _ = win.set_ignore_cursor_events(true);
        let _ = win.show();
        let mode_desc = if settings.coord_mode != "grid" {
            "0–100 Precision Ruler".to_string()
        } else {
            format!(
                "{} {}x{} grid A–{} / 1–{}",
                settings.grid_density,
                cols,
                rows,
                col_letter(cols - 1),
                rows
            )
        };
        state.push_log(
            "info",
            "pointer",
            format!(
                "Pointer Mode enabled ({}x{}, {}, banner {}, click-through active)",
                mw,
                mh,
                mode_desc,
                if settings.show_ai_banner { "ON" } else { "OFF" }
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

/// Honestly injects priming instructions over the real active route:
/// 1. **Direct Live active** -> Instant silent native text turn (`clientContent`) into Gemini/OpenAI WS.
/// 2. **Rooted LSPosed connected** -> Silent 16 kHz PCM into `0x02` -> hooked `AudioRecord`.
/// 3. **Unrooted Phone + Selected PC Speaker** -> Synthesizes TTS and plays out of the chosen PC
///    speaker (e.g. Laptop Built-in Speakers sitting next to the phone's mic while user wears headphones).
/// 4. **Unrooted Phone + No Speaker selected** -> Returns an honest error instead of faking success.
pub fn spawn_silent_mic_instruction_injection(
    state: Arc<BridgeState>,
    custom_prompt: Option<String>,
) -> Result<String, String> {
    if state.mic_injecting.load(Ordering::Relaxed) {
        return Err("Instruction injection is already in progress".to_string());
    }

    let (route, _) = state.resolve_injection_route();
    let (coord_mode, cols, rows, speaker_opt) = {
        let s = state.pointer_settings.read();
        (
            s.coord_mode.clone(),
            s.grid_cols,
            s.grid_rows,
            s.inject_output_device.clone(),
        )
    };

    // Route 1: Direct Live native silent text injection (0 ms audio, 100% reliable)
    if route == "direct-live" {
        let prompt = custom_prompt
            .filter(|p| !p.trim().is_empty())
            .unwrap_or_else(|| build_priming_prompt(&coord_mode, cols, rows));
        let _ = state.direct_text_tx.send(prompt);
        *state.mic_inject_status.write() =
            "Sent silently into Direct Live session — ready".to_string();
        state.push_log(
            "info",
            "pointer",
            "Injected pointer instructions silently into Direct Live session",
        );
        return Ok("Sent pointer instructions silently into Direct Live session.".to_string());
    }

    // Route 4: Unrooted phone with no acoustic speaker chosen -> be 100% honest (never fake success!)
    if route == "unrooted-blocked" {
        let msg = "Unrooted Android/iOS blocks software mic injection into Gemini Live. Select your Laptop Speakers in the 'Injection Speaker' dropdown so your phone's mic hears it, OR click 'Copy Gem Prompt' once (100% silent).".to_string();
        *state.mic_inject_status.write() = msg.clone();
        state.push_log("warn", "pointer", &msg);
        return Err(msg);
    }

    let spoken_script = custom_prompt
        .filter(|p| !p.trim().is_empty())
        .unwrap_or_else(|| build_spoken_priming_script(&coord_mode, cols, rows));

    state.mic_injecting.store(true, Ordering::Relaxed);
    *state.mic_inject_status.write() = "Synthesizing priming voice...".to_string();

    let state_bg = state.clone();
    let route_bg = route.clone();
    std::thread::Builder::new()
        .name("mirrorbridge-mic-inject".into())
        .spawn(move || {
            let result = synthesize_silent_pcm16_16k(&spoken_script);
            match result {
                Ok(samples) if !samples.is_empty() => {
                    let duration_s = samples.len() as f32 / TARGET_AUDIO_SAMPLE_RATE as f32;
                    if route_bg == "pc-speaker" {
                        let speaker = speaker_opt.unwrap_or_else(|| "__default__".to_string());
                        *state_bg.mic_inject_status.write() = format!(
                            "Speaking priming instructions via '{}' ({:.1}s) — keep phone mic nearby...",
                            speaker, duration_s
                        );
                        state_bg.push_log(
                            "info",
                            "pointer",
                            format!(
                                "Playing priming instructions via '{}' ({:.1}s) into phone microphone",
                                speaker, duration_s
                            ),
                        );
                        match play_pcm16_16k_on_output_device(
                            &speaker,
                            &samples,
                            &state_bg.mic_injecting,
                        ) {
                            Ok(()) => {
                                *state_bg.mic_inject_status.write() =
                                    format!("Spoke instructions via '{}' — check Gemini chat", speaker);
                                state_bg.push_log(
                                    "info",
                                    "pointer",
                                    format!("Speaker priming playback finished ({})", speaker),
                                );
                            }
                            Err(err) => {
                                *state_bg.mic_inject_status.write() =
                                    format!("Speaker playback failed: {}", err);
                                state_bg.push_log("warn", "pointer", format!("Speaker playback failed: {}", err));
                            }
                        }
                    } else {
                        // Rooted LSPosed silent software mic injection over WebSocket 0x02
                        state_bg.push_log(
                            "info",
                            "pointer",
                            format!(
                                "Injecting silent priming audio into LSPosed mic hook ({:.1}s — muted locally)",
                                duration_s
                            ),
                        );
                        let total_chunks =
                            (samples.len() + CHUNK_SAMPLES_16K - 1) / CHUNK_SAMPLES_16K;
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
                            let frame = Arc::new(encode_binary_frame(
                                MSG_AUDIO_PC_MIC,
                                now_ms(),
                                &pcm_bytes,
                            ));
                            let _ = state_bg.pc_mic_tx.send(frame);
                            let _ = state_bg.direct_mic_tx.send(Arc::new(pcm_i16));
                            state_bg.audio_tx_packets.fetch_add(1, Ordering::Relaxed);

                            let pct = (((idx + 1) * 100) / total_chunks.max(1)).min(100);
                            *state_bg.mic_inject_status.write() =
                                format!("Injecting into LSPosed mic ({}%)...", pct);
                            std::thread::sleep(Duration::from_millis(20));
                        }
                        *state_bg.mic_inject_status.write() =
                            "Injected silently into LSPosed mic — ready".to_string();
                        state_bg.push_log(
                            "info",
                            "pointer",
                            "Silent LSPosed mic priming complete — live mic restored",
                        );
                    }
                }
                Ok(_) => {
                    *state_bg.mic_inject_status.write() = "TTS produced empty audio".to_string();
                }
                Err(err) => {
                    *state_bg.mic_inject_status.write() = format!("Injection failed: {}", err);
                    state_bg.push_log("warn", "pointer", format!("TTS synthesis failed: {}", err));
                }
            }
            state_bg.mic_injecting.store(false, Ordering::Relaxed);
        })
        .map_err(|e| format!("Failed spawning injector thread: {}", e))?;

    if route == "pc-speaker" {
        Ok("Playing priming instructions through selected PC speaker into phone mic...".to_string())
    } else {
        Ok("Injecting Pointer Mode instructions silently through LSPosed mic hook...".to_string())
    }
}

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
$synth.Rate = 1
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
            "195",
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
    Err("OS TTS priming is supported on Windows and macOS; use Copy Gem Prompt or Direct Live mode.".to_string())
}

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
    fn dynamic_grid_adapts_across_aspect_ratios_and_densities() {
        assert_eq!(compute_grid_dimensions(1920, 1200, "fine"), (19, 12));
        assert_eq!(compute_grid_dimensions(1920, 1080, "fine"), (21, 12));
        assert_eq!(compute_grid_dimensions(3440, 1440, "fine"), (26, 11));
        assert_eq!(compute_grid_dimensions(1080, 1920, "fine"), (12, 21));
        assert_eq!(compute_grid_dimensions(1920, 1200, "ultra"), (26, 16));
        assert_eq!(compute_grid_dimensions(1920, 1080, "ultra"), (26, 15));
        assert_eq!(compute_grid_dimensions(1920, 1200, "standard"), (14, 9));
    }

    #[test]
    fn parses_precision_0_to_100_points_boxes_and_spoken_xy() {
        let p = parse_and_strip_directives("Click Settings [[45.5, 32 \"Settings\"]] now.", 19, 12);
        assert_eq!(p.clean_text, "Click Settings now.");
        assert_eq!(p.directives.len(), 1);
        let d = &p.directives[0];
        let cx = d.x + d.width * 0.5;
        let cy = d.y + d.height * 0.5;
        assert!((cx - 0.455).abs() < 0.002);
        assert!((cy - 0.32).abs() < 0.002);
        assert_eq!(d.label, "Settings");

        // Corner-to-corner box `[[20, 5 : 80, 12]]`
        let b = parse_and_strip_directives("Check the toolbar [[20, 5 : 80, 12]].", 19, 12);
        assert_eq!(b.clean_text, "Check the toolbar.");
        assert_eq!(b.directives.len(), 1);
        assert!((b.directives[0].x - 0.20).abs() < 0.001);
        assert!((b.directives[0].y - 0.05).abs() < 0.001);
        assert!((b.directives[0].width - 0.60).abs() < 0.001);
        assert!((b.directives[0].height - 0.07).abs() < 0.001);

        // Spoken precision coordinates stripped cleanly
        let s1 = parse_and_strip_directives("Okay, point at 45, 32.", 19, 12);
        assert_eq!(s1.directives.len(), 1);
        assert!(s1.clean_text.is_empty(), "got {:?}", s1.clean_text);

        let s2 = parse_and_strip_directives("Click the Save button at X 72, Y 18.", 19, 12);
        assert_eq!(s2.directives.len(), 1);
        assert_eq!(s2.clean_text, "Click the Save button.");
        let s2_cx = s2.directives[0].x + s2.directives[0].width * 0.5;
        let s2_cy = s2.directives[0].y + s2.directives[0].height * 0.5;
        assert!((s2_cx - 0.72).abs() < 0.002);
        assert!((s2_cy - 0.18).abs() < 0.002);
    }

    #[test]
    fn parses_in_between_and_fractional_grid_coordinates() {
        let mid = parse_and_strip_directives(
            "Click the icon halfway between H6 and I6 to continue.",
            19,
            12,
        );
        assert_eq!(mid.directives.len(), 1);
        assert_eq!(mid.clean_text, "Click the icon to continue.");
        // Midpoint between col 7 (H) and col 8 (I) is exactly x = 8.0 / 19.0
        let cx = mid.directives[0].x + mid.directives[0].width * 0.5;
        assert!((cx - (8.0 / 19.0)).abs() < 0.003);

        let frac = parse_and_strip_directives("Tap [[H6.5 \"Toggle\"]] now.", 19, 12);
        assert_eq!(frac.directives.len(), 1);
        assert_eq!(frac.clean_text, "Tap now.");
        let cy = frac.directives[0].y + frac.directives[0].height * 0.5;
        assert!((cy - (6.0 / 12.0)).abs() < 0.003);
    }

    #[test]
    fn strips_natural_spoken_pointing_phrases_completely() {
        let r1 = parse_and_strip_directives("Okay, point at H3.", 19, 12);
        assert_eq!(r1.directives.len(), 1);
        assert_eq!(r1.directives[0].raw_key, "H3");
        assert!(r1.clean_text.is_empty(), "got: {:?}", r1.clean_text);

        let r2 = parse_and_strip_directives(
            "Okay, point at H3, click the Settings button.",
            19,
            12,
        );
        assert_eq!(r2.directives.len(), 1);
        assert_eq!(r2.directives[0].raw_key, "H3");
        assert_eq!(r2.clean_text, "Click the Settings button.");

        let r3 = parse_and_strip_directives(
            "Click the Export icon in cell K 12 to save.",
            19,
            12,
        );
        assert_eq!(r3.directives.len(), 1);
        assert_eq!(r3.directives[0].raw_key, "K12");
        assert_eq!(r3.clean_text, "Click the Export icon to save.");
    }

    #[test]
    fn avoids_false_positives_on_normal_english_times_and_fn_keys() {
        for s in [
            "Take a 2 minute break and check B2B sales.",
            "Press F5 to refresh the browser window.",
            "Water is H2O and this monitor is 4K.",
            "Let me show you a 3D model in step 2.",
            "The meeting is at 10:30 AM tomorrow.",
            "Count 10, 20, 30 seconds before retrying.",
        ] {
            let res = parse_and_strip_directives(s, 26, 16);
            assert!(
                res.directives.is_empty(),
                "false positive on {:?}: {:?}",
                s,
                res.directives
            );
            assert_eq!(res.clean_text, s);
        }
    }

    #[test]
    fn precision_and_grid_frames_render_cleanly_with_valid_content_rect() {
        let img = RgbImage::from_pixel(1280, 800, Rgb([15, 20, 28]));
        let (prec, rect) = stamp_reference_grid(&img, "precision", 19, 12, true);
        assert!(prec.width() > img.width());
        assert!(prec.height() > img.height());
        assert!(rect.0 > 0.0 && rect.1 > 0.0 && rect.2 > 0.8 && rect.3 > 0.8);

        let (grid, _) = stamp_reference_grid(&img, "grid", 26, 16, true);
        assert!(grid.width() > img.width());
        for ch in 'A'..='Z' {
            assert_ne!(glyph_5x7(ch), [0u8; 7], "missing glyph for {}", ch);
        }
    }
}
