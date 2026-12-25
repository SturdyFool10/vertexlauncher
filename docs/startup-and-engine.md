# Start-up, and what Vertex leaves to the engine

The goal: the launcher looks the same and works the same, but opens faster. "Opened" means the first frame is drawn. This note is the
measured picture, what has been moved, and what is worth moving next, in order. Numbers are from a Linux desktop (RADV, Wayland), release
builds, warm caches; the first run after a rebuild is always several times slower.

## Where the time goes

Measured with `crates/skin_gpu/examples/startup_probe.rs` (the engine alone, the launcher's settings, `PROBE_LOG=1` for every engine log line
with its time) and `config_timing.rs`:

| Step | Before | Now |
| --- | --- | --- |
| `main` to the engine starting: tracing 3.8 ms, crash handler 3.9 ms, config load 0.08 ms | about 9 ms | about 4 ms |
| Window (SDL, Wayland) | 12.5 ms | 12.5 ms, now beside the GPU listing |
| GPU listing (Vulkan loader, drivers, WebGPU) | 16.6 ms after the window | 15 ms, started in `main` |
| Renderer: instance 2.3, GPU pick 4.5, device 1, pipeline cache and present timing 3 | about 11 ms | about 11 ms |
| Engine to its first frame callback | 31-32 ms | 23-25 ms in the probe, less in the launcher |

The first interface frame (fonts, Home screen, `commit`) is Vertex's own. Its breakdown is now always logged: look for
`vertexlauncher/startup` lines (`First frame presented`, `First interface frame drawn`, `The first interface frame took ...`, and
`Applying the ... settings took ...`).

## Done

- **Text and fonts are the engine's.** Vertex registers no font stacks, role fonts or styled faces and has no font settings. The engine's default
  font is Maple Mono NF with the Maple CJK set (embedded in the engine, `Fonts/MapleMono-NF-CN-Regular.ttf`); Vertex hands over only the
  emoji font (`ShellConfig::emoji_font`, consumed by `Engine::set_default_ui_font_fallbacks`). Glyph format is the engine's own Auto
  (SDF small, MSDF large). Image textures are engine assets (`ImageCache` only maps keys to assets).
- **The first frame does not wait for the app state.** The window presents as soon as the engine can; the interface follows on the first frame
  after the state thread is done.
- **GPU listing starts in `main`** (`sturdy::diagnostics::prewarm_graphics`), before the settings are read, and the engine starts its own
  listing before it creates the window. Both APIs are listed at once.
- **The crash handler no longer blocks start-up.** The unwinder is loaded on a worker (3.9 ms to 0.03 ms); a crash within those first moments
  reports the engine scopes without the native stack.
- **The settings lock no longer stalls the UI.** `commit` waited on a mutex held across the engine's first-frame settings apply.
- **Threads are accounted for.** Every thread Vertex starts registers its stack with the engine's memory readout.

## Next, in order of start-up payoff

1. **The first-frame settings apply** (`vertex_shell::settings_apply`). It runs on the engine thread before the first draw and touches the
   device, the window effect and the presentation (each can rebuild the swapchain). Pass the saved values in `RuntimeConfig` (the engine
   already takes transparency, composition, vsync, HDR and the device request) so the apply finds nothing to change. Read the new
   `Applying the ... settings took` lines first: only domains over 2 ms are logged.
2. **Overlap more of the renderer with the window** (engine). Creating the Vulkan instance and choosing the GPU do not need the window;
   only the surface and the present-capable queue do. Moving those two steps (about 7 ms) into the early listing worker is the largest
   remaining engine saving, and a change to `VulkanBackend::initVulkan`.
3. **Tracing set-up (3.8 ms).** `EnvFilter` (regex) and the layered subscriber are built before anything else. Either build the filter lazily or
   route Vertex's log through the engine's log sink and keep only the console capture.
4. **The first interface frame.** Once the log shows it, move what it itemises off the UI thread or spread it over frames (Home thumbnails,
   the instance scan, the Discord and OBS watchers are already off it).
5. **One scheduler.** `launcher_runtime` runs its own async executor (8 threads), blocking pool (up to 512) and timer. The engine already has
   `task::spawn`, `sync` channels and `net` (async files, processes, HTTP/1-3). Moving Vertex's async work and HTTP (`ureq`) onto them removes
   those threads and their stacks. Worth doing for memory and thread count, not for the first frame, so it comes after the items above.
6. **Small engine facilities** Vertex still re-implements: `hot_reload::FileWatcher` for the theme folder (`theme_watch`), `desktop` for file
   dialogs and the tray.

## Left alone on purpose

Skin preview rendering, the window chrome, the instance and account model, the console, the sandbox and the settings model do not sit on the
start-up path and have no engine equivalent worth switching to.
