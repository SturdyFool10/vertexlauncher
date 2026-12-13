//! Runs a command under the sandbox policy for an instance folder, with this machine's real layout:
//! `cargo run -p sandbox --example confine -- <instance-root> <java> [capabilities,..] -- <command> [args..]`
//! Capabilities: audio, microphone, controllers, vr, raw, webcam. Prints the command's exit status.

use std::path::PathBuf;
use std::process::Command;

use sandbox::{Capability, HostLayout, PolicyInputs, SandboxMode, confine, policy};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let split = args.iter().position(|arg| arg == "--").expect("missing `--` before the command");
    let (head, command_args) = (&args[..split], &args[split + 1..]);
    let instance_root = PathBuf::from(&head[0]);
    let java = PathBuf::from(&head[1]);
    let capabilities = head
        .get(2)
        .map(|list| {
            list.split(',')
                .filter_map(|name| match name {
                    "audio" => Some(Capability::Audio),
                    "microphone" => Some(Capability::Microphone),
                    "controllers" => Some(Capability::Controllers),
                    "vr" => Some(Capability::Vr),
                    "raw" => Some(Capability::RawDevices),
                    "webcam" => Some(Capability::Webcam),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    let host = HostLayout::detect();
    let policy = policy::build(&PolicyInputs {
        mode: SandboxMode::Standard,
        instance_root: &instance_root,
        java_executable: &java,
        extra_read: vec![],
        extra_read_write: vec![],
        capabilities,
        host: &host,
    });
    let _ = std::fs::create_dir_all(policy::scratch_dir(&instance_root).join("tmp"));
    let mut command = Command::new(&command_args[0]);
    command.args(&command_args[1..]).current_dir(&instance_root);
    match confine(&mut command, &policy) {
        Ok(confinement) => {
            for warning in confinement.warnings {
                eprintln!("[sandbox] warning: {warning}");
            }
        }
        Err(err) => {
            eprintln!("[sandbox] {err}");
            std::process::exit(2);
        }
    }
    let status = command.status().expect("spawn");
    eprintln!("[sandbox] exit status: {status}");
}
