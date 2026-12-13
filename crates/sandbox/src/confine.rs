use std::process::Command;

use crate::policy::SandboxPolicy;

/// What a backend could not enforce, to be shown to the user (the game still starts, with the rest of the policy applied).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Confinement {
    pub warnings: Vec<String>,
}

/// Whether this machine can sandbox a game process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Support {
    Available,
    /// Not possible here, and why (shown to the user).
    Unavailable(String),
}

/// Whether the current operating system and kernel can enforce a policy.
pub fn support() -> Support {
    #[cfg(target_os = "linux")]
    {
        match crate::linux::abi_query() {
            Ok(_) => Support::Available,
            Err(reason) => Support::Unavailable(reason),
        }
    }
    #[cfg(target_os = "macos")]
    {
        if crate::macos::available() {
            Support::Available
        } else {
            Support::Unavailable("/usr/bin/sandbox-exec is missing".to_owned())
        }
    }
    #[cfg(windows)]
    {
        if crate::windows::enabled() {
            Support::Available
        } else {
            Support::Unavailable(
                "the Windows sandbox is experimental and is off until it has been tested (set VERTEX_SANDBOX_WINDOWS=1 to try it)".to_owned(),
            )
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        Support::Unavailable("sandboxing is not available on this system yet".to_owned())
    }
}

/// Applies `policy` to `command`, which has not been started yet. After this, the process it starts can reach only what the
/// policy grants. The caller adds `policy.jvm_args` to the Java arguments, and attaches the standard streams *after* this call:
/// a backend may replace the command with a wrapper around it.
pub fn confine(command: &mut Command, policy: &SandboxPolicy) -> Result<Confinement, String> {
    #[cfg(target_os = "linux")]
    {
        crate::linux::confine(command, policy)
    }
    #[cfg(target_os = "macos")]
    {
        crate::macos::confine(command, policy)
    }
    #[cfg(windows)]
    {
        let _ = (command, policy);
        Err("on Windows the game is started with `spawn_in_container`, not confined in place".to_owned())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = (command, policy);
        Err("sandboxing is not available on this system yet".to_owned())
    }
}

/// Windows: starts `command` in the container, its output going to `log`. Use this instead of [`confine`] and `spawn`.
#[cfg(windows)]
pub fn spawn_in_container(
    command: &Command,
    policy: &SandboxPolicy,
    log: &std::fs::File,
) -> Result<(crate::process::GameProcess, Confinement), String> {
    let (child, confinement) = crate::windows::spawn(command, policy, log)?;
    Ok((crate::process::GameProcess::Container(child), confinement))
}
