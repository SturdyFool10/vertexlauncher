use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::capability::{Capability, SandboxMode};
use crate::catalog::sensitive_paths;
use crate::host::HostLayout;

/// What the game may touch. Built by [`build`], enforced by a backend (see [`crate::confine`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SandboxPolicy {
    /// Files and folders the game may read and run from, besides what it may also write.
    pub read: Vec<PathBuf>,
    /// Files and folders the game may read and write: its own folder, its caches, sockets it must send on.
    pub read_write: Vec<PathBuf>,
    /// Places never reachable even if a granted folder contains them (see [`crate::sensitive_paths`]). The Linux backend
    /// grants nothing outside the lists above, so this is for backends that start from "allow".
    pub deny: Vec<PathBuf>,
    /// Environment variables to set for the game: caches and temporary files go inside the instance, not the user's folders.
    pub env: Vec<(String, String)>,
    /// Java arguments to add (the temporary folder, which Java does not take from the environment).
    pub jvm_args: Vec<String>,
    /// Whether the game may use the network.
    pub network: bool,
    pub capabilities: BTreeSet<Capability>,
}

/// Everything the policy depends on.
pub struct PolicyInputs<'a> {
    pub mode: SandboxMode,
    pub instance_root: &'a Path,
    /// The `java` program that will run. Its install folder is readable.
    pub java_executable: &'a Path,
    /// Other folders the game reads: the managed runtimes' folder, the folder worlds shared between instances live in.
    pub extra_read: Vec<PathBuf>,
    /// Folders the game also writes outside its own: the shared worlds folder, folders the user added for a mod.
    pub extra_read_write: Vec<PathBuf>,
    pub capabilities: BTreeSet<Capability>,
    pub host: &'a HostLayout,
}

/// The per-instance folder for what the game writes that is not its own data: shader caches, temporary files.
pub fn scratch_dir(instance_root: &Path) -> PathBuf {
    instance_root.join(".vertexlauncher").join("scratch")
}

