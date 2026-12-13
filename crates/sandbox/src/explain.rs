//! Turns what the sandbox refused into sentences for the console: what the game tried, and, when a setting would let it, which.

use std::path::{Path, PathBuf};

use crate::capability::{Capability, SandboxMode, SandboxSettings};
use crate::denials::{Denial, folder_to_allow, is_protected};

/// What would let a blocked action through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fix {
    /// Turn a capability on.
    Capability(Capability),
    /// Add a folder to the extra (read-only, or read-and-write) folders.
    AllowFolder { folder: PathBuf, write: bool },
    /// The network is off in this instance's sandbox mode.
    Network,
    /// Nothing: this is another program's private data or socket, kept closed on purpose.
    Protected,
}

/// One blocked action, with its explanation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blocked {
    /// What the game tried, in words: "read /home/u/Documents/a.txt".
    pub action: String,
    pub fix: Fix,
}

impl Capability {
    /// The name the setting has in the launcher's sandbox settings.
    pub fn setting_name(self) -> &'static str {
        match self {
            Capability::Audio => "Sound",
            Capability::Microphone => "Microphone",
            Capability::Controllers => "Game controllers",
            Capability::Vr => "Virtual reality",
            Capability::RawDevices => "Bluetooth and USB devices",
            Capability::Webcam => "Camera",
        }
    }
}

impl Blocked {
    /// What to tell the user to do about it.
    pub fn hint(&self) -> String {
        match &self.fix {
            Fix::Capability(capability) => format!(
                "if this is expected, turn on \"{}\" in the Game Sandbox settings",
                capability.setting_name()
            ),
            Fix::AllowFolder { folder, write } => format!(
                "if this is expected, add {} under \"{}\" in the Game Sandbox settings",
                folder.display(),
                if *write { "Extra folders" } else { "Extra read-only folders" }
            ),
            Fix::Network => "if this is expected, set \"Game sandbox\" to \"On\" (not \"On, without network\") in the Game Sandbox settings".to_owned(),
            Fix::Protected => "this is another program's private data and stays blocked on purpose".to_owned(),
        }
    }
}

/// The capability whose devices or folders `path` belongs to, if it belongs to one.
fn capability_for(path: &Path) -> Option<Capability> {
    let text = path.display().to_string();
    let lower = text.to_lowercase();
    if text.starts_with("/dev/video") {
        return Some(Capability::Webcam);
    }
    if text.starts_with("/dev/hidraw") || text.starts_with("/dev/bus/usb") {
        return Some(Capability::RawDevices);
    }
    if text.starts_with("/dev/input/") {
        return Some(Capability::Controllers);
    }
    if text.starts_with("/dev/snd") || lower.contains("/pulse") || lower.contains("pipewire") {
        return Some(Capability::Audio);
    }
    if ["openvr", "openxr", "steamvr", "monado", "vrclient", "vrpath"].iter().any(|word| lower.contains(word)) {
        return Some(Capability::Vr);
    }
    None
}

/// Another program's socket: the session bus and its keyring, the ssh agent, a chat client's IPC. Never offered.
fn is_private_socket(path: &Path) -> bool {
    let text = path.display().to_string().to_lowercase();
    text.contains("/bus") && text.starts_with("/run/user/")
        || text.contains("discord-ipc")
        || text.contains("ssh-agent")
        || text.contains("/keyring")
        || text.contains("gnupg")
}

/// Explains each refusal. `network_blocked` is whether the logs show the game refused network access.
pub fn explain(denials: &[Denial], network_blocked: bool, settings: &SandboxSettings, home: Option<&Path>) -> Vec<Blocked> {
    let mut out = Vec::new();
    if network_blocked && settings.mode == SandboxMode::Strict {
        out.push(Blocked { action: "use the network".to_owned(), fix: Fix::Network });
    }
    for denial in denials {
        let verb = if denial.write { "change" } else { "read" };
        let action = format!("{verb} {}", denial.path.display());
        let fix = if is_protected(&denial.path, home) || is_private_socket(&denial.path) {
            Fix::Protected
        } else if let Some(capability) = capability_for(&denial.path).filter(|capability| !settings.capabilities.contains(capability)) {
            Fix::Capability(capability)
        } else {
            Fix::AllowFolder { folder: folder_to_allow(&denial.path), write: denial.write }
        };
        out.push(Blocked { action, fix });
    }
    out
}

