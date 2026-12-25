use vertex_i18n::tr;
use launcher_ui::screens::SettingsInfo;
use std::sync::{Mutex, OnceLock};

use super::platform;

#[derive(Debug, Clone)]
struct GraphicsInfo {
    gpu: String,
    gpu_type: String,
    graphics_api: String,
    driver_name: String,
    driver_version: String,
}

static BASE_SETTINGS_INFO: OnceLock<SettingsInfo> = OnceLock::new();
/// The adapter and API the engine is running on right now. Replaced whenever the engine switches device.
static GRAPHICS_INFO: Mutex<Option<GraphicsInfo>> = Mutex::new(None);

pub fn try_settings_info() -> Option<SettingsInfo> {
    let mut info = BASE_SETTINGS_INFO.get()?.clone();
    apply_graphics_overrides(&mut info);
    Some(info)
}

pub fn preload_settings_info() {
    let _ = BASE_SETTINGS_INFO.get_or_init(build_base_settings_info);
}

fn apply_graphics_overrides(info: &mut SettingsInfo) {
    let graphics = GRAPHICS_INFO.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
    if let Some(graphics) = &graphics {
        if !graphics.gpu.is_empty() {
            info.gpu = graphics.gpu.clone();
        }
        info.gpu_type = clean_value(&graphics.gpu_type);
        info.graphics_api = clean_value(&graphics.graphics_api);

        let driver_name = clean_value(&graphics.driver_name);
        let driver_version = clean_value(&graphics.driver_version);
        info.graphics_driver = match (driver_name.as_str(), driver_version.as_str()) {
            ("Unknown", "Unknown") => tr!("Unknown").into_owned(),
            ("Unknown", version) => version.to_owned(),
            (name, "Unknown") => name.to_owned(),
            (name, version) => tr!("{name} {version}", name = name, version = version).into_owned(),
        };
    }
}

pub fn record_graphics_adapter(
    gpu: &str,
    gpu_type: &str,
    graphics_api: &str,
    driver_name: &str,
    driver_version: &str,
) {
    *GRAPHICS_INFO.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(GraphicsInfo {
        gpu: clean_value(gpu),
        gpu_type: clean_value(gpu_type),
        graphics_api: clean_value(graphics_api),
        driver_name: clean_value(driver_name),
        driver_version: clean_value(driver_version),
    });
}

fn build_base_settings_info() -> SettingsInfo {
    let version = env!("VERTEX_APP_VERSION");
    let revision = env!("VERTEX_GIT_REVISION");

    SettingsInfo {
        cpu: platform::detect_cpu_name(),
        gpu: tr!("Unknown").into_owned(),
        gpu_type: tr!("Unknown").into_owned(),
        memory: platform::detect_total_memory(),
        graphics_api: tr!("Unknown").into_owned(),
        graphics_driver: tr!("Unknown").into_owned(),
        app_version: tr!("{version} ({revision})", version = version, revision = revision).into_owned(),
        available_graphics_adapters: Vec::new(),
    }
}

fn clean_value(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        tr!("Unknown").into_owned()
    } else {
        trimmed.to_owned()
    }
}
