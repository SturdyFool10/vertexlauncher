//! The font file bundled with the launcher. The engine builds the UI's text stack itself (Maple Mono NF and its Chinese set are built in);
//! emoji are the glyphs it does not carry, handed over through `ShellConfig` and consumed by the engine.

/// Colour emoji, for the engine's default font to draw emoji with.
pub(super) const NOTO_COLOR_EMOJI_TTF: &[u8] = include_bytes!("../included_fonts/NotoColorEmoji.ttf");
