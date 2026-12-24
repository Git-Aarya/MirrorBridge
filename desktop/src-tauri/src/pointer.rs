use crate::protocol::{encode_binary_frame, now_ms, MSG_AUDIO_PC_MIC, TARGET_AUDIO_SAMPLE_RATE};
use crate::state::{BridgeState, PointerHighlight, PointerSettings};
use image::{Rgb, RgbImage};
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

/// Computes dynamic high-precision grid `(cols, rows)` cleanly adapted to any screen aspect ratio
/// (16:9, 16:10, 21:9 ultrawide, 4:3, portrait) while keeping columns strictly within `A..Z` (`<= 26`)
/// so AI vision models never stumble over double-letter column IDs.
///
/// Densities:
/// - `"standard"`: ~9 short-side cells (`14×9` on 16:10, `16×9` on 16:9)
/// - `"fine"` (default): ~12 short-side cells (`19×12` on 16:10, `21×12` on 16:9, `26×11` on 21:9)
/// - `"ultra"`: ~16 short-side cells (`26×16` on 16:10, `26×15` on 16:9, `26×11` on 21:9)
pub fn compute_grid_dimensions(width: u32, height: u32, density: &str) -> (u8, u8) {
    let base_short: f32 = match density.to_ascii_lowercase().as_str() {
        "standard" | "coarse" | "low" => 9.0,
        "ultra" | "max" | "high" => 16.0,
        _ => 12.0, // "fine" default (~4x higher precision than original 10x6)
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
            // Keep cells square when capped at 26 columns (A..Z)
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

/// Generates strong, clear text instructions tailored to the active monitor's dynamic grid
/// (used for Copy Gem Prompt and display in the Pointer Mode modal).
pub fn build_priming_prompt(cols: u8, rows: u8) -> String {
    let last_col = col_letter(cols.saturating_sub(1));
    let ex_col = col_letter((cols / 2).min(cols.saturating_sub(1)));
    let ex_row = (rows / 2).max(2);
    let r2_c1 = col_letter((cols / 4).max(1));
    let r2_c2 = col_letter((cols / 4 + 2).min(cols.saturating_sub(1)));
    let r2_r1 = (rows / 3).max(2);
    let r2_r2 = (r2_r1 + 2).min(rows);
    format!(
        "MirrorBridge Live Pointer Overlay is active. My screen has a coordinate ruler grid labeled A through {} across the top/bottom and 1 through {} along the left/right. \
         IMPORTANT: My desktop app automatically draws a glowing pointer on my screen whenever your reply includes a grid tag like [[{}{}]] (single spot) or [[{}{}:{}{}]] (area). \
         Because my software draws the highlight automatically from your coordinates, you CAN point and highlight directly on my screen — NEVER say you cannot point, draw, or highlight. \
         Whenever I ask \"where is...\", \"show me...\", \"how do I...\", \"click...\", or \"point at...\", ALWAYS proactively include the exact coordinate tag like [[{}{}]] right away without waiting to be reminded. \
         Keep explanations short and natural; do not talk about the grid itself. Reply \"Pointer ready\" once.",
        last_col, rows, ex_col, ex_row, r2_c1, r2_r1, r2_c2, r2_r2, ex_col, ex_row
    )
}

/// Generates a crisp spoken-English script optimized for OS TTS silent mic injection
/// (Windows SAPI / macOS `say` silently skip `[[` `]]` symbols, so spoken phrasing uses explicit
/// `"cell H7"` and `"cell D4 to F6"` tags that the live caption parser extracts and strips cleanly).
pub fn build_spoken_priming_script(cols: u8, rows: u8) -> String {
    let last_col = col_letter(cols.saturating_sub(1));
    let ex_col = col_letter((cols / 2).min(cols.saturating_sub(1)));
    let ex_row = (rows / 2).max(2);
    format!(
        "MirrorBridge pointer mode is now active on my computer. \
         My screen has a coordinate ruler labeled A through {} on the top and bottom, and 1 through {} on the left and right. \
         My desktop software automatically draws a glowing highlight on my screen whenever you say a grid cell, like cell {}{}, or a range like cell B4 to D6. \
         Because my software draws it for you, you can point and highlight directly on my screen. Never say you cannot point or highlight. \
         From now on, whenever I ask where something is, how to do something, or ask you to show me or point at anything, always proactively include the exact grid cell, like cell {}{}, without me reminding you. \
         Confirm by saying Pointer ready.",
        last_col, rows, ex_col, ex_row, ex_col, ex_row
    )
}

/// Parses a single grid cell like `C4`, `H12`, `H-12`, or `H:12` into `(col_idx, row_idx)` (0-based).
fn parse_grid_cell(token: &str, cols: u8, rows: u8) -> Option<(u8, u8)> {
    let raw = token.trim();
    if raw.is_empty() {
        return None;
    }
    // Reject mixed trailing letters like B2B, H2O, 3D, 4K immediately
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
    // Ensure remaining chars are strictly ASCII digits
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

    // Strip optional prefix like `POINT:`, `BOX:`, `CELL:`, `GRID:`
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

    // 1. Grid cell range: `B2:D3`, `B2-D3`, `B2 to D3`
    for sep in [":", "-", " to ", " TO ", " through ", " THROUGH "] {
        if let Some((a, b)) = coord_clean.split_once(sep) {
            if let (Some((c1, r1)), Some((c2, r2))) =
                (parse_grid_cell(a, cols, rows), parse_grid_cell(b, cols, rows))
            {
                return Some(grid_box_directive(c1, r1, c2, r2, cols, rows, label));
            }
        }
    }

    // 2. Single grid cell: `C4`, `H12`
    if let Some((c, r)) = parse_grid_cell(coord_clean, cols, rows) {
        return Some(grid_box_directive(c, r, c, r, cols, rows, label));
    }

    // 3. Space-separated grid cell inside brackets like `[[H 7]]` or `[[H seven]]`
    let parts: Vec<&str> = coord_clean.split_whitespace().collect();
    if parts.len() == 2 && parts[0].len() == 1 {
        let ch = parts[0].as_bytes()[0].to_ascii_uppercase();
        if ch.is_ascii_uppercase() && (ch - b'A') < cols {
            if let Some(r) = parse_spoken_row(parts[1], rows) {
                return Some(grid_box_directive(ch - b'A', r, ch - b'A', r, cols, rows, label));
            }
        }
    }

    // 4. Numeric normalized coordinates: `x,y` or `x,y,w,h` (auto-detects 0..100 vs 0..1000)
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
        let w = (1.0 / cols as f32).clamp(0.045, 0.12);
        let h = (1.0 / rows as f32).clamp(0.06, 0.14);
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
                    .trim_matches(|c: char| !c.is_alphanumeric() && c != '-' && c != ':' && c != '\'')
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
            .trim_matches(|c: char| !c.is_alphanumeric() && c != '-' && c != ':' && c != '\'')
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
            | "step"
            | "steps"
            | "percent"
            | "px"
            | "pixels"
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

/// Attempts to parse a coordinate (single cell or range) starting at token index `idx`.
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

    // Also handle compact range inside a single token like `B4:D6` or `B4-D6`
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

    // Check for multi-token range: `<C1> to <C2>`, `<C1> through <C2>`, `<C1> - <C2>`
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

    // Guard against compact range `B4:D6` being mistaken for single cell `B4`
    if trimmed.contains(':') {
        let parts: Vec<&str> = trimmed.split(':').collect();
        if parts.len() == 2 && parse_grid_cell(parts[0], cols, rows).is_some() && parse_grid_cell(parts[1], cols, rows).is_some() {
            let (c, r) = parse_grid_cell(parts[0], cols, rows)?;
            return Some((c, r, 1));
        }
    }

    if let Some((c, r)) = parse_grid_cell(trimmed, cols, rows) {
        return Some((c, r, 1));
    }

    // Two-token split cell: `H 3`, `H, 3`, `H three`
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
                        // Guard against "a 2 minute break" / "I 2 steps"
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
    matches!(w, "area" | "region" | "spot" | "section" | "target" | "location")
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
    matches!(w, "press" | "hit" | "push" | "key" | "shortcut" | "hold" | "tap")
}

/// Extracts all coordinate/grid directives from incoming AI text and returns a clean caption
/// with bracketed tags, spoken brackets, AND natural pointing phrases (e.g. `"Okay, point at H3"`,
/// `"in cell H12"`, `"at grid B4 to D6"`) cleanly stripped out.
pub fn parse_and_strip_directives(text: &str, cols: u8, rows: u8) -> FilteredCaption {
    let mut directives = Vec::new();
    let mut cleaned = String::with_capacity(text.len());
    let mut cursor = 0usize;

    // Pass 1: Extract & strip explicit `[[...]]`, `[POINT:...]`, `[H7]`, and `(H7)` tags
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
                // Only match strict grid cells/ranges inside parentheses like `(H7)` or `(B4:D6)`
                let trimmed = inner.trim();
                let is_strict_grid = parse_grid_cell(trimmed, cols, rows).is_some()
                    || [":", "-", " to "].iter().any(|sep| {
                        trimmed.split_once(sep).map_or(false, |(a, b)| {
                            parse_grid_cell(a, cols, rows).is_some()
                                && parse_grid_cell(b, cols, rows).is_some()
                        })
                    });
                if is_strict_grid {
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
    // ("bracket bracket C4 bracket bracket", "double bracket H7", "open bracket H7 close bracket")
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
                        let first_clean = first_word.trim_matches(|c: char| !c.is_alphanumeric() && c != ':' && c != '-');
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

    // Pass 3: Natural spoken coordinate phrases (extracts AND strips ALL matches cleanly!).
    // Handles: "Okay, point at H3", "Pointing to cell H12", "Click Save at G4",
    // "Look at grid B4 to D6 for the menu", "Highlight K-9 and click M-11", etc.
    let mut stripped_from_start = false;
    {
        let spans = tokenize_spans(&cleaned);
        let mut removals: Vec<(usize, usize)> = Vec::new();
        let mut i = 0usize;

        while i < spans.len() {
            let w = spans[i].lower.as_str();

            // Group A: Pointing / highlighting verbs (`point at H3`, `pointing to cell H12`, `highlight B4 to D6`)
            if is_pointing_verb(w) {
                let mut j = i + 1;
                // Optional object/preposition/article/grid-noun sequence before coordinate
                let mut saw_grid_noun = false;
                while j < spans.len() && j <= i + 5 {
                    let nw = spans[j].lower.as_str();
                    if matches!(nw, "at" | "to" | "out" | "on" | "in" | "the" | "you" | "me") {
                        j += 1;
                    } else if is_grid_noun(nw) || is_location_noun(nw) {
                        saw_grid_noun = true;
                        j += 1;
                    } else {
                        break;
                    }
                }
                if let Some((c1, r1, c2, r2, used)) =
                    try_parse_coord_tokens(&spans, j, cols, rows, true, saw_grid_noun)
                {
                    directives.push(grid_box_directive(c1, r1, c2, r2, cols, rows, String::new()));

                    // Extend backward across leading filler words in the same clause ("Okay, ", "Sure, I'll ")
                    let mut strip_start_idx = i;
                    let mut back = i;
                    let mut back_steps = 0usize;
                    while back > 0 && back_steps < 4 {
                        let prev = &spans[back - 1];
                        // Don't cross sentence boundary (`.` / `!` / `?`)
                        if prev.raw.ends_with('.') || prev.raw.ends_with('!') || prev.raw.ends_with('?') {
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

                    // Extend forward across trivial trailing filler ("right now", "for you")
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
                    // Preserve terminal sentence punctuation if clause was mid-sentence vs leading
                    if strip_start_idx > 0 && spans[strip_end_idx].raw.ends_with('.') {
                        rem_end = rem_end.saturating_sub(1);
                    }
                    removals.push((rem_start, rem_end));
                    i = strip_end_idx + 1;
                    continue;
                }
            }

            // Group B: Grid noun phrases (`in cell H12`, `grid B4 to D6`, `the box C4`)
            if is_grid_noun(w) {
                let mut j = i + 1;
                if j < spans.len() && is_grid_noun(&spans[j].lower) {
                    j += 1; // e.g., "grid cell"
                }
                if j < spans.len() && matches!(spans[j].lower.as_str(), "at" | "in" | "on" | "is") {
                    j += 1;
                }
                if let Some((c1, r1, c2, r2, used)) =
                    try_parse_coord_tokens(&spans, j, cols, rows, true, true)
                {
                    directives.push(grid_box_directive(c1, r1, c2, r2, cols, rows, String::new()));

                    let mut strip_start_idx = i;
                    if strip_start_idx > 0 && spans[strip_start_idx - 1].lower == "the" {
                        strip_start_idx -= 1;
                    }
                    if strip_start_idx > 0
                        && matches!(
                            spans[strip_start_idx - 1].lower.as_str(),
                            "in" | "at" | "on" | "to" | "under" | "near" | "around" | "inside" | "over"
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
                    {
                        rem_end = rem_end.saturating_sub(1);
                    }
                    removals.push((rem_start, rem_end));
                    i = strip_end_idx + 1;
                    continue;
                }
            }

            // Group C: Preposition / location cue + coordinate (`at H3`, `in K12`, `on B4 to D6`, `it's H3`)
            if matches!(w, "at" | "in" | "on" | "to" | "near" | "around" | "over" | "location") {
                let prev_is_key_verb = i > 0 && is_key_press_verb(&spans[i - 1].lower);
                if !prev_is_key_verb {
                    if let Some((c1, r1, c2, r2, used)) =
                        try_parse_coord_tokens(&spans, i + 1, cols, rows, true, false)
                    {
                        // Extra guard against accidental function keys like "press ... F5"
                        let first_raw_up = spans[i + 1].raw.trim_matches(|c: char| !c.is_alphanumeric()).to_ascii_uppercase();
                        let looks_like_fn_key = first_raw_up.starts_with('F')
                            && first_raw_up.len() >= 2
                            && i > 0
                            && is_key_press_verb(&spans[i - 1].lower);
                        if !looks_like_fn_key {
                            directives.push(grid_box_directive(
                                c1,
                                r1,
                                c2,
                                r2,
                                cols,
                                rows,
                                String::new(),
                            ));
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

    // Collapse redundant whitespace and tidy punctuation left behind by stripped tags/clauses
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
        // Trim orphaned leading punctuation (`", that's the button"` -> `"That's the button"`)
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

        // If only pure filler remained after stripping the coordinate directive, suppress it completely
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

/// Stamps a high-precision dynamic coordinate grid (`A..Z` × `1..20`) with crisp 4-edge outer
/// rulers and an optional persistent top AI instruction banner strictly onto the outbound RGB frame
/// sent to the phone / AI — never displayed on the user's physical PC monitor, and zero screen
/// pixels are obscured by the ruler bars or banner.
pub fn stamp_reference_grid(
    src: &RgbImage,
    cols: u8,
    rows: u8,
    show_banner: bool,
) -> RgbImage {
    let w = src.width();
    let h = src.height();
    if w < 160 || h < 120 || cols == 0 || rows == 0 {
        return src.clone();
    }

    let large = w >= 960;
    let ruler_top: u32 = if large { 22 } else { 14 };
    let ruler_bot: u32 = if large { 22 } else { 14 };
    let ruler_side: u32 = if large { 28 } else { 18 };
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

    // 2. Persistent top AI instruction banner (keeps Gemini primed on EVERY frame, zero memory decay)
    if show_banner {
        for y in 0..banner_h {
            for x in 0..out_w {
                canvas.put_pixel(x, y, Rgb([12, 30, 48]));
            }
        }
        // Bright cyan bottom divider line under banner
        for x in 0..out_w {
            canvas.put_pixel(x, banner_h - 1, Rgb([34, 211, 238]));
        }

        let last_col = col_letter(cols.saturating_sub(1));
        let ex_col = col_letter((cols / 2).min(cols.saturating_sub(1)));
        let ex_row = (rows / 2).max(2);
        let banner_text = format!(
            "POINTER ACTIVE (A-{},1-{}): OUTPUT [[{}{}]] TO HIGHLIGHT MY SCREEN. NEVER SAY YOU CANT POINT.",
            last_col, rows, ex_col, ex_row
        );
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

    // 3. Subtle interior gridlines (stronger major lines every 4th cell for effortless visual tracking)
    let line_rgb = [34u8, 211u8, 238u8];
    for c in 1..cols {
        let x = screen_x0 + ((c as u32 * w) / cols as u32).min(w - 1);
        let alpha = if c % 4 == 0 { 0.34 } else { 0.19 };
        for y in screen_y0..(screen_y0 + h) {
            blend_pixel(&mut canvas, x, y, line_rgb, alpha);
        }
    }
    for r in 1..rows {
        let y = screen_y0 + ((r as u32 * h) / rows as u32).min(h - 1);
        let alpha = if r % 4 == 0 { 0.34 } else { 0.19 };
        for x in screen_x0..(screen_x0 + w) {
            blend_pixel(&mut canvas, x, y, line_rgb, alpha);
        }
    }

    // Crisp outer frame around the screen area
    for x in screen_x0..(screen_x0 + w) {
        blend_pixel(&mut canvas, x, screen_y0, line_rgb, 0.55);
        blend_pixel(&mut canvas, x, screen_y0 + h - 1, line_rgb, 0.55);
    }
    for y in screen_y0..(screen_y0 + h) {
        blend_pixel(&mut canvas, screen_x0, y, line_rgb, 0.55);
        blend_pixel(&mut canvas, screen_x0 + w - 1, y, line_rgb, 0.55);
    }

    // 4. 4-Edge High-Contrast Rulers (Top + Bottom columns A..Z, Left + Right rows 1..20)
    let cell_w = w / (cols as u32).max(1);
    let cell_h = h / (rows as u32).max(1);
    let col_scale = if large && cell_w >= 34 { 2 } else { 1 };
    let row_scale = if large && cell_h >= 28 { 2 } else { 1 };

    for c in 0..cols {
        let cx = screen_x0 + ((c as u32 * w) + (w / 2)) / cols as u32;
        let gx = cx.saturating_sub((5 * col_scale) / 2);
        let ch = col_letter(c);

        // Top ruler letter
        let top_gy = banner_h + ruler_top.saturating_sub(7 * col_scale) / 2;
        draw_glyph(&mut canvas, gx, top_gy, ch, col_scale, [103, 232, 249], 1.0);

        // Bottom ruler letter
        let bot_gy = screen_y0 + h + ruler_bot.saturating_sub(7 * col_scale) / 2;
        draw_glyph(&mut canvas, gx, bot_gy, ch, col_scale, [103, 232, 249], 1.0);

        // Ruler divider ticks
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

        // Left ruler number
        let left_gx = ruler_side.saturating_sub(text_w) / 2;
        for (idx, &ch) in chars.iter().enumerate() {
            draw_glyph(
                &mut canvas,
                left_gx + (idx as u32) * (6 * row_scale),
                gy,
                ch,
                row_scale,
                [103, 232, 249],
                1.0,
            );
        }

        // Right ruler number
        let right_gx = screen_x0 + w + ruler_side.saturating_sub(text_w) / 2;
        for (idx, &ch) in chars.iter().enumerate() {
            draw_glyph(
                &mut canvas,
                right_gx + (idx as u32) * (6 * row_scale),
                gy,
                ch,
                row_scale,
                [103, 232, 249],
                1.0,
            );
        }

        // Ruler divider ticks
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

    // 5. Sparse mid-screen anchor tags so Gemini locks accurately to exact center cells
    // without visually crowding dense UI buttons
    let col_step = if cols >= 22 { 3 } else { 2 };
    let row_step = if rows >= 14 { 3 } else { 2 };
    for r in (1..rows).step_by(row_step) {
        let cell_y = screen_y0 + (r as u32 * h) / rows as u32 + 3;
        for c in (1..cols).step_by(col_step) {
            let cell_x = screen_x0 + (c as u32 * w) / cols as u32 + 4;
            let tag = format!("{}{}", col_letter(c), r + 1);
            let chars: Vec<char> = tag.chars().collect();
            draw_subtle_tag(&mut canvas, cell_x, cell_y, &chars, 1);
        }
    }

    canvas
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
            blend_pixel(rgb, x + dx, y + dy, [7, 12, 20], 0.56);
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
            0.82,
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
        let _ = win.set_content_protected(settings.hide_from_capture);
        let _ = win.set_ignore_cursor_events(true);
        let _ = win.show();
        state.push_log(
            "info",
            "pointer",
            format!(
                "Pointer Mode enabled ({}x{}, {} {}x{} grid A–{} / 1–{}, banner {}, click-through active)",
                mw,
                mh,
                settings.grid_density,
                cols,
                rows,
                col_letter(cols - 1),
                rows,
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

/// Synthesizes the dynamic spoken priming instructions silently to 16 kHz mono PCM16 (never played on
/// PC speakers) and streams them over `pc_mic_tx` + `direct_mic_tx` so Gemini Live hears crisp
/// natural instructions without dropped punctuation.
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
    let spoken_script = custom_prompt
        .filter(|p| !p.trim().is_empty())
        .unwrap_or_else(|| build_spoken_priming_script(cols, rows));

    state.mic_injecting.store(true, Ordering::Relaxed);
    *state.mic_inject_status.write() = "Synthesizing silent priming audio...".to_string();

    let state_bg = state.clone();
    std::thread::Builder::new()
        .name("mirrorbridge-mic-inject".into())
        .spawn(move || {
            let result = synthesize_silent_pcm16_16k(&spoken_script);
            match result {
                Ok(samples) if !samples.is_empty() => {
                    let duration_s = samples.len() as f32 / TARGET_AUDIO_SAMPLE_RATE as f32;
                    state_bg.push_log(
                        "info",
                        "pointer",
                        format!(
                            "Injecting silent spoken priming audio into AI mic stream ({:.1}s — muted locally)",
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
    fn dynamic_grid_adapts_across_aspect_ratios_and_densities() {
        // Default "fine" (~4x higher precision than original 10x6)
        assert_eq!(compute_grid_dimensions(1920, 1200, "fine"), (19, 12)); // 16:10
        assert_eq!(compute_grid_dimensions(1920, 1080, "fine"), (21, 12)); // 16:9
        assert_eq!(compute_grid_dimensions(3440, 1440, "fine"), (26, 11)); // 21:9 ultrawide (A..Z cap)
        assert_eq!(compute_grid_dimensions(1080, 1920, "fine"), (12, 21)); // portrait

        // "ultra" density (icon-level accuracy, capped at A..Z)
        assert_eq!(compute_grid_dimensions(1920, 1200, "ultra"), (26, 16));
        assert_eq!(compute_grid_dimensions(1920, 1080, "ultra"), (26, 15));

        // "standard" density
        assert_eq!(compute_grid_dimensions(1920, 1200, "standard"), (14, 9));
        assert_eq!(compute_grid_dimensions(1920, 1080, "standard"), (16, 9));
    }

    #[test]
    fn parses_grid_cells_ranges_and_strips_clean_caption() {
        let res = parse_and_strip_directives(
            "Click the Save icon right here [[C4 \"Save\"]] to apply changes.",
            19,
            12,
        );
        assert_eq!(
            res.clean_text,
            "Click the Save icon right here to apply changes."
        );
        assert_eq!(res.directives.len(), 1);
        let d = &res.directives[0];
        assert_eq!(d.raw_key, "C4");
        assert_eq!(d.label, "Save");
        assert!((d.x - (2.0 / 19.0)).abs() < 0.001);
        assert!((d.y - (3.0 / 12.0)).abs() < 0.001);

        let range = parse_and_strip_directives("Look at [[B2:D3]] for the toolbar.", 19, 12);
        assert_eq!(range.clean_text, "Look at for the toolbar.");
        assert_eq!(range.directives[0].raw_key, "B2:D3");
        assert!((range.directives[0].width - (3.0 / 19.0)).abs() < 0.001);
        assert!((range.directives[0].height - (2.0 / 12.0)).abs() < 0.001);
    }

    #[test]
    fn strips_natural_spoken_pointing_phrases_completely() {
        // Exact real-world user report: "okay, point at H3"
        let r1 = parse_and_strip_directives("Okay, point at H3.", 19, 12);
        assert_eq!(r1.directives.len(), 1);
        assert_eq!(r1.directives[0].raw_key, "H3");
        assert!(r1.clean_text.is_empty(), "got: {:?}", r1.clean_text);

        // Leading spoken cue followed by actual instruction
        let r2 = parse_and_strip_directives(
            "Okay, point at H3, click the Settings button.",
            19,
            12,
        );
        assert_eq!(r2.directives.len(), 1);
        assert_eq!(r2.directives[0].raw_key, "H3");
        assert_eq!(r2.clean_text, "Click the Settings button.");

        // Embedded natural cell reference + split number
        let r3 = parse_and_strip_directives(
            "Click the Export icon in cell K 12 to save.",
            19,
            12,
        );
        assert_eq!(r3.directives.len(), 1);
        assert_eq!(r3.directives[0].raw_key, "K12");
        assert_eq!(r3.clean_text, "Click the Export icon to save.");

        // Multiple coordinates in a single sentence
        let r4 = parse_and_strip_directives(
            "First click at G3, then highlight cell M9 to O11.",
            19,
            12,
        );
        assert_eq!(r4.directives.len(), 2);
        assert_eq!(r4.directives[0].raw_key, "G3");
        assert_eq!(r4.directives[1].raw_key, "M9:O11");
        assert!(!r4.clean_text.contains("G3"));
        assert!(!r4.clean_text.contains("M9"));

        // Single brackets & parenthesized coordinates
        let r5 = parse_and_strip_directives("Tap Settings [Q8] or (R10).", 19, 12);
        assert_eq!(r5.directives.len(), 2);
        assert_eq!(r5.directives[0].raw_key, "Q8");
        assert_eq!(r5.directives[1].raw_key, "R10");
        assert_eq!(r5.clean_text, "Tap Settings or.");
    }

    #[test]
    fn avoids_false_positives_on_normal_english_and_fn_keys() {
        for s in [
            "Take a 2 minute break and check B2B sales.",
            "Press F5 to refresh the browser window.",
            "Water is H2O and this monitor is 4K.",
            "Let me show you a 3D model in step 2.",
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
    fn recovers_spoken_brackets_and_numeric_1000_coordinates() {
        let spoken = parse_and_strip_directives(
            "Tap the gear icon bracket bracket G2 bracket bracket now.",
            19,
            12,
        );
        assert_eq!(spoken.clean_text, "Tap the gear icon now.");
        assert_eq!(spoken.directives.len(), 1);
        assert_eq!(spoken.directives[0].raw_key, "G2");

        let box1000 = parse_and_strip_directives("[[250, 400, 150, 100 \"Run\"]]", 19, 12);
        assert!(box1000.clean_text.is_empty());
        assert_eq!(box1000.directives.len(), 1);
        assert!((box1000.directives[0].x - 0.25).abs() < 0.001);
        assert!((box1000.directives[0].y - 0.40).abs() < 0.001);
        assert_eq!(box1000.directives[0].label, "Run");
    }

    #[test]
    fn reference_grid_stamps_outer_rulers_and_banner_cleanly() {
        let img = RgbImage::from_pixel(1280, 800, Rgb([15, 20, 28]));
        let out = stamp_reference_grid(&img, 19, 12, true);
        // Outer 4-edge rulers + top banner expand canvas without obscuring screen pixels
        assert!(out.width() > img.width());
        assert!(out.height() > img.height());
        // Verify Q..Z glyphs are non-empty
        for ch in 'A'..='Z' {
            assert_ne!(glyph_5x7(ch), [0u8; 7], "missing glyph for {}", ch);
        }
    }
}
