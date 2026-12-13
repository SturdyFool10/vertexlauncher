//! Runs real child processes under the Linux backend and checks what they can and cannot reach. Skipped on a kernel without
//! Landlock.
#![cfg(target_os = "linux")]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use sandbox::{Capability, HostLayout, PolicyInputs, SandboxMode, Support, confine, policy, support};

struct Setup {
    root: PathBuf,
    instance: PathBuf,
    home: PathBuf,
}

impl Setup {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("sandbox-it-{name}-{}", std::process::id()));
        let instance = root.join("instance");
        let home = root.join("home");
        for dir in [instance.clone(), home.join(".ssh"), home.join(".config/discord"), root.join("shared")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(home.join(".ssh/id_ed25519"), "PRIVATE KEY").unwrap();
        std::fs::write(home.join(".config/discord/token"), "TOKEN").unwrap();
        std::fs::write(root.join("shared/note"), "shared").unwrap();
        Setup { root, instance, home }
    }

    /// Runs `script` under the sandbox; true when it succeeded.
    fn runs(&self, mode: SandboxMode, capabilities: &[Capability], script: &str) -> bool {
        let host = HostLayout { home: Some(self.home.clone()), config_dir: Some(self.home.join(".config")), ..HostLayout::default() };
        let policy = policy::build(&PolicyInputs {
            mode,
            instance_root: &self.instance,
            java_executable: Path::new("/usr/bin/java"),
            extra_read: vec![],
            extra_read_write: vec![self.root.join("shared")],
            capabilities: capabilities.iter().copied().collect::<BTreeSet<_>>(),
            host: &host,
        });
        let mut command = Command::new("/bin/sh");
        command.arg("-c").arg(script).current_dir(&self.instance);
        confine(&mut command, &policy).expect("confine");
        command.status().expect("spawn").success()
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn available() -> bool {
    match support() {
        Support::Available => true,
        Support::Unavailable(why) => {
            eprintln!("skipped: {why}");
            false
        }
    }
}

#[test]
fn the_game_can_use_its_own_folder_and_the_system_but_not_the_users_secrets() {
    if !available() {
        return;
    }
    let s = Setup::new("files");
    let instance = s.instance.display();
    let home = s.home.display();
    assert!(s.runs(SandboxMode::Standard, &[], &format!("echo hi > '{instance}/out' && cat '{instance}/out' && ls /usr > /dev/null")));
    assert!(!s.runs(SandboxMode::Standard, &[], &format!("cat '{home}/.ssh/id_ed25519'")), "the SSH key was readable");
    assert!(!s.runs(SandboxMode::Standard, &[], &format!("cat '{home}/.config/discord/token'")), "the Discord token was readable");
    assert!(!s.runs(SandboxMode::Standard, &[], &format!("echo x > '{home}/dropped'")), "a file was written outside the instance");
    assert!(!s.runs(SandboxMode::Standard, &[], &format!("ls '{home}'")), "the home folder could be listed");
}

#[test]
fn folders_the_launcher_grants_beyond_the_instance_work() {
    if !available() {
        return;
    }
    let s = Setup::new("shared");
    let shared = s.root.join("shared").display().to_string();
    assert!(s.runs(SandboxMode::Standard, &[], &format!("cat '{shared}/note' && echo more >> '{shared}/note'")));
}

#[test]
fn other_processes_command_lines_are_hidden_but_the_games_own_are_not() {
    if !available() {
        return;
    }
    let s = Setup::new("proc");
    assert!(!s.runs(SandboxMode::Standard, &[], "cat /proc/1/cmdline > /dev/null"), "another process's command line was readable");
    // The sandboxed process itself (the shell, through its own builtin `read`: a `cat` it starts is another process, with another
    // pid, and gets no /proc folder of its own).
    assert!(s.runs(SandboxMode::Standard, &[], "read -r first < /proc/$$/status"));
    assert!(s.runs(SandboxMode::Standard, &[], "cat /proc/cpuinfo > /dev/null"));
}

#[test]
fn caches_and_temporary_files_are_redirected_into_the_instance() {
    if !available() {
        return;
    }
    let s = Setup::new("scratch");
    let scratch = policy::scratch_dir(&s.instance);
    std::fs::create_dir_all(scratch.join("tmp")).unwrap();
    assert!(s.runs(SandboxMode::Standard, &[], "mktemp > /dev/null && test -n \"$XDG_CACHE_HOME\""));
}

#[test]
fn strict_mode_blocks_tcp_where_the_kernel_can() {
    if !available() {
        return;
    }
    // Landlock's network rules need kernel 6.7; skip where they are missing.
    let major_minor: Vec<u32> = std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .unwrap_or_default()
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|part| part.parse().ok())
        .take(2)
        .collect();
    if major_minor.as_slice() < &[6, 7][..] {
        return;
    }
    let s = Setup::new("net");
    let _ = Capability::ALL;
    // A TCP connection to a port nothing listens on fails either way; what differs is the error: Landlock refuses first, with
    // "permission denied" (EACCES), where the network would answer "connection refused". Use bash's /dev/tcp.
    let refused = |mode| {
        let host = HostLayout::default();
        let policy = policy::build(&PolicyInputs {
            mode,
            instance_root: &s.instance,
            java_executable: Path::new("/usr/bin/java"),
            extra_read: vec![],
            extra_read_write: vec![],
            capabilities: BTreeSet::new(),
            host: &host,
        });
        let mut command = Command::new("/bin/bash");
        command.arg("-c").arg("exec 3<>/dev/tcp/127.0.0.1/9 2>&1").current_dir(&s.instance);
        confine(&mut command, &policy).unwrap();
        let output = command.output().unwrap();
        String::from_utf8_lossy(&output.stderr).to_lowercase()
    };
    assert!(refused(SandboxMode::Strict).contains("permission denied"), "strict mode did not block TCP");
    assert!(!refused(SandboxMode::Standard).contains("permission denied"), "standard mode blocked TCP");
}

