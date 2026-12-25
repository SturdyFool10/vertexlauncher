//! Draws Minecraft-styled text (`launcher_ui::mc_text` runs): the console's lines and server MOTDs.
//!
//! What the game's text can do, and what is drawn:
//! * colour: yes; a run with no colour of its own takes the surface's text colour (which is where `§r` lands);
//! * bold and italic: synthesised by the engine (`TextStyle::synthetic_bold` / `synthetic_italic`) on its regular face;
//! * underline and strikethrough: the engine's text decoration, in the run's colour;
//! * obfuscated (`§k`): as the game does it, every letter except the space is swapped, on every frame, for a random
//!   letter *of the same width*. Which letters have that width depends on the letter and the font: in the game's own
//!   font an `i` can only become the few other narrow marks (and a letter whose width nothing else shares does not
//!   change at all), a wide `m` only a wide one. The same holds here, measured in whichever font the text is drawn in;
//!   in a monospace font every letter can become every other.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use launcher_ui::mc_text::{Span, Style};
use vertex_shell::sturdy::glam::Vec4;
use vertex_shell::sturdy::ui::{TextDecoration, TextStyle, Ui};

use super::kit;

/// The colour a run is drawn in: its own, or `default`.
pub fn color_of(style: &Style, default: Vec4) -> Vec4 {
    style.color.map_or(default, |[r, g, b]| {
        Vec4::new(f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0, default.w)
    })
}

/// Letters obfuscated text can turn into: printable ASCII, Latin-1, Greek, Cyrillic, kana and a block of common CJK,
/// which gives wide fonts something of their width to choose from. Which of them share a width is measured per font.
fn candidate_chars() -> impl Iterator<Item = char> {
    let ranges: [(u32, u32); 7] = [
        (0x21, 0x7E),
        (0xA1, 0xFF),
        (0x391, 0x3C9),
        (0x410, 0x44F),
        (0x3041, 0x3096),
        (0x30A1, 0x30FA),
        (0x4E00, 0x4E7F),
    ];
    ranges
        .into_iter()
        .flat_map(|(from, to)| from..=to)
        .filter_map(char::from_u32)
        // The soft hyphen draws as nothing.
        .filter(|ch| *ch != '\u{AD}')
}

/// The letters of one font and size grouped by their width, the way the game groups glyphs by advance.
struct WidthTable {
    /// Width (rounded up to whole pixels, as the game rounds an advance) -> letters of that width.
    buckets: HashMap<i32, Vec<char>>,
    /// Widths of letters outside the candidates, measured when first met.
    seen: HashMap<char, i32>,
}

impl WidthTable {
    fn build(ui: &Ui<'_>, style: &TextStyle) -> Self {
        let mut buckets: HashMap<i32, Vec<char>> = HashMap::new();
        let mut buffer = [0_u8; 4];
        for ch in candidate_chars() {
            let width = ui.measure_text(style, ch.encode_utf8(&mut buffer)).x;
            // A letter with no width draws nothing, so it is no replacement for anything.
            if width > 0.0 {
                buckets.entry(width.ceil() as i32).or_default().push(ch);
            }
        }
        Self { buckets, seen: HashMap::new() }
    }

    fn width_of(&mut self, ui: &Ui<'_>, style: &TextStyle, ch: char) -> i32 {
        *self.seen.entry(ch).or_insert_with(|| {
            let mut buffer = [0_u8; 4];
            ui.measure_text(style, ch.encode_utf8(&mut buffer)).x.ceil() as i32
        })
    }
}

thread_local! {
    static TABLES: RefCell<HashMap<(u16, u16), WidthTable>> = RefCell::new(HashMap::new());
    static RNG: Cell<u64> = Cell::new(
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0x9E37_79B9_7F4A_7C15, |since| since.as_nanos() as u64) | 1
    );
}

/// A fresh random number on every call (xorshift64*), so every draw of obfuscated text picks again.
fn random() -> u64 {
    RNG.with(|state| {
        let mut x = state.get();
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        state.set(x);
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    })
}

/// `text` as the game draws obfuscated text: each letter other than a space becomes a random letter of the same width
/// in `style`'s font (the width rounded up to whole pixels). A letter whose width nothing else has stays as it is, and
/// one with only a few of its width cycles through just those: the replacement depends on what it replaces.
/// Called on every frame, and picks again each time.
fn scramble(ui: &Ui<'_>, style: &TextStyle, text: &str) -> String {
    let key = (style.font_id, style.font_size);
    TABLES.with(|tables| {
        let mut tables = tables.borrow_mut();
        let table = tables.entry(key).or_insert_with(|| WidthTable::build(ui, style));
        text.chars()
            .map(|ch| {
                if ch.is_whitespace() {
                    return ch;
                }
                let width = table.width_of(ui, style, ch);
                match table.buckets.get(&width) {
                    Some(pool) if pool.len() > 1 => pool[(random() % pool.len() as u64) as usize],
                    // Alone at its width: nothing to swap it for.
                    _ => ch,
                }
            })
            .collect()
    })
}

/// `base` with the bold and italic of a run, which the engine synthesises on its regular face.
fn face_of(base: &TextStyle, style: &Style) -> TextStyle {
    TextStyle { synthetic_bold: style.bold, synthetic_italic: style.italic, ..*base }
}

/// `spans` cut so the line is no wider than `max_width` when drawn with `base`: the run that would run over is
/// shortened with an ellipsis and the rest dropped.
pub fn fit(ui: &Ui<'_>, spans: &[Span], base: &TextStyle, max_width: f32) -> Vec<Span> {
    let mut out = Vec::with_capacity(spans.len());
    let mut used = 0.0_f32;
    for span in spans {
        // Measured as the run is drawn: bold text is wider.
        let style = face_of(base, &span.style);
        let width = ui.measure_text(&style, &span.text).x;
        if used + width <= max_width {
            used += width;
            out.push(span.clone());
            continue;
        }
        let left = (max_width - used).max(0.0);
        out.push(Span { text: ui.ellipsize(&style, &span.text, left), style: span.style });
        break;
    }
    out
}

/// Draws `spans` one after another in the row that is open; `base` gives the font, size and, for runs with no colour,
/// the colour. Bold, italic, underline and strikethrough are all the engine's own text styling.
pub fn draw(ui: &mut Ui<'_>, _id: &str, spans: &[Span], base: &TextStyle) {
    for span in spans {
        let s = &span.style;
        let style = TextStyle {
            color: color_of(s, base.color),
            decoration: TextDecoration {
                underline: s.underline,
                line_through: s.strikethrough,
                ..TextDecoration::default()
            },
            ..face_of(base, s)
        };
        let shown = if s.obfuscated {
            scramble(ui, &style, &span.text)
        } else {
            span.text.clone()
        };
        kit::label(ui, &shown, &style);
    }
}
