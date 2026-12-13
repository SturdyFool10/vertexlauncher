//! The Windows backend: the game runs in an AppContainer, the same isolation Windows gives store apps. A container starts with
//! access to nothing of the user's (no files, no registry of theirs, no other program's windows' contents); the policy grants it
//! the instance folder, the Java runtime and the other folders it lists, by adding the container's identity to those folders'
//! access lists, and the network through the container's capabilities.
//!
//! EXPERIMENTAL: written against the documented API and compile-checked, but not yet run on a Windows machine. It is off unless
//! `VERTEX_SANDBOX_WINDOWS=1` is set, and a launch that asks for VR or raw devices does not use it (VR runtimes talk to the
//! headset through channels a container blocks). See the sandbox section of the launcher's documentation.

use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::ExitStatusExt;
use std::path::Path;
use std::process::{Command, ExitStatus};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{
    CloseHandle, HANDLE, HANDLE_FLAG_INHERIT, LocalFree, SetHandleInformation, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSidToSidW, EXPLICIT_ACCESS_W, GRANT_ACCESS, GetNamedSecurityInfoW, SE_FILE_OBJECT, SetEntriesInAclW,
    SetNamedSecurityInfoW, TRUSTEE_IS_SID, TRUSTEE_IS_UNKNOWN, TRUSTEE_W,
};
use windows_sys::Win32::Security::Isolation::{CreateAppContainerProfile, DeriveAppContainerSidFromAppContainerName};
use windows_sys::Win32::Security::{
    ACL, DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_CAPABILITIES, SID_AND_ATTRIBUTES,
    SUB_CONTAINERS_AND_OBJECTS_INHERIT,
};
use windows_sys::Win32::Storage::FileSystem::{DELETE, FILE_GENERIC_EXECUTE, FILE_GENERIC_READ, FILE_GENERIC_WRITE};
use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW, TerminateJobObject};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DeleteProcThreadAttributeList,
    EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, PROCESS_INFORMATION, ResumeThread,
    STARTF_USESTDHANDLES, STARTUPINFOEXW, UpdateProcThreadAttribute, WaitForSingleObject,
};

use crate::capability::Capability;
use crate::confine::Confinement;
use crate::policy::SandboxPolicy;

const CONTAINER_NAME: &str = "VertexLauncher.Game";
/// `HRESULT_FROM_WIN32(ERROR_ALREADY_EXISTS)`.
const ALREADY_EXISTS: i32 = 0x800700B7_u32 as i32;
const SE_GROUP_ENABLED: u32 = 0x0000_0004;
/// Capability SIDs: outgoing internet, and servers and clients on the home and work networks (LAN worlds).
const CAPABILITY_INTERNET_CLIENT: &str = "S-1-15-3-1";
const CAPABILITY_PRIVATE_NETWORK: &str = "S-1-15-3-3";

/// Whether the experimental backend was asked for.
pub(crate) fn enabled() -> bool {
    std::env::var("VERTEX_SANDBOX_WINDOWS").is_ok_and(|value| value == "1")
}

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

fn hresult(code: i32, what: &str) -> Result<(), String> {
    if code >= 0 { Ok(()) } else { Err(format!("{what} failed (HRESULT 0x{:08X})", code as u32)) }
}

/// A process running in the container, with a job object so stopping it stops what it started.
pub struct ContainerChild {
    process: HANDLE,
    job: HANDLE,
    pid: u32,
}

// SAFETY: the handles are owned by this value alone and the calls made on them are thread-safe.
unsafe impl Send for ContainerChild {}

