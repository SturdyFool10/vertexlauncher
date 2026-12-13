use std::path::PathBuf;

/// What this machine looks like to the policy: where the user's home and runtime folder are, which device nodes exist, which
/// sockets the session uses. Filled in once by [`HostLayout::detect`]; tests fill it in by hand, so the policy builder never
/// touches the file system.
#[derive(Debug, Clone, Default)]
pub struct HostLayout {
    pub home: Option<PathBuf>,
    /// `XDG_RUNTIME_DIR` (`/run/user/<uid>` on Linux), where the display and sound sockets live.
    pub runtime_dir: Option<PathBuf>,
    /// `XDG_CONFIG_HOME` or `~/.config`.
    pub config_dir: Option<PathBuf>,
    /// The file named by `XAUTHORITY`, which an X11 client needs to connect.
    pub xauthority: Option<PathBuf>,
    /// The Wayland socket's name (`WAYLAND_DISPLAY`), relative to the runtime folder unless absolute.
    pub wayland_display: Option<String>,
    /// Graphics device nodes: `/dev/dri/*`, `/dev/nvidia*`, `/dev/kfd`.
    pub gpu_devices: Vec<PathBuf>,
    /// Sound device nodes: `/dev/snd/*`.
    pub sound_devices: Vec<PathBuf>,
    /// Gamepad and joystick nodes only (`/dev/input/js*` and the event nodes the system tags as joysticks), never keyboards.
    pub controller_devices: Vec<PathBuf>,
    /// `/dev/hidraw*` and `/dev/bus/usb`: the raw devices some headsets and controllers talk through.
    pub raw_devices: Vec<PathBuf>,
    /// `/dev/video*`.
    pub camera_devices: Vec<PathBuf>,
}

impl HostLayout {
    /// Reads the current machine's layout.
    pub fn detect() -> Self {
        let env = |key: &str| std::env::var_os(key).filter(|value| !value.is_empty()).map(PathBuf::from);
        let home = env("HOME");
        let config_dir = env("XDG_CONFIG_HOME").or_else(|| home.as_ref().map(|home| home.join(".config")));
        Self {
            home,
            runtime_dir: env("XDG_RUNTIME_DIR"),
            config_dir,
            xauthority: env("XAUTHORITY"),
            wayland_display: std::env::var("WAYLAND_DISPLAY").ok().filter(|name| !name.is_empty()),
            #[cfg(target_os = "linux")]
            gpu_devices: crate::linux::probe::gpu_devices(),
            #[cfg(target_os = "linux")]
            sound_devices: crate::linux::probe::list_dir("/dev/snd"),
            #[cfg(target_os = "linux")]
            controller_devices: crate::linux::probe::controller_devices(),
            #[cfg(target_os = "linux")]
            raw_devices: crate::linux::probe::raw_devices(),
            #[cfg(target_os = "linux")]
            camera_devices: crate::linux::probe::prefixed("/dev", "video"),
            #[cfg(not(target_os = "linux"))]
            gpu_devices: Vec::new(),
            #[cfg(not(target_os = "linux"))]
            sound_devices: Vec::new(),
            #[cfg(not(target_os = "linux"))]
            controller_devices: Vec::new(),
            #[cfg(not(target_os = "linux"))]
            raw_devices: Vec::new(),
            #[cfg(not(target_os = "linux"))]
            camera_devices: Vec::new(),
        }
    }
}
