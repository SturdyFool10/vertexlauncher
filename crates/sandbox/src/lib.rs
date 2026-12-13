//! Sandboxing for the game process.
//!
//! The game and every mod it loads run as the user, so a malicious mod could read the files of other programs (a Discord
//! token store, a browser's saved passwords, SSH keys) or the launcher's own accounts. This crate describes what the game
//! may touch ([`SandboxPolicy`], built by [`policy::build`]) and has one backend per operating system that enforces it when
//! the process is started ([`confine`]).
//!
//! What a sandbox cannot do is stated in the launcher: the game needs the Minecraft access token, so a mod can still misuse
//! that, and the network stays open, so a mod can send out whatever it can read (which is why reading is what is restricted).

mod capability;
mod catalog;
mod confine;
mod denials;
mod explain;
mod host;
mod process;
mod self_test;
mod suggest;
pub mod policy;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod seatbelt;
#[cfg(windows)]
mod windows;

pub use capability::{Capability, SandboxMode, SandboxSettings};
pub use catalog::sensitive_paths;
pub use denials::{Denial, Scan, folder_to_allow, is_protected, network_refused, parse_denials, scan_instance, scan_instance_logs};
pub use explain::{Blocked, Fix, explain, report_lines};
pub use confine::{Confinement, Support, confine, support};
#[cfg(windows)]
pub use confine::spawn_in_container;
pub use host::HostLayout;
pub use process::GameProcess;
pub use self_test::{Check, self_test};
pub use suggest::suggested_capabilities;
pub use policy::{PolicyInputs, SandboxPolicy};
#[cfg(windows)]
pub use windows::ContainerChild;
