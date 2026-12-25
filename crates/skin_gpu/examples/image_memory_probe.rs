//! Loads many large pictures as managed textures the way the screenshot gallery does, in a hidden window, and prints where the
//! process's RAM goes while they load and after they settle: `cargo run -p skin_gpu --example image_memory_probe -- [count] [edge]`.
//! It touches no accounts and draws nothing.

use std::path::PathBuf;

use image::{Rgba, RgbaImage};
use sturdy::assets::TextureLoadOptions;
use sturdy::diagnostics::ram_usage;
use sturdy::prelude::*;

#[cfg(all(target_os = "linux", target_env = "gnu"))]
unsafe extern "C" {
    fn malloc_trim(pad: usize) -> i32;
}

/// Frames between readings.
const REPORT_EVERY: u32 = 60;

struct Probe {
    files: Vec<PathBuf>,
    thumbnail_edge: u32,
    frames: u32,
    loaded: bool,
    keep: Vec<sturdy::assets::Asset>,
}

fn mib(bytes: u64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

fn report(engine: &mut Engine<'_>, label: &str) {
    let ram = ram_usage();
    let (vram_tracked, vram_count) = engine.rhi().memory_report().map_or((0, 0), |report| (report.live_bytes, report.live_count));
    eprintln!(
        "[memory] {label:<28} resident {:>8.1} MiB | heap {:>8.1} (mimalloc {:>8.1}, system {:>8.1}) | stacks {:>6.1} | other {:>8.1} | gpu tracked {:>8.1} MiB in {vram_count}",
        mib(ram.resident_bytes),
        mib(ram.heap_bytes()),
        mib(ram.mimalloc_bytes),
        mib(ram.system_heap_committed_bytes),
        mib(ram.stack_bytes()),
        mib(ram.other_bytes()),
        mib(vram_tracked),
    );
}

/// A picture with detail that does not compress away, so decoding it costs what a real screenshot costs.
fn noisy_picture(edge_x: u32, edge_y: u32, seed: u32) -> RgbaImage {
    RgbaImage::from_fn(edge_x, edge_y, |x, y| {
        let mut hash = x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca6b) ^ seed.wrapping_mul(0xc2b2_ae35);
        hash ^= hash >> 15;
        hash = hash.wrapping_mul(0x2c1b_3c6d);
        hash ^= hash >> 12;
        Rgba([(hash & 0xff) as u8, ((hash >> 8) & 0xff) as u8, (x / 8) as u8, 255])
    })
}

impl GameLogic for Probe {
    fn init(&mut self, _engine: &mut Engine<'_>) -> Result<(), Error> {
        Ok(())
    }

    fn frame(&mut self, engine: &mut Engine<'_>, _frame: &Frame) -> Option<FrameDescription> {
        self.frames += 1;
        if self.frames == 5 {
            report(engine, "before loading");
        }
        if self.frames == 10 && !self.loaded {
            self.loaded = true;
            for (index, path) in self.files.iter().enumerate() {
                let options = TextureLoadOptions { max_dimension: self.thumbnail_edge, ..TextureLoadOptions::default() };
                match engine.assets().load_texture_managed(path.to_string_lossy(), options, &format!("probe-{index}")) {
                    Ok(asset) => self.keep.push(asset),
                    Err(err) => eprintln!("[memory] could not load {}: {err:?}", path.display()),
                }
            }
            eprintln!("[memory] asked for {} pictures", self.keep.len());
        }
        if self.frames > 10 && self.frames % REPORT_EVERY == 0 {
            report(engine, &format!("frame {}", self.frames));
        }
        if self.frames == 300 {
            #[cfg(all(target_os = "linux", target_env = "gnu"))]
            // SAFETY: `malloc_trim` has no preconditions.
            unsafe {
                malloc_trim(0);
            }
            report(engine, "after malloc_trim");
        }
        if self.frames == 480 {
            for asset in self.keep.drain(..) {
                let _ = engine.assets().unload(asset);
            }
            report(engine, "unloaded every asset");
        }
        if self.frames == 540 {
            #[cfg(all(target_os = "linux", target_env = "gnu"))]
            // SAFETY: `malloc_trim` has no preconditions.
            unsafe {
                malloc_trim(0);
            }
            report(engine, "unloaded + malloc_trim");
        }
        if self.frames >= 10 + REPORT_EVERY * 12 {
            if let Some(mut window) = engine.primary_window_control() {
                window.request_close();
            }
        }
        Some(FrameDescription::ui_only())
    }
}

fn main() -> std::process::ExitCode {
    let mut args = std::env::args().skip(1);
    let count: usize = args.next().and_then(|value| value.parse().ok()).unwrap_or(120);
    let edge: u32 = args.next().and_then(|value| value.parse().ok()).unwrap_or(2560);
    let folder = std::env::temp_dir().join("vertex-image-memory-probe");
    let _ = std::fs::create_dir_all(&folder);
    // A few distinct pictures, copied under many names: every file is decoded on its own, as a gallery's screenshots are.
    let originals: Vec<PathBuf> = (0..4)
        .map(|seed| {
            let path = folder.join(format!("original-{seed}-{edge}.png"));
            if !path.is_file() {
                noisy_picture(edge, edge * 9 / 16, seed).save(&path).expect("write picture");
            }
            path
        })
        .collect();
    let files: Vec<PathBuf> = (0..count)
        .map(|index| {
            let path = folder.join(format!("copy-{index}-{edge}.png"));
            if !path.is_file() {
                std::fs::copy(&originals[index % originals.len()], &path).expect("copy picture");
            }
            path
        })
        .collect();
    eprintln!("[memory] {count} pictures of {edge} px in {}", folder.display());
    sturdy::run(
        RuntimeConfig::new("image memory probe").size(480, 460).visible(false),
        Probe { files, thumbnail_edge: 640, frames: 0, loaded: false, keep: Vec::new() },
    )
}
