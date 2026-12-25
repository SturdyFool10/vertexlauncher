//! Times the launcher's start-up file work without starting anything: `cargo run --release -p skin_gpu --example config_timing`.
fn main() {
    for run in 0..4 {
        let began = std::time::Instant::now();
        let loaded = config::load_config();
        let took = began.elapsed();
        let kind = match &loaded {
            config::LoadConfigResult::Loaded(_) => "loaded",
            config::LoadConfigResult::Missing { .. } => "missing",
        };
        eprintln!("[timing] run {run}: load_config {kind} in {:.2}ms", took.as_secs_f64() * 1000.0);
    }
    crash_handler();
    if let Ok(wait) = std::env::var("CRASH_AFTER_MS") {
        // Crash on purpose, so the report the handler writes can be read: `CRASH_AFTER_MS=0` crashes at once (before the unwinder has loaded).
        std::thread::sleep(std::time::Duration::from_millis(wait.parse().unwrap_or(0)));
        std::process::abort();
    }
    let began = std::time::Instant::now();
    let root = app_paths::cache_root();
    eprintln!("[timing] cache_root {:?} in {:.3}ms", root, began.elapsed().as_secs_f64() * 1000.0);
}

fn crash_handler() {
    let began = std::time::Instant::now();
    sturdy::trace::install_crash_handler(None);
    eprintln!("[timing] install_crash_handler in {:.2}ms", began.elapsed().as_secs_f64() * 1000.0);
}