/// The lines for the launcher's console: one sentence saying what the instance tried and that the sandbox blocked it, then, for
/// each blocked action, what would allow it. Empty when nothing was blocked.
pub fn report_lines(instance_name: &str, blocked: &[Blocked]) -> Vec<String> {
    const LISTED: usize = 6;
    if blocked.is_empty() {
        return Vec::new();
    }
    let mut actions: Vec<String> = blocked.iter().take(LISTED).map(|item| item.action.clone()).collect();
    if blocked.len() > LISTED {
        actions.push(format!("{} more things", blocked.len() - LISTED));
    }
    let list = match actions.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        Some((only, _)) => only.clone(),
        None => String::new(),
    };
    let mut lines = vec![format!("Instance {instance_name} attempted to {list} and was blocked by the sandbox rules.")];
    for item in blocked.iter().take(LISTED) {
        lines.push(format!("  {}: {}.", item.action, item.hint()));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn denial(path: &str, write: bool) -> Denial {
        Denial { path: PathBuf::from(path), write, count: 1 }
    }

    fn explained(denials: &[Denial], network: bool, settings: &SandboxSettings) -> Vec<Blocked> {
        explain(denials, network, settings, Some(Path::new("/home/u")))
    }

    #[test]
    fn a_blocked_folder_says_which_setting_adds_it() {
        let blocked = explained(&[denial("/home/u/Documents/schematics/a.litematic", false), denial("/home/u/Pictures/x.png", true)], false, &SandboxSettings::default());
        assert_eq!(blocked[0].action, "read /home/u/Documents/schematics/a.litematic");
        assert!(blocked[0].hint().contains("\"Extra read-only folders\""), "{}", blocked[0].hint());
        assert!(blocked[0].hint().contains("/home/u/Documents/schematics"));
        assert!(blocked[1].hint().contains("\"Extra folders\""));
    }

    #[test]
    fn a_blocked_device_names_the_toggle_for_it() {
        let blocked = explained(&[denial("/dev/video0", false), denial("/dev/hidraw3", false), denial("/home/u/.config/openvr/openvrpaths.vrpath", false)], false, &SandboxSettings::default());
        assert_eq!(blocked[0].fix, Fix::Capability(Capability::Webcam));
        assert_eq!(blocked[1].fix, Fix::Capability(Capability::RawDevices));
        assert_eq!(blocked[2].fix, Fix::Capability(Capability::Vr));
        assert!(blocked[0].hint().contains("\"Camera\""));
    }

    #[test]
    fn a_capability_that_is_already_on_does_not_get_a_toggle_hint() {
        let mut settings = SandboxSettings::default();
        settings.capabilities.insert(Capability::Webcam);
        let blocked = explained(&[denial("/dev/video0", false)], false, &settings);
        assert!(matches!(blocked[0].fix, Fix::AllowFolder { .. }));
    }

    #[test]
    fn private_data_and_sockets_are_never_offered() {
        let blocked = explained(&[denial("/home/u/.config/discord/Local Storage/x", false), denial("/run/user/1000/bus", false), denial("/run/user/1000/discord-ipc-0", false)], false, &SandboxSettings::default());
        assert!(blocked.iter().all(|item| item.fix == Fix::Protected));
        assert!(blocked[0].hint().contains("on purpose"));
    }

    #[test]
    fn a_refused_network_is_explained_only_in_strict_mode() {
        let strict = SandboxSettings { mode: SandboxMode::Strict, ..SandboxSettings::default() };
        assert_eq!(explained(&[], true, &strict)[0].fix, Fix::Network);
        assert!(explained(&[], true, &SandboxSettings::default()).is_empty());
    }

    #[test]
    fn the_console_report_names_the_instance_the_actions_and_the_fix() {
        let blocked = explained(&[denial("/home/u/Documents/a.txt", false), denial("/dev/video0", false)], false, &SandboxSettings::default());
        let lines = report_lines("Create Pack", &blocked);
        assert_eq!(lines[0], "Instance Create Pack attempted to read /home/u/Documents/a.txt and read /dev/video0 and was blocked by the sandbox rules.");
        assert!(lines[1].starts_with("  read /home/u/Documents/a.txt: if this is expected, add /home/u/Documents under \"Extra read-only folders\""));
        assert!(lines[2].contains("turn on \"Camera\" in the Game Sandbox settings"));
        assert!(report_lines("X", &[]).is_empty());
    }
}
