//! Compares a few workloads with and without the sandbox: many file opens, process starts, loopback TCP round trips.
//! `cargo run --release -p sandbox --example bench` (Unix). Prints times and the ratio; a ratio above about 1.10 is a regression.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use sandbox::{HostLayout, PolicyInputs, SandboxMode, confine, policy};

fn time(label: &str, sandboxed: bool, script: &str, instance: &Path) -> f64 {
    let mut command = Command::new("/bin/sh");
    command.arg("-c").arg(script).current_dir(instance);
    if sandboxed {
        let host = HostLayout::detect();
        let policy = policy::build(&PolicyInputs {
            mode: SandboxMode::Standard,
            instance_root: instance,
            java_executable: Path::new("/usr/bin/java"),
            extra_read: vec![],
            extra_read_write: vec![],
            capabilities: Default::default(),
            host: &host,
        });
        confine(&mut command, &policy).expect("confine");
    }
    command.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let started = Instant::now();
    let status = command.status().expect("spawn");
    let seconds = started.elapsed().as_secs_f64();
    println!("{label:<28} {} {seconds:.3}s{}", if sandboxed { "sandboxed  " } else { "unsandboxed" }, if status.success() { "" } else { " (failed)" });
    seconds
}

fn main() {
    let instance = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "/tmp/sandbox-bench".to_owned()));
    std::fs::create_dir_all(&instance).unwrap();
    let workloads = [
        ("open 150k system files", "find /usr -type f 2>/dev/null | head -150000 | xargs -d '\\n' stat -c %s > /dev/null 2>&1"),
        ("write and read 3k files", "i=0; while [ $i -lt 3000 ]; do echo $i > f$i; cat f$i > /dev/null; i=$((i+1)); done; rm -f f[0-9]*"),
        ("start 1000 processes", "i=0; while [ $i -lt 1000 ]; do /bin/true; i=$((i+1)); done"),
    ];
    for (label, script) in workloads {
        let plain = time(label, false, script, &instance);
        let boxed = time(label, true, script, &instance);
        println!("{label:<28} ratio {:.2}\n", boxed / plain);
    }
}
