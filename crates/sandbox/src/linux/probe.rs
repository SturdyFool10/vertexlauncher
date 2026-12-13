//! Finds the device nodes that exist on this machine.

use std::path::PathBuf;

/// The entries of `dir`, sorted; empty when it does not exist.
pub(crate) fn list_dir(dir: &str) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(Result::ok).map(|entry| entry.path()).collect();
    paths.sort();
    paths
}

/// The entries of `dir` whose names start with `prefix`.
pub(crate) fn prefixed(dir: &str, prefix: &str) -> Vec<PathBuf> {
    list_dir(dir)
        .into_iter()
        .filter(|path| path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.starts_with(prefix)))
        .collect()
}

/// The graphics devices. The folders themselves are included, not only the nodes in them: the graphics libraries list `/dev/dri`
/// (and look in `/dev/dri/by-path`) to find a card, and a rule for each node alone does not let them do that. A program that
/// cannot find its card falls back to software rendering (llvmpipe).
pub(crate) fn gpu_devices() -> Vec<PathBuf> {
    let mut devices = Vec::new();
    if std::path::Path::new("/dev/dri").exists() {
        devices.push(PathBuf::from("/dev/dri"));
    }
    devices.extend(prefixed("/dev", "nvidia"));
    if std::path::Path::new("/dev/nvidia-caps").exists() {
        devices.push(PathBuf::from("/dev/nvidia-caps"));
    }
    // /dev/kfd: AMD compute (ROCm, OpenCL, HIP). /dev/accel: other accelerators. /dev/dxg: the GPU inside WSL.
    for single in ["/dev/kfd", "/dev/accel", "/dev/dxg"] {
        if std::path::Path::new(single).exists() {
            devices.push(PathBuf::from(single));
        }
    }
    devices
}

pub(crate) fn raw_devices() -> Vec<PathBuf> {
    let mut devices = prefixed("/dev", "hidraw");
    devices.push(PathBuf::from("/dev/bus/usb"));
    devices.retain(|path| path.exists());
    devices
}

/// Gamepads and joysticks: the legacy `js*` nodes, and the `event*` nodes the system's device database tags as joysticks.
/// Keyboards and mice also have `event*` nodes and must not be opened: they would let a mod log what is typed in other windows.
pub(crate) fn controller_devices() -> Vec<PathBuf> {
    let mut devices = prefixed("/dev/input", "js");
    devices.extend(tagged_joystick_event_nodes(std::path::Path::new("/run/udev/data"), std::path::Path::new("/dev/input")));
    devices
}

/// The `event*` nodes under `input_dir` that the udev database in `udev_data` tags as joysticks (`ID_INPUT_JOYSTICK=1`).
/// A node `eventN` has the device number 13:(64+N), and its record is the file `c13:<minor>` in `udev_data`.
pub(crate) fn tagged_joystick_event_nodes(udev_data: &std::path::Path, input_dir: &std::path::Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(udev_data) else {
        return Vec::new();
    };
    let mut nodes = Vec::new();
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name();
        let Some(minor) = name.to_str().and_then(|name| name.strip_prefix("c13:")).and_then(|minor| minor.parse::<u32>().ok()) else {
            continue;
        };
        if !(64..64 + 1024).contains(&minor) {
            continue;
        }
        let Ok(record) = std::fs::read_to_string(entry.path()) else {
            continue;
        };
        if record.lines().any(|line| line.trim() == "E:ID_INPUT_JOYSTICK=1") {
            nodes.push(input_dir.join(format!("event{}", minor - 64)));
        }
    }
    nodes.sort();
    nodes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_event_nodes_the_system_tags_as_joysticks_are_found() {
        let dir = std::env::temp_dir().join(format!("sandbox-udev-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("c13:67"), "I:1\nE:ID_INPUT=1\nE:ID_INPUT_JOYSTICK=1\n").unwrap();
        std::fs::write(dir.join("c13:68"), "I:1\nE:ID_INPUT=1\nE:ID_INPUT_KEYBOARD=1\n").unwrap();
        std::fs::write(dir.join("b8:1"), "E:ID_INPUT_JOYSTICK=1\n").unwrap();
        let nodes = tagged_joystick_event_nodes(&dir, std::path::Path::new("/dev/input"));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(nodes, vec![PathBuf::from("/dev/input/event3")]);
    }
}
