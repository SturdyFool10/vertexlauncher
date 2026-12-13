//! The Linux backend: Landlock, a kernel feature (5.13 and newer) that lets a process give up access to files for good.
//! It needs no helper program, no privileges and no user namespace, so it works wherever the launcher does (an AppImage, a
//! distribution that restricts namespaces). Everything that is not granted by the policy fails with "permission denied".
//!
//! The kernel interface is three system calls, made directly: there is no library in the dependency tree for it, and the
//! part used here is small. All the work that allocates or can fail for ordinary reasons (opening the granted paths, building
//! the rule set) is done in the launcher before the game's process is forked; the forked child only restricts itself, which
//! is what is safe to do between `fork` and `exec`.

pub(crate) mod probe;

use std::ffi::CString;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;

use crate::confine::Confinement;
use crate::policy::SandboxPolicy;

const SYS_LANDLOCK_CREATE_RULESET: libc::c_long = 444;
const SYS_LANDLOCK_ADD_RULE: libc::c_long = 445;
const SYS_LANDLOCK_RESTRICT_SELF: libc::c_long = 446;

const CREATE_RULESET_VERSION: libc::c_ulong = 1 << 0;
const RULE_PATH_BENEATH: libc::c_int = 1;

const EXECUTE: u64 = 1 << 0;
const WRITE_FILE: u64 = 1 << 1;
const READ_FILE: u64 = 1 << 2;
const READ_DIR: u64 = 1 << 3;
const REMOVE_DIR: u64 = 1 << 4;
const REMOVE_FILE: u64 = 1 << 5;
const MAKE_CHAR: u64 = 1 << 6;
const MAKE_DIR: u64 = 1 << 7;
const MAKE_REG: u64 = 1 << 8;
const MAKE_SOCK: u64 = 1 << 9;
const MAKE_FIFO: u64 = 1 << 10;
const MAKE_BLOCK: u64 = 1 << 11;
const MAKE_SYM: u64 = 1 << 12;
const REFER: u64 = 1 << 13;
const TRUNCATE: u64 = 1 << 14;
/// Looking up a pathname unix socket to connect to it (Landlock version 9, Linux 6.19+). Without handling it, a sandboxed program
/// can still reach the session bus, the ssh agent, Discord's IPC socket and every other socket in the file system.
const RESOLVE_UNIX: u64 = 1 << 16;

const NET_BIND_TCP: u64 = 1 << 0;
const NET_CONNECT_TCP: u64 = 1 << 1;

#[repr(C)]
struct RulesetAttr {
    handled_access_fs: u64,
    handled_access_net: u64,
}

#[repr(C, packed)]
struct PathBeneathAttr {
    allowed_access: u64,
    parent_fd: i32,
}

/// The Landlock version the running kernel offers, or `None` when it has none (too old, or the module is not enabled).
/// The Landlock version, or why there is none: a kernel without it answers "not implemented", one with it switched off says
/// so, and a container whose filter forbids the call (some Flatpak and Docker setups) answers "not permitted".
pub(crate) fn abi_query() -> Result<u32, String> {
    // SAFETY: a query with a null attribute and the version flag reads nothing and writes nothing.
    let version = unsafe { libc::syscall(SYS_LANDLOCK_CREATE_RULESET, std::ptr::null::<RulesetAttr>(), 0usize, CREATE_RULESET_VERSION) };
    if version >= 1 {
        return Ok(version as u32);
    }
    let reason = match io::Error::last_os_error().raw_os_error() {
        Some(libc::ENOSYS) => "this kernel is older than Linux 5.13".to_owned(),
        Some(libc::EOPNOTSUPP) => "the Landlock module is not enabled in this kernel (add `landlock` to the `lsm=` boot option)".to_owned(),
        Some(libc::EPERM) => "this container or its filter forbids the Landlock system calls".to_owned(),
        Some(code) => format!("the Landlock query failed (error {code})"),
        None => "the Landlock query failed".to_owned(),
    };
    Err(reason)
}

/// Every file system right the given version knows about.
fn handled_fs(abi: u32) -> u64 {
    let mut rights = EXECUTE | WRITE_FILE | READ_FILE | READ_DIR | REMOVE_DIR | REMOVE_FILE | MAKE_CHAR | MAKE_DIR | MAKE_REG
        | MAKE_SOCK | MAKE_FIFO | MAKE_BLOCK | MAKE_SYM;
    if abi >= 2 {
        rights |= REFER;
    }
    if abi >= 3 {
        rights |= TRUNCATE;
    }
    if abi >= 9 {
        rights |= RESOLVE_UNIX;
    }
    rights
}

/// What a read-only grant allows on this kind of path.
fn read_rights(is_dir: bool) -> u64 {
    if is_dir { EXECUTE | READ_FILE | READ_DIR } else { EXECUTE | READ_FILE }
}

/// What a read-write grant allows on this kind of path. Directory-only rights are an error on a file.
fn write_rights(handled: u64, is_dir: bool) -> u64 {
    if is_dir { handled } else { handled & (EXECUTE | WRITE_FILE | READ_FILE | TRUNCATE | RESOLVE_UNIX) }
}

struct Grant {
    fd: OwnedFd,
    rights: u64,
}

fn open_path(path: &Path) -> Option<(OwnedFd, bool)> {
    let c_path = CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: `c_path` is a valid NUL-terminated string; the descriptor returned is owned from here on.
    let fd = unsafe { libc::open(c_path.as_ptr(), libc::O_PATH | libc::O_CLOEXEC) };
    if fd < 0 {
        return None;
    }
    // SAFETY: `fd` was just returned by `open` and nothing else owns it.
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    let mut stat: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: `fd` is open and `stat` is a valid buffer.
    let ok = unsafe { libc::fstat(fd.as_raw_fd(), &mut stat) } == 0;
    ok.then(|| (fd, stat.st_mode & libc::S_IFMT == libc::S_IFDIR))
}

