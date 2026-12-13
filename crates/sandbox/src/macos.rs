//! The macOS backend: the game is started through `sandbox-exec` with a generated Seatbelt profile. `sandbox-exec` is marked
//! deprecated by Apple but ships with every macOS and is what the system's own tools and other launchers still use.

use std::path::Path;
use std::process::Command;

use crate::confine::Confinement;
use crate::policy::SandboxPolicy;
use crate::seatbelt;

const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

pub(crate) fn available() -> bool {
    Path::new(SANDBOX_EXEC).exists()
}

/// Replaces `command` with one that runs the same program under the profile. The standard streams are not carried over (a
/// command's streams cannot be read back), so the caller attaches them after this.
pub(crate) fn confine(command: &mut Command, policy: &SandboxPolicy) -> Result<Confinement, String> {
    if !available() {
        return Err(format!("{SANDBOX_EXEC} is missing"));
    }
    let mut wrapped = Command::new(SANDBOX_EXEC);
    // No `--`: sandbox-exec takes the first argument it does not know as the program, and the program is an absolute path or
    // a name, never an option.
    wrapped.arg("-p").arg(seatbelt::profile(policy)).arg(command.get_program()).args(command.get_args());
    for (key, value) in command.get_envs() {
        match value {
            Some(value) => wrapped.env(key, value),
            None => wrapped.env_remove(key),
        };
    }
    for (key, value) in &policy.env {
        wrapped.env(key, value);
    }
    if let Some(dir) = command.get_current_dir() {
        wrapped.current_dir(dir);
    }
    *command = wrapped;
    Ok(Confinement::default())
}
