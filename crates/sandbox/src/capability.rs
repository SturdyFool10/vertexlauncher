use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// How an instance is sandboxed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SandboxMode {
    /// The game sees its own folder, the system's libraries and the devices a game needs; nothing else of the user's.
    #[default]
    Standard,
    /// Like [`Standard`](Self::Standard), without network access.
    Strict,
    /// No sandbox.
    Off,
}

impl SandboxMode {
    pub fn enabled(self) -> bool {
        self != Self::Off
    }
}

/// Something beyond the basics (display, GPU, own folder, network) that a mod may legitimately need. Each one opens
/// exactly the devices, sockets and folders it takes on each system, and nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Capability {
    /// Sound output.
    Audio,
    /// Sound input (voice chat mods).
    Microphone,
    /// Game controllers: gamepads and joysticks, not keyboards or mice (Controllify).
    Controllers,
    /// Virtual reality runtimes (Vivecraft: SteamVR, Monado, OpenXR).
    Vr,
    /// Bluetooth and raw USB/HID devices that some headsets and controllers use.
    RawDevices,
    /// Cameras.
    Webcam,
}

impl Capability {
    pub const ALL: [Capability; 6] = [
        Capability::Audio,
        Capability::Microphone,
        Capability::Controllers,
        Capability::Vr,
        Capability::RawDevices,
        Capability::Webcam,
    ];

    /// What a new instance gets: sound and controllers, which nearly every setup uses; the rest is opt-in (or suggested
    /// when a mod that needs it is installed).
    pub fn defaults() -> BTreeSet<Capability> {
        [Capability::Audio, Capability::Controllers].into_iter().collect()
    }
}

/// How one launch is sandboxed: the mode, what it may use beyond the basics, and the extra folders the user opened for a mod.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SandboxSettings {
    pub mode: SandboxMode,
    pub capabilities: BTreeSet<Capability>,
    /// Folders (besides the instance and the worlds shared between instances) that the game may read and write.
    pub extra_folders: Vec<std::path::PathBuf>,
    /// Folders the game may only read: a shared schematics or resource folder, for example.
    pub extra_read_folders: Vec<std::path::PathBuf>,
    /// When the system cannot sandbox (a Linux kernel without Landlock), start the game unsandboxed anyway. Off by default:
    /// the launch stops with an explanation instead.
    pub allow_unsandboxed_fallback: bool,
}

impl Default for SandboxSettings {
    fn default() -> Self {
        Self {
            mode: SandboxMode::Standard,
            capabilities: Capability::defaults(),
            extra_folders: Vec::new(),
            extra_read_folders: Vec::new(),
            // Only Linux and macOS have a sandbox that has been put through its paces; elsewhere the launcher keeps starting the
            // game as before (and says so in the launch log) until the Windows backend is verified and switched on.
            allow_unsandboxed_fallback: !cfg!(any(target_os = "linux", target_os = "macos")),
        }
    }
}