impl ContainerChild {
    pub fn id(&self) -> u32 {
        self.pid
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        // SAFETY: `process` is a live process handle owned by `self`.
        match unsafe { WaitForSingleObject(self.process, 0) } {
            WAIT_OBJECT_0 => self.exit_status().map(Some),
            WAIT_TIMEOUT => Ok(None),
            _ => Err(io::Error::last_os_error()),
        }
    }

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        // SAFETY: as above.
        if unsafe { WaitForSingleObject(self.process, u32::MAX) } != WAIT_OBJECT_0 {
            return Err(io::Error::last_os_error());
        }
        self.exit_status()
    }

    pub fn kill(&mut self) -> io::Result<()> {
        // SAFETY: `job` is a live job object owned by `self`; this ends every process in it.
        if unsafe { TerminateJobObject(self.job, 1) } == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }

    fn exit_status(&self) -> io::Result<ExitStatus> {
        let mut code = 0u32;
        // SAFETY: `process` is a live handle and `code` a valid output.
        if unsafe { GetExitCodeProcess(self.process, &mut code) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(ExitStatus::from_raw(code))
    }
}

impl Drop for ContainerChild {
    fn drop(&mut self) {
        // The job is not set to kill on close: the game keeps running if the launcher exits, as it does without a sandbox.
        // SAFETY: both handles are owned by `self` and not used again.
        unsafe {
            CloseHandle(self.process);
            CloseHandle(self.job);
        }
    }
}

/// The container's identity (its SID), made on first use and found again afterwards.
fn container_sid() -> Result<PSID, String> {
    let name = wide(CONTAINER_NAME);
    let description = wide("Minecraft instances started by Vertex Launcher");
    let mut sid: PSID = null_mut();
    // SAFETY: all strings are NUL-terminated and `sid` is a valid output; no capabilities are attached to the profile itself
    // (they are given per process).
    let created = unsafe { CreateAppContainerProfile(name.as_ptr(), name.as_ptr(), description.as_ptr(), null(), 0, &mut sid) };
    if created == ALREADY_EXISTS {
        // SAFETY: as above.
        hresult(unsafe { DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &mut sid) }, "finding the container")?;
    } else {
        hresult(created, "creating the container")?;
    }
    Ok(sid)
}