/// Builds the policy for one launch.
pub fn build(inputs: &PolicyInputs<'_>) -> SandboxPolicy {
    let host = inputs.host;
    let mut policy = SandboxPolicy {
        network: inputs.mode != SandboxMode::Strict,
        capabilities: inputs.capabilities.clone(),
        ..SandboxPolicy::default()
    };
    let mut read = system_read_roots();
    read.push(java_home(inputs.java_executable));
    read.extend(inputs.extra_read.iter().cloned());
    let scratch = scratch_dir(inputs.instance_root);
    let mut read_write = vec![inputs.instance_root.to_path_buf(), scratch.clone()];
    read_write.extend(inputs.extra_read_write.iter().cloned());

    // Display: Wayland and X11 sockets (a socket is connected to by writing to it).
    if let Some(runtime) = &host.runtime_dir {
        if let Some(display) = &host.wayland_display {
            let socket = Path::new(display);
            read_write.push(if socket.is_absolute() { socket.to_path_buf() } else { runtime.join(socket) });
        }
    }
    read_write.push(PathBuf::from("/tmp/.X11-unix"));
    // The name-resolution services, which are reached through sockets (a socket is connected to by being granted for writing).
    for service in ["/run/systemd/resolve", "/run/nscd", "/var/run/nscd"] {
        read_write.push(PathBuf::from(service));
    }
    // The few device nodes every program writes to (a discarded output, a terminal), and the pseudo-terminals.
    for node in ["/dev/null", "/dev/zero", "/dev/full", "/dev/tty", "/dev/pts", "/dev/ptmx"] {
        read_write.push(PathBuf::from(node));
    }
    read.extend(host.xauthority.iter().cloned());
    if host.xauthority.is_none() {
        read.extend(host.home.iter().map(|home| home.join(".Xauthority")));
    }
    // Graphics and compute: GL, Vulkan, OpenCL, CUDA and ROCm talk to the GPU through its device nodes (a mod such as C2ME's
    // accelerated module uses the GPU for compute, and must find it exactly as outside the sandbox). Shared memory is how those
    // runtimes pass buffers between processes and drivers.
    read_write.extend(host.gpu_devices.iter().cloned());
    read_write.push(PathBuf::from("/dev/shm"));
    if let Some(home) = &host.home {
        // Vulkan layers and drivers the user installed for themselves.
        read.push(home.join(".local/share/vulkan"));
    }

    for capability in &inputs.capabilities {
        match capability {
            Capability::Audio => {
                read_write.extend(host.sound_devices.iter().cloned());
                if let Some(runtime) = &host.runtime_dir {
                    read_write.push(runtime.join("pipewire-0"));
                    read_write.push(runtime.join("pipewire-0-manager"));
                    read_write.push(runtime.join("pulse"));
                }
                if let Some(config) = &host.config_dir {
                    read.push(config.join("pulse").join("cookie"));
                }
            }
            // A microphone is a sound device and the same sound server: the sound server decides what an app may record, so
            // there is nothing more to open than for output. The capability exists so the user can see and decide it.
            Capability::Microphone => {
                read_write.extend(host.sound_devices.iter().cloned());
            }
            Capability::Controllers => {
                read_write.extend(host.controller_devices.iter().cloned());
                read.push(PathBuf::from("/run/udev"));
            }
            Capability::Vr => {
                if let Some(config) = &host.config_dir {
                    read.push(config.join("openvr"));
                    read.push(config.join("openxr"));
                }
                if let Some(home) = &host.home {
                    // The runtimes themselves, not the rest of Steam's folder (login tokens live there).
                    read.push(home.join(".local/share/Steam/steamapps/common/SteamVR"));
                    read.push(home.join(".steam/steam/steamapps/common/SteamVR"));
                    read.push(home.join(".local/share/monado"));
                    read.push(home.join(".local/share/openvr"));
                }
                if let Some(runtime) = &host.runtime_dir {
                    read_write.push(runtime.join("monado_comp_ipc"));
                    read_write.push(runtime.join("steam"));
                }
                // Shared memory is how the game and the VR runtime exchange frames. Raw USB/HID access is its own capability: the
                // runtime, a separate program, is the one that talks to the headset, and a raw HID grant would also open security
                // keys.
                read_write.push(PathBuf::from("/dev/shm"));
                read.push(PathBuf::from("/run/udev"));
            }
            Capability::RawDevices => {
                read_write.extend(host.raw_devices.iter().cloned());
                read.push(PathBuf::from("/run/udev"));
            }
            Capability::Webcam => {
                read_write.extend(host.camera_devices.iter().cloned());
            }
        }
    }

    if let Some(home) = &host.home {
        policy.deny = sensitive_paths(home);
    }
    policy.env = vec![
        ("XDG_CACHE_HOME".to_owned(), scratch.join("cache").display().to_string()),
        ("MESA_SHADER_CACHE_DIR".to_owned(), scratch.join("mesa").display().to_string()),
        ("__GL_SHADER_DISK_CACHE_PATH".to_owned(), scratch.join("nv").display().to_string()),
        ("CUDA_CACHE_PATH".to_owned(), scratch.join("cuda").display().to_string()),
        ("TMPDIR".to_owned(), scratch.join("tmp").display().to_string()),
    ];
    policy.jvm_args = vec![format!("-Djava.io.tmpdir={}", scratch.join("tmp").display())];
    policy.read = dedup(read);
    policy.read_write = dedup(read_write);
    policy
}

/// The folder a `java` executable's install lives in: `.../bin/java` belongs to `...`. For a bare `java` (found on the path,
/// so under the system folders already readable) it is the executable itself.
pub fn java_home(java_executable: &Path) -> PathBuf {
    let resolved = std::fs::canonicalize(java_executable).unwrap_or_else(|_| java_executable.to_path_buf());
    match resolved.parent() {
        Some(bin) if bin.file_name().is_some_and(|name| name == "bin") => {
            bin.parent().map(Path::to_path_buf).unwrap_or(resolved)
        }
        Some(parent) => parent.to_path_buf(),
        None => resolved,
    }
}