fn add_path_rule(ruleset: i32, fd: i32, rights: u64) -> io::Result<()> {
    let attr = PathBeneathAttr { allowed_access: rights, parent_fd: fd };
    // SAFETY: `attr` is a valid, fully initialised rule description for the duration of the call.
    let result = unsafe { libc::syscall(SYS_LANDLOCK_ADD_RULE, ruleset, RULE_PATH_BENEATH, &attr as *const PathBeneathAttr, 0u32) };
    if result == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

/// Applies `policy` to `command`: the environment it sets, and a restriction the child puts on itself just before it runs
/// the program. Paths of the policy that do not exist on this machine are skipped.
pub(crate) fn confine(command: &mut Command, policy: &SandboxPolicy) -> Result<Confinement, String> {
    let abi = abi_query()?;
    let mut warnings = Vec::new();
    let handled = handled_fs(abi);
    // Strict mode: handling TCP bind and connect with no rule allowing a port denies all of it (name lookups use UDP, which
    // this does not touch). Older kernels cannot do it.
    let handled_net = if !policy.network && abi >= 4 { NET_BIND_TCP | NET_CONNECT_TCP } else { 0 };
    if abi < 9 {
        warnings.push("this kernel's Landlock cannot stop the game from connecting to other programs' sockets (the session bus and its keyring, the ssh agent, Discord's IPC); that needs Linux 6.19".to_owned());
    }
    if !policy.network && abi < 4 {
        warnings.push("this kernel's Landlock cannot block the network (it needs Linux 6.7), so the game keeps network access".to_owned());
    }
    let attr = RulesetAttr { handled_access_fs: handled, handled_access_net: handled_net };
    let attr_size = if abi >= 4 { std::mem::size_of::<RulesetAttr>() } else { std::mem::size_of::<u64>() };
    // SAFETY: `attr` is valid for `attr_size` bytes, which is the size this kernel's version of the structure has.
    let ruleset = unsafe { libc::syscall(SYS_LANDLOCK_CREATE_RULESET, &attr as *const RulesetAttr, attr_size, 0u32) };
    if ruleset < 0 {
        return Err(format!("could not create the Landlock rule set: {}", io::Error::last_os_error()));
    }
    // SAFETY: the system call returned a new descriptor that nothing else owns.
    let ruleset = unsafe { OwnedFd::from_raw_fd(ruleset as i32) };

    let mut grants = Vec::new();
    for (paths, writable) in [(&policy.read, false), (&policy.read_write, true)] {
        for path in paths {
            let Some((fd, is_dir)) = open_path(path) else {
                continue;
            };
            let rights = if writable { write_rights(handled, is_dir) } else { read_rights(is_dir) } & handled;
            grants.push(Grant { fd, rights });
        }
    }
    for grant in &grants {
        add_path_rule(ruleset.as_raw_fd(), grant.fd.as_raw_fd(), grant.rights)
            .map_err(|err| format!("could not add a Landlock rule: {err}"))?;
    }

    for (key, value) in &policy.env {
        command.env(key, value);
    }
    let ruleset_fd = ruleset.as_raw_fd();
    // The descriptors stay open (in this closure) until the command is dropped; all of them are close-on-exec, so the game
    // does not inherit them.
    let keep = (ruleset, grants);
    // SAFETY: the closure runs in the forked child before `exec` and only makes system calls on descriptors that were
    // prepared beforehand, with its own buffers on the stack: no allocation, no locks.
    unsafe {
        command.pre_exec(move || {
            let _keep = &keep;
            grant_own_process_folder(ruleset_fd, handled);
            if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 {
                return Err(io::Error::last_os_error());
            }
            if libc::syscall(SYS_LANDLOCK_RESTRICT_SELF, ruleset_fd, 0u32) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    Ok(Confinement { warnings })
}

/// Lets the process read its own `/proc/<pid>` (the Java runtime reads its memory map and limits there) and nobody else's:
/// other processes' command lines and environments are in `/proc` too. Programs the game starts later are other processes and do
/// not get this (their own `/proc/self` reads are refused). Runs in the child, so it takes no heap.
fn grant_own_process_folder(ruleset: i32, handled: u64) {
    let mut buffer = [0u8; 32];
    let prefix = b"/proc/";
    buffer[..prefix.len()].copy_from_slice(prefix);
    // SAFETY: `getpid` has no preconditions.
    let mut pid = unsafe { libc::getpid() } as u32;
    let mut digits = [0u8; 10];
    let mut count = 0;
    loop {
        digits[count] = b'0' + (pid % 10) as u8;
        count += 1;
        pid /= 10;
        if pid == 0 {
            break;
        }
    }
    let mut at = prefix.len();
    while count > 0 {
        count -= 1;
        buffer[at] = digits[count];
        at += 1;
    }
    // `buffer` is NUL-terminated: it was zeroed and the path is shorter than it.
    // SAFETY: the buffer holds a NUL-terminated path.
    let fd = unsafe { libc::open(buffer.as_ptr().cast(), libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC) };
    if fd >= 0 {
        let _ = add_path_rule(ruleset, fd, (EXECUTE | READ_FILE | READ_DIR | WRITE_FILE) & handled);
        // SAFETY: `fd` was opened above and is not used again.
        unsafe { libc::close(fd) };
    }
}