/// Adds `sid` to the access list of `path` with `mask`, inherited by what is inside.
fn grant(path: &Path, sid: PSID, mask: u32) -> Result<(), String> {
    let path_w = wide(path);
    let mut old_acl: *mut ACL = null_mut();
    let mut descriptor: PSECURITY_DESCRIPTOR = null_mut();
    // SAFETY: valid NUL-terminated path and outputs; the descriptor is freed below.
    let status = unsafe {
        GetNamedSecurityInfoW(path_w.as_ptr(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, null_mut(), null_mut(), &mut old_acl, null_mut(), &mut descriptor)
    };
    if status != 0 {
        return Err(format!("reading the access list of {} failed (error {status})", path.display()));
    }
    let access = EXPLICIT_ACCESS_W {
        grfAccessPermissions: mask,
        grfAccessMode: GRANT_ACCESS,
        grfInheritance: SUB_CONTAINERS_AND_OBJECTS_INHERIT,
        Trustee: TRUSTEE_W {
            pMultipleTrustee: null_mut(),
            MultipleTrusteeOperation: 0,
            TrusteeForm: TRUSTEE_IS_SID,
            TrusteeType: TRUSTEE_IS_UNKNOWN,
            ptstrName: sid.cast(),
        },
    };
    let mut new_acl: *mut ACL = null_mut();
    // SAFETY: one valid entry, the old list from above, a valid output.
    let status = unsafe { SetEntriesInAclW(1, &access, old_acl, &mut new_acl) };
    let result = if status != 0 {
        Err(format!("building the access list of {} failed (error {status})", path.display()))
    } else {
        // SAFETY: valid path and list; the list is freed below.
        let set = unsafe { SetNamedSecurityInfoW(path_w.as_ptr() as *mut u16, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, null_mut(), null_mut(), new_acl, null_mut()) };
        if set != 0 { Err(format!("granting access to {} failed (error {set})", path.display())) } else { Ok(()) }
    };
    // SAFETY: both were allocated by the calls above (or are null, which `LocalFree` accepts).
    unsafe {
        if !new_acl.is_null() {
            LocalFree(new_acl.cast());
        }
        if !descriptor.is_null() {
            LocalFree(descriptor);
        }
    }
    result
}

fn capability_sids(policy: &SandboxPolicy) -> Result<Vec<SID_AND_ATTRIBUTES>, String> {
    let mut names = Vec::new();
    if policy.network {
        names.push(CAPABILITY_INTERNET_CLIENT);
        names.push(CAPABILITY_PRIVATE_NETWORK);
    }
    names
        .into_iter()
        .map(|text| {
            let text_w = wide(text);
            let mut sid: PSID = null_mut();
            // SAFETY: valid NUL-terminated string and output; the SID lives for the rest of the process.
            if unsafe { ConvertStringSidToSidW(text_w.as_ptr(), &mut sid) } == 0 {
                return Err(format!("could not make the capability {text}: {}", io::Error::last_os_error()));
            }
            Ok(SID_AND_ATTRIBUTES { Sid: sid, Attributes: SE_GROUP_ENABLED })
        })
        .collect()
}

/// The quoting the C runtime's argument parser undoes.
fn quote(arg: &OsStr) -> Vec<u16> {
    let units: Vec<u16> = arg.encode_wide().collect();
    let plain = !units.is_empty() && !units.iter().any(|unit| [b' ', b'\t', b'\n', 0x0b, b'"'].contains(&(*unit as u8)) && *unit < 128);
    if plain {
        return units;
    }
    let mut out = vec![b'"' as u16];
    let mut backslashes = 0usize;
    for unit in units {
        if unit == b'\\' as u16 {
            backslashes += 1;
            continue;
        }
        if unit == b'"' as u16 {
            out.extend(std::iter::repeat(b'\\' as u16).take(backslashes * 2 + 1));
        } else {
            out.extend(std::iter::repeat(b'\\' as u16).take(backslashes));
        }
        backslashes = 0;
        out.push(unit);
    }
    out.extend(std::iter::repeat(b'\\' as u16).take(backslashes * 2));
    out.push(b'"' as u16);
    out
}

fn environment_block(command: &Command, policy: &SandboxPolicy) -> Vec<u16> {
    let mut vars: std::collections::BTreeMap<String, std::ffi::OsString> = std::env::vars_os()
        .filter_map(|(key, value)| key.into_string().ok().map(|key| (key.to_uppercase(), value)))
        .collect();
    let mut names: std::collections::BTreeMap<String, String> = std::env::vars_os()
        .filter_map(|(key, _)| key.into_string().ok().map(|key| (key.to_uppercase(), key)))
        .collect();
    for (key, value) in command.get_envs() {
        let Some(key) = key.to_str() else { continue };
        match value {
            Some(value) => {
                vars.insert(key.to_uppercase(), value.to_owned());
                names.insert(key.to_uppercase(), key.to_owned());
            }
            None => {
                vars.remove(&key.to_uppercase());
            }
        }
    }
    for (key, value) in &policy.env {
        vars.insert(key.to_uppercase(), value.into());
        names.insert(key.to_uppercase(), key.clone());
    }
    let mut block = Vec::new();
    for (upper, value) in vars {
        block.extend(names.get(&upper).map(|name| name.as_str()).unwrap_or(&upper).encode_utf16());
        block.push(b'=' as u16);
        block.extend(value.encode_wide());
        block.push(0);
    }
    block.push(0);
    block
}

/// Starts `command` in the container, with its output going to `log`. Grants the container access to the policy's folders first.
pub(crate) fn spawn(command: &Command, policy: &SandboxPolicy, log: &File) -> Result<(ContainerChild, Confinement), String> {
    let mut warnings = Vec::new();
    if policy.capabilities.contains(&Capability::Vr) || policy.capabilities.contains(&Capability::RawDevices) {
        return Err("VR and raw device access cannot be given to a Windows container (the headset runtimes use channels it blocks)".to_owned());
    }
    if policy.capabilities.contains(&Capability::Controllers) {
        warnings.push("controllers may not be detected inside the Windows container".to_owned());
    }
    let sid = container_sid()?;
    let read_mask = FILE_GENERIC_READ | FILE_GENERIC_EXECUTE;
    let write_mask = read_mask | FILE_GENERIC_WRITE | DELETE;
    for path in policy.read.iter().filter(|path| path.exists() && path.is_absolute()) {
        grant(path, sid, read_mask)?;
    }
    for path in policy.read_write.iter().filter(|path| path.exists() && path.is_absolute()) {
        grant(path, sid, write_mask)?;
    }

    let mut capabilities = capability_sids(policy)?;
    let mut security = SECURITY_CAPABILITIES {
        AppContainerSid: sid,
        Capabilities: if capabilities.is_empty() { null_mut() } else { capabilities.as_mut_ptr() },
        CapabilityCount: capabilities.len() as u32,
        Reserved: 0,
    };

    // The streams: the log for output and errors, the null device for input; only these handles are inherited.
    let nul = File::open("NUL").map_err(|err| format!("could not open NUL: {err}"))?;
    let out_handle = log.as_raw_handle() as HANDLE;
    let in_handle = nul.as_raw_handle() as HANDLE;
    for handle in [out_handle, in_handle] {
        // SAFETY: the handles are open files owned by the caller and by `nul`.
        if unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) } == 0 {
            return Err(format!("could not make a stream inheritable: {}", io::Error::last_os_error()));
        }
    }
    let mut inherited = [out_handle, in_handle];

    let mut size = 0usize;
    // SAFETY: the first call only asks for the size.
    unsafe { InitializeProcThreadAttributeList(null_mut(), 2, 0, &mut size) };
    let mut buffer = vec![0u8; size];
    let list = buffer.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST;
    // SAFETY: `list` has the size the first call asked for.
    if unsafe { InitializeProcThreadAttributeList(list, 2, 0, &mut size) } == 0 {
        return Err(format!("could not prepare the process attributes: {}", io::Error::last_os_error()));
    }
    // SAFETY: `security` and `inherited` outlive the process creation below.
    let attributes_ok = unsafe {
        UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize, (&mut security as *mut SECURITY_CAPABILITIES).cast(), size_of::<SECURITY_CAPABILITIES>(), null_mut(), null_mut()) != 0
            && UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize, inherited.as_mut_ptr().cast(), size_of_val(&inherited), null_mut(), null_mut()) != 0
    };
    if !attributes_ok {
        // SAFETY: initialised above.
        unsafe { DeleteProcThreadAttributeList(list) };
        return Err(format!("could not set the container attributes: {}", io::Error::last_os_error()));
    }

    let mut startup: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = in_handle;
    startup.StartupInfo.hStdOutput = out_handle;
    startup.StartupInfo.hStdError = out_handle;
    startup.lpAttributeList = list;

    let mut command_line: Vec<u16> = quote(command.get_program());
    for arg in command.get_args() {
        command_line.push(b' ' as u16);
        command_line.extend(quote(arg));
    }
    command_line.push(0);
    let environment = environment_block(command, policy);
    let current_dir = command.get_current_dir().map(wide);

    let mut info: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: every pointer is valid for the call; the process starts suspended so it joins the job before it runs.
    let created = unsafe {
        CreateProcessW(
            null(),
            command_line.as_mut_ptr(),
            null(),
            null(),
            1,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW,
            environment.as_ptr().cast(),
            current_dir.as_ref().map_or(null(), |dir| dir.as_ptr()),
            &startup.StartupInfo,
            &mut info,
        )
    };
    let error = io::Error::last_os_error();
    // SAFETY: initialised above and no longer needed.
    unsafe { DeleteProcThreadAttributeList(list) };
    if created == 0 {
        return Err(format!("could not start the game in the container: {error}"));
    }
    // SAFETY: a new job object; the process handle is live.
    let job = unsafe { CreateJobObjectW(null(), null()) };
    if job.is_null() || unsafe { AssignProcessToJobObject(job, info.hProcess) } == 0 {
        warnings.push("the game could not be put in a job object, so stopping it may leave helper processes running".to_owned());
    }
    // SAFETY: the main thread handle belongs to the process just created.
    unsafe {
        ResumeThread(info.hThread);
        CloseHandle(info.hThread);
    }
    Ok((ContainerChild { process: info.hProcess, job, pid: info.dwProcessId }, Confinement { warnings }))
}
