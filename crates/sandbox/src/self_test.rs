//! A quick check, run inside the sandbox, of the things mods rely on: writing in the instance, reading the system, finding the GPU,
//! shared memory, and (the other way round) being kept out of other programs' data. Shown in Settings so a user, or a bug report,
//! can tell at once whether the sandbox is what broke something.

use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;
#[cfg(unix)]
use std::process::Command;

use crate::SandboxSettings;
#[cfg(unix)]
use crate::{HostLayout, PolicyInputs, confine, policy};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub name: &'static str,
    pub ok: bool,
    pub detail: String,
}

/// Runs `script` (POSIX shell) under the policy for `instance_root`; the exit status says whether it passed.
#[cfg(unix)]
fn runs_confined(instance_root: &Path, settings: &SandboxSettings, host: &HostLayout, script: &str) -> Result<bool, String> {
    let mut extra_read = settings.extra_read_folders.clone();
    extra_read.push(PathBuf::from("/usr"));
    let policy = policy::build(&PolicyInputs {
        mode: settings.mode,
        instance_root,
        java_executable: Path::new("/usr/bin/java"),
        extra_read,
        extra_read_write: settings.extra_folders.clone(),
        capabilities: settings.capabilities.clone(),
        host,
    });
    let _ = std::fs::create_dir_all(policy::scratch_dir(instance_root).join("tmp"));
    let mut command = Command::new("/bin/sh");
    command.arg("-c").arg(script).current_dir(instance_root);
    confine(&mut command, &policy)?;
    command.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    command.status().map(|status| status.success()).map_err(|err| err.to_string())
}

/// The checks that apply on this system. Empty where there is no sandbox backend that can run them.
#[cfg(unix)]
pub fn self_test(instance_root: &Path, settings: &SandboxSettings) -> Vec<Check> {
    let host = HostLayout::detect();
    let root = instance_root.display().to_string();
    let mut checks = Vec::new();
    let mut check = |name: &'static str, script: String, expect: bool, detail: &str| {
        let result = runs_confined(instance_root, settings, &host, &script);
        let (ok, detail) = match result {
            Ok(passed) => (passed == expect, detail.to_owned()),
            Err(err) => (false, err),
        };
        checks.push(Check { name, ok, detail });
    };
    check("Write in the instance folder", format!("echo ok > '{root}/.sandbox-self-test' && rm '{root}/.sandbox-self-test'"), true, "the game can save its own files");
    check("Read the system's libraries", "ls /usr > /dev/null".to_owned(), true, "programs and libraries load");
    check("Shared memory", "f=$(mktemp /dev/shm/vertex-self-test.XXXXXX) && rm \"$f\"".to_owned(), true, "GPU and compute runtimes can share buffers");
    if Path::new("/dev/dri").exists() {
        check("Find the GPU", "ls /dev/dri > /dev/null && ls /dev/dri/renderD* > /dev/null".to_owned(), true, "OpenGL, Vulkan and OpenCL can see the graphics card");
    }
    if let Some(home) = &host.home {
        for protected in [".ssh", ".config/discord", ".gnupg"] {
            let path = home.join(protected);
            if path.exists() {
                check("Other programs' private data is closed", format!("ls '{}' > /dev/null", path.display()), false, "the game cannot read it");
                break;
            }
        }
        check("The home folder is closed", format!("ls '{}' > /dev/null", home.display()), false, "mods cannot browse your files");
    }
    checks
}

#[cfg(not(unix))]
pub fn self_test(_instance_root: &Path, _settings: &SandboxSettings) -> Vec<Check> {
    Vec::new()
}