/// Whether a sandboxed Python can connect to the unix socket at `socket` when its folder is granted `writable` or read-only.
fn connects(name: &str, writable: bool) -> bool {
    connects_with(name, if writable { Some(true) } else { Some(false) })
}

/// `None`: the socket folder is not granted at all.
fn connects_with(name: &str, grant: Option<bool>) -> bool {
    use std::os::unix::net::UnixListener;
    let s = Setup::new(name);
    let dir = s.root.join("sock");
    std::fs::create_dir_all(&dir).unwrap();
    let socket = dir.join("s");
    let _listener = UnixListener::bind(&socket).unwrap();
    let host = HostLayout { home: Some(s.home.clone()), ..HostLayout::default() };
    let (read, write) = match grant {
        Some(true) => (vec![], vec![dir.clone()]),
        Some(false) => (vec![dir.clone()], vec![]),
        None => (vec![], vec![]),
    };
    let policy = policy::build(&PolicyInputs {
        mode: SandboxMode::Standard,
        instance_root: &s.instance,
        java_executable: Path::new("/usr/bin/java"),
        extra_read: read,
        extra_read_write: write,
        capabilities: BTreeSet::new(),
        host: &host,
    });
    let mut command = Command::new("/usr/bin/python3");
    command
        .arg("-c")
        .arg(format!("import socket,sys; c=socket.socket(socket.AF_UNIX); c.connect({:?})", socket.display().to_string()))
        .current_dir(&s.instance);
    confine(&mut command, &policy).unwrap();
    command.status().unwrap().success()
}

#[test]
fn a_read_only_folder_does_not_let_the_game_connect_to_sockets_in_it() {
    if !available() || !Path::new("/usr/bin/python3").exists() {
        return;
    }
    assert!(connects("sock-rw", true), "a writable folder must allow connecting");
    assert!(!connects("sock-ro", false), "a read-only folder must not allow connecting: the D-Bus and ssh-agent sockets stay unreachable");
}

#[test]
fn a_socket_in_a_folder_that_is_not_granted_cannot_be_connected_to() {
    if !available() || !Path::new("/usr/bin/python3").exists() {
        return;
    }
    assert!(!connects_with("sock-none", None), "an ungranted socket was reachable");
}

#[test]
fn the_self_test_passes_on_a_sandbox_that_works() {
    if !available() {
        return;
    }
    let s = Setup::new("selftest");
    let checks = sandbox::self_test(&s.instance, &sandbox::SandboxSettings::default());
    assert!(!checks.is_empty());
    for check in &checks {
        assert!(check.ok, "{}: {}", check.name, check.detail);
    }
}