fn dedup(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = BTreeSet::new();
    paths.into_iter().filter(|path| seen.insert(path.clone())).collect()
}

/// The system's own folders a program needs to run and draw: programs, libraries, configuration, drivers, shared data. Not
/// `/proc` as a whole: it holds every other process's command line and environment, which carries secrets (the game's own
/// access token is on its command line). A program gets its own `/proc/<pid>` (the Linux backend adds it) and the system-wide
/// files listed here.
fn system_read_roots() -> Vec<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        [
            "/app", "/usr", "/lib", "/lib32", "/lib64", "/bin", "/sbin", "/etc", "/opt", "/run/opengl-driver", "/run/current-system",
            "/nix/store", "/sys", "/proc/cpuinfo", "/proc/meminfo", "/proc/stat", "/proc/version", "/proc/filesystems",
            "/proc/mounts", "/proc/loadavg", "/proc/uptime", "/proc/sys", "/proc/driver", "/dev/random", "/dev/urandom", "/run/udev", "/dev/char", "/var/lib/flatpak/exports", "/usr/local",
        ]
        .into_iter()
        .map(PathBuf::from)
        .collect()
    }
    #[cfg(not(target_os = "linux"))]
    {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host() -> HostLayout {
        HostLayout {
            home: Some("/home/u".into()),
            runtime_dir: Some("/run/user/1000".into()),
            config_dir: Some("/home/u/.config".into()),
            xauthority: Some("/home/u/.Xauthority".into()),
            wayland_display: Some("wayland-0".into()),
            gpu_devices: vec!["/dev/dri/renderD128".into()],
            sound_devices: vec!["/dev/snd/controlC0".into()],
            controller_devices: vec!["/dev/input/js0".into()],
            raw_devices: vec!["/dev/hidraw3".into()],
            camera_devices: vec!["/dev/video0".into()],
        }
    }

    fn policy(capabilities: &[Capability], mode: SandboxMode) -> SandboxPolicy {
        let host = host();
        build(&PolicyInputs {
            mode,
            instance_root: Path::new("/data/instances/one"),
            java_executable: Path::new("/opt/java/jdk-21/bin/java"),
            extra_read: vec!["/cache/java".into()],
            extra_read_write: vec!["/data/worlds".into()],
            capabilities: capabilities.iter().copied().collect(),
            host: &host,
        })
    }

    fn touches(policy: &SandboxPolicy, path: &str) -> bool {
        let path = Path::new(path);
        policy.read.iter().chain(&policy.read_write).any(|granted| path.starts_with(granted))
    }

    #[test]
    fn the_game_gets_its_own_folder_the_gpu_and_the_display_and_nothing_of_the_users() {
        let policy = policy(&[], SandboxMode::Standard);
        assert!(touches(&policy, "/data/instances/one/mods/x.jar"));
        assert!(touches(&policy, "/data/worlds/Survival/level.dat"));
        assert!(touches(&policy, "/dev/dri/renderD128"));
        assert!(touches(&policy, "/run/user/1000/wayland-0"));
        assert!(touches(&policy, "/usr/lib/libGL.so"));
        for secret in [
            "/home/u/.ssh/id_ed25519",
            "/home/u/.config/discord/Local Storage/leveldb",
            "/home/u/.mozilla/firefox/profile/logins.json",
            "/home/u/.local/share/keyrings/login.keyring",
            "/home/u/.local/share/Steam/config/loginusers.vdf",
            "/data/instances/two/accounts.json",
            "/run/user/1000/bus",
            "/run/user/1000/discord-ipc-0",
            "/dev/input/event3",
        ] {
            assert!(!touches(&policy, secret), "{secret} must not be reachable");
        }
    }

    #[test]
    fn no_default_grant_includes_anything_in_the_sensitive_catalog() {
        let policy = policy(&Capability::ALL, SandboxMode::Standard);
        for sensitive in sensitive_paths(Path::new("/home/u")) {
            assert!(
                !touches(&policy, &sensitive.display().to_string()),
                "{} is granted",
                sensitive.display()
            );
        }
    }

    #[test]
    fn compute_devices_and_shared_memory_are_reachable_for_every_graphics_and_compute_api() {
        let mut host = host();
        host.gpu_devices = ["/dev/dri", "/dev/kfd", "/dev/nvidiactl", "/dev/nvidia0", "/dev/nvidia-uvm"].map(PathBuf::from).to_vec();
        let policy = build(&PolicyInputs {
            mode: SandboxMode::Standard,
            instance_root: Path::new("/data/instances/one"),
            java_executable: Path::new("/opt/java/jdk-21/bin/java"),
            extra_read: vec![],
            extra_read_write: vec![],
            capabilities: BTreeSet::new(),
            host: &host,
        });
        for path in ["/dev/dri/renderD128", "/dev/kfd", "/dev/nvidiactl", "/dev/nvidia0", "/dev/nvidia-uvm", "/dev/shm/hsa_shm", "/etc/OpenCL/vendors/nvidia.icd", "/etc/vulkan/icd.d/radeon.json", "/opt/rocm/lib/libamdocl64.so", "/opt/cuda/lib64/libcudart.so", "/usr/lib/libvulkan.so"] {
            assert!(touches(&policy, path), "{path} must be reachable");
        }
        assert!(policy.env.iter().any(|(key, _)| key == "CUDA_CACHE_PATH"));
    }

    #[test]
    fn controllers_open_joysticks_and_not_keyboards() {
        let without = policy(&[], SandboxMode::Standard);
        let with = policy(&[Capability::Controllers], SandboxMode::Standard);
        assert!(!touches(&without, "/dev/input/js0"));
        assert!(touches(&with, "/dev/input/js0"));
        assert!(!touches(&with, "/dev/input/event0"));
    }

    #[test]
    fn vr_opens_the_runtime_folders_but_not_the_rest_of_steam() {
        let policy = policy(&[Capability::Vr], SandboxMode::Standard);
        assert!(touches(&policy, "/home/u/.config/openvr/openvrpaths.vrpath"));
        assert!(touches(&policy, "/home/u/.local/share/Steam/steamapps/common/SteamVR/bin/vrserver"));
        assert!(!touches(&policy, "/home/u/.local/share/Steam/config/loginusers.vdf"));
        assert!(!touches(&policy, "/home/u/.local/share/Steam/ssfn123456"));
    }

    #[test]
    fn the_microphone_and_camera_are_opt_in() {
        let basic = policy(&[Capability::Audio], SandboxMode::Standard);
        assert!(!touches(&basic, "/dev/video0"));
        let camera = policy(&[Capability::Webcam], SandboxMode::Standard);
        assert!(touches(&camera, "/dev/video0"));
    }

    #[test]
    fn strict_mode_has_no_network_and_standard_has() {
        assert!(policy(&[], SandboxMode::Standard).network);
        assert!(!policy(&[], SandboxMode::Strict).network);
    }

    #[test]
    fn temporary_files_and_caches_go_inside_the_instance() {
        let policy = policy(&[], SandboxMode::Standard);
        assert!(policy.jvm_args.iter().any(|arg| arg.starts_with("-Djava.io.tmpdir=/data/instances/one/")));
        assert!(policy.env.iter().all(|(_, value)| value.starts_with("/data/instances/one/")));
    }

    #[test]
    fn the_java_install_is_the_folder_above_bin() {
        assert_eq!(java_home(Path::new("/opt/java/jdk-21/bin/java")), PathBuf::from("/opt/java/jdk-21"));
    }
}
