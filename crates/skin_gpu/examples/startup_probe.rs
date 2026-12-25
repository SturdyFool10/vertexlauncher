//! Times the engine's own start-up with the settings the launcher uses, so the part of the launcher's first-frame time that the engine
//! owns can be told apart from Vertex's: `cargo run -p skin_gpu --example startup_probe -- [runs]`. It starts the engine once per process
//! (run it a few times), prints when `init` and the first frames happened, and closes. It touches no accounts and draws nothing.

use std::sync::OnceLock;
use std::time::Instant;

use sturdy::prelude::*;

static STARTED: OnceLock<Instant> = OnceLock::new();

fn ms() -> f64 {
    STARTED.get().map_or(0.0, |started| started.elapsed().as_secs_f64() * 1000.0)
}

struct Probe {
    frames: u32,
}

impl GameLogic for Probe {
    fn init(&mut self, engine: &mut Engine<'_>) -> Result<(), Error> {
        eprintln!("[startup] engine started, init called @{:.1}ms", ms());
        if std::env::var("PROBE_FALLBACK_FONTS").is_ok() {
            // What the launcher hands the engine: its emoji font (CJK is built into the engine).
            static EMOJI: &[u8] = include_bytes!("../../vertexlauncher/src/included_fonts/NotoColorEmoji.ttf");
            let began = std::time::Instant::now();
            let result = engine.set_default_ui_font_fallbacks(Some(EMOJI), None);
            eprintln!("[startup] default font fallbacks: {result:?} in {:.1}ms", began.elapsed().as_secs_f64() * 1000.0);
        }
        // What the launcher's first frame asks of the engine: a few quads and some text, in the default font.
        let mut drawn = 0u32;
        sturdy::ui::install_draw_hook(move |ui| {
            drawn += 1;
            if drawn <= 3 {
                eprintln!("[startup] draw {drawn} begins @{:.1}ms", ms());
            }
            let hook_began = std::time::Instant::now();
            if drawn == 1 {
                let svg = std::time::Instant::now();
                ui.set_svg_raster_scale(std::env::var("PROBE_SVG").ok().and_then(|v| v.parse().ok()).unwrap_or(2.0));
                eprintln!("[startup] svg raster scale {:.1}ms", svg.elapsed().as_secs_f64() * 1000.0);
                let text = std::time::Instant::now();
                let mode = match std::env::var("PROBE_TEXT").as_deref() {
                    Ok("msdf") => sturdy::widgets::TextRasterMode::Msdf,
                    Ok("auto") => sturdy::widgets::TextRasterMode::Auto,
                    _ => sturdy::widgets::TextRasterMode::Sdf,
                };
                if ui.text_raster_mode() != mode {
                    ui.set_text_raster_mode(mode);
                }
                eprintln!("[startup] text raster mode {:.1}ms", text.elapsed().as_secs_f64() * 1000.0);
            }
            let _root = ui.element(
                &sturdy::ui::ElementDesc::new()
                    .width(sturdy::ui::Sizing::Grow)
                    .height(sturdy::ui::Sizing::Grow)
                    .direction(sturdy::ui::Direction::TopToBottom)
                    .background(sturdy::glam::Vec4::new(0.1, 0.1, 0.12, 1.0)),
            );
            if drawn == 1 {
                // A glyph the font lacks takes the missing-glyph box's width; with the CJK fallback it takes its own, so the widths tell them apart.
                let style = sturdy::ui::TextStyle::default();
                let width = |text: &str| ui.measure_text(&style, text).x;
                eprintln!("[startup] widths: ab={:.1} cjk={:.1} emoji={:.1}", width("ab"), width("\u{4f60}\u{597d}"), width("\u{1f600}"));
            }
            let lines = [
                "Vertex Launcher", "Home  Library  Discover  Skins  Settings", "Welcome back, Player", "Play", "Last played: 3 days ago",
                "Minecraft 1.21.4 - Fabric 0.16.9", "Create instance", "Import", "Accounts", "Screenshots", "Discover modpacks",
                "Search for mods, packs and resource packs", "Download concurrency: 8", "Console", "Sandbox: on", "你好 世界", "😀 emoji line",
            ];
            for (index, line) in lines.iter().enumerate() {
                let style = sturdy::ui::TextStyle { font_id: (index % 12) as u16, ..sturdy::ui::TextStyle::default() };
                ui.text(line, &style);
            }
            if drawn <= 3 {
                eprintln!("[startup] draw {drawn} body {:.1}ms", hook_began.elapsed().as_secs_f64() * 1000.0);
            }
            if drawn <= 3 {
                eprintln!("[startup] draw {drawn} ends @{:.1}ms", ms());
            }
        });
        Ok(())
    }

    fn frame(&mut self, engine: &mut Engine<'_>, _frame: &Frame) -> Option<FrameDescription> {
        self.frames += 1;
        if self.frames <= 3 {
            eprintln!("[startup] frame {} @{:.1}ms", self.frames, ms());
        }
        if self.frames == 3 {
            if let Some(mut window) = engine.primary_window_control() {
                window.request_close();
            }
        }
        Some(FrameDescription::ui_only())
    }
}

fn main() -> std::process::ExitCode {
    let _ = STARTED.set(Instant::now());
    // The launcher's own request: only the shaders its UI draws with are reflected up front.
    let runtime = RuntimeConfig::new("startup probe")
        .only_shaders(["text_sdf", "ui_quad", "ui_stroke", "ui_sector"])
        .size(1280, 820)
        .visible(std::env::var("PROBE_VISIBLE").is_ok());
    // PROBE_LOG=1 prints every engine log line with its time, which shows how the engine spends its own start-up.
    let _sink = std::env::var("PROBE_LOG").is_ok().then(|| {
        sturdy::diagnostics::set_log_level(sturdy::diagnostics::LogLevel::Trace);
        sturdy::diagnostics::add_log_sink(|_, message| eprintln!("[engine @{:.1}ms] {}", ms(), message.lines().next().unwrap_or("")))
    });
    eprintln!("[startup] run() called @{:.1}ms", ms());
    let code = sturdy::run(runtime, Probe { frames: 0 });
    eprintln!("[startup] engine returned @{:.1}ms", ms());
    code
}
