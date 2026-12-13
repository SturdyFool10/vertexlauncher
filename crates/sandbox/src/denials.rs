//! Finds what the sandbox blocked, from the game's own logs, so the user can allow it in one click instead of guessing why a mod
//! failed. Java reports a blocked file as an exception that names the path; the sandbox itself says nothing.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::catalog::sensitive_paths;

/// A path the game was refused, and whether it was for writing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Denial {
    pub path: PathBuf,
    /// The log suggests the game wanted to change it, not only read it.
    pub write: bool,
    /// How many times it was reported.
    pub count: usize,
}

/// Reasons a line reports a refusal, as Java and the system word them.
const MARKERS: &[&str] = &["AccessDeniedException", "(Permission denied)", "Permission denied", "(Access is denied)", "Access is denied"];
/// Words, in the lines around a refusal, that say it was a write.
const WRITE_HINTS: &[&str] = &["FileOutputStream", "newOutputStream", "createFile", "createDirectory", "createDirectories", "Files.write", "writeString", "mkdir", "RandomAccessFile", "FileWriter", "Files.delete", "renameTo", "Files.move", "Files.copy"];

/// The paths the game was refused in `log`, most reported first.
pub fn parse_denials(log: &str) -> Vec<Denial> {
    let lines: Vec<&str> = log.lines().collect();
    let mut found: BTreeMap<PathBuf, (bool, usize)> = BTreeMap::new();
    for (at, line) in lines.iter().enumerate() {
        if !MARKERS.iter().any(|marker| line.contains(marker)) {
            continue;
        }
        let Some(path) = path_in_line(line) else {
            continue;
        };
        // The stack trace under the line says what was attempted: only its own frames count, not whatever comes after them.
        let frames = lines[at + 1..].iter().take_while(|next| next.trim_start().starts_with("at ")).take(16);
        let around = std::iter::once(line).chain(frames).any(|next| WRITE_HINTS.iter().any(|hint| next.contains(hint)));
        let entry = found.entry(path).or_insert((false, 0));
        entry.0 |= around;
        entry.1 += 1;
    }
    let mut out: Vec<Denial> = found.into_iter().map(|(path, (write, count))| Denial { path, write, count }).collect();
    out.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.path.cmp(&b.path)));
    out
}

/// The absolute path a refusal line names: `...AccessDeniedException: /a/b`, `.../a/b (Permission denied)`,
/// `cat: /a/b: Permission denied`, or a Windows `C:\a\b (Access is denied)`.
fn path_in_line(line: &str) -> Option<PathBuf> {
    let mut start = None;
    for (index, ch) in line.char_indices() {
        let unix = ch == '/' && line[..index].chars().next_back().is_none_or(|before| before.is_whitespace() || before == ':' || before == '\'' || before == '"' || before == '(');
        let windows = ch.is_ascii_alphabetic() && line[index + ch.len_utf8()..].starts_with(":\\") && line[..index].chars().next_back().is_none_or(|before| before.is_whitespace() || before == ':' || before == '\'' || before == '"' || before == '(');
        if unix || windows {
            start = Some(index);
            break;
        }
    }
    let rest = &line[start?..];
    let end = [" (Permission denied)", " (Access is denied)", ": Permission denied", ": Access is denied", "' ", "\" ", ": Operation not permitted"]
        .iter()
        .filter_map(|stop| rest.find(stop))
        .min()
        .unwrap_or(rest.len());
    let path = rest[..end].trim().trim_matches(|c| c == '\'' || c == '"');
    (path.len() > 1).then(|| PathBuf::from(path))
}

/// The folder worth allowing for a refused path: the folder holding it when it is a file, the path itself when it is a folder.
pub fn folder_to_allow(path: &Path) -> PathBuf {
    if path.is_dir() {
        return path.to_path_buf();
    }
    match path.parent() {
        Some(parent) if parent.components().count() > 1 => parent.to_path_buf(),
        _ => path.to_path_buf(),
    }
}

/// Whether `path` is somewhere the sandbox must keep closed (another program's credentials): the launcher never offers to allow
/// these.
pub fn is_protected(path: &Path, home: Option<&Path>) -> bool {
    let Some(home) = home else {
        return false;
    };
    sensitive_paths(home).iter().any(|sensitive| {
        let text = sensitive.display().to_string();
        match text.strip_suffix('*') {
            Some(prefix) => path.display().to_string().starts_with(prefix),
            None => path.starts_with(sensitive),
        }
    })
}

/// Whether `log` shows the game being refused a network connection by the sandbox: the system answers "permission denied" to a
/// connect, which is not what a network that is merely down says.
pub fn network_refused(log: &str) -> bool {
    log.lines().any(|line| {
        (line.contains("SocketException") || line.contains("ConnectException") || line.contains("UnknownHostException"))
            && line.contains("Permission denied")
    })
}

/// The newest file in `dir` whose name starts with `prefix`, if any.
fn newest(dir: &Path, prefix: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(prefix))
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .max_by_key(|(modified, _)| *modified)
        .map(|(_, path)| path)
}

/// What the sandbox refused during an instance's latest run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scan {
    pub denials: Vec<Denial>,
    pub network_refused: bool,
}

/// Reads the logs of the instance's latest run (the game's `latest.log`, the launcher's launch log, the newest crash report) and
/// returns what the sandbox refused, minus anything inside the instance itself. A crash report older than `crash_max_age` is from
/// an earlier run and is skipped.
pub fn scan_instance(instance_root: &Path, crash_max_age: Option<std::time::Duration>) -> Scan {
    const LIMIT: u64 = 4 * 1024 * 1024;
    let logs = instance_root.join("logs");
    let crash = newest(&instance_root.join("crash-reports"), "crash-").filter(|path| {
        crash_max_age.is_none_or(|max| {
            path.metadata().and_then(|meta| meta.modified()).ok().and_then(|modified| modified.elapsed().ok()).is_some_and(|age| age <= max)
        })
    });
    let candidates = [Some(logs.join("latest.log")), newest(&logs, "launch_"), crash];
    let mut text = String::new();
    for path in candidates.into_iter().flatten() {
        let Ok(mut file) = std::fs::File::open(&path) else {
            continue;
        };
        let length = file.metadata().map(|meta| meta.len()).unwrap_or(0);
        if length > LIMIT {
            // The end of a long log is the latest run.
            let _ = std::io::Seek::seek(&mut file, std::io::SeekFrom::Start(length - LIMIT));
        }
        let mut bytes = Vec::new();
        let _ = std::io::Read::read_to_end(&mut file, &mut bytes);
        text.push_str(&String::from_utf8_lossy(&bytes));
        text.push('\n');
    }
    Scan {
        denials: parse_denials(&text).into_iter().filter(|denial| !denial.path.starts_with(instance_root)).collect(),
        network_refused: network_refused(&text),
    }
}

/// The paths refused in the latest run, for the settings dialog's "check for blocked access".
pub fn scan_instance_logs(instance_root: &Path) -> Vec<Denial> {
    scan_instance(instance_root, None).denials
}

#[cfg(test)]
mod tests {
    use super::*;

    const JAVA_LOG: &str = "\
[12:00:01] [Render thread/ERROR]: Failed to read schematic
java.nio.file.AccessDeniedException: /home/u/Documents/schematics/house.litematic
\tat java.base/sun.nio.fs.UnixException.translateToIOException(UnixException.java:90)
\tat java.base/java.nio.file.Files.newByteChannel(Files.java:380)
[12:00:02] [Render thread/ERROR]: Could not save
java.io.FileNotFoundException: /home/u/Pictures/shot.png (Permission denied)
\tat java.base/java.io.FileOutputStream.open0(Native Method)
java.nio.file.AccessDeniedException: /home/u/Documents/schematics/house.litematic
";

    #[test]
    fn blocked_paths_are_found_with_counts_and_write_hints() {
        let denials = parse_denials(JAVA_LOG);
        assert_eq!(denials.len(), 2);
        assert_eq!(denials[0].path, PathBuf::from("/home/u/Documents/schematics/house.litematic"));
        assert_eq!(denials[0].count, 2);
        assert!(!denials[0].write);
        assert_eq!(denials[1].path, PathBuf::from("/home/u/Pictures/shot.png"));
        assert!(denials[1].write, "FileOutputStream follows the refusal");
    }

    #[test]
    fn shell_and_windows_wording_is_understood() {
        let denials = parse_denials("cat: /data/x/file: Permission denied\njava.io.FileNotFoundException: C:\\Users\\u\\Videos\\clip.mp4 (Access is denied)\n");
        let paths: Vec<_> = denials.iter().map(|d| d.path.display().to_string()).collect();
        assert!(paths.contains(&"/data/x/file".to_owned()), "{paths:?}");
        assert!(paths.contains(&"C:\\Users\\u\\Videos\\clip.mp4".to_owned()), "{paths:?}");
    }

    #[test]
    fn lines_without_a_refusal_or_a_path_are_ignored() {
        assert!(parse_denials("Permission denied\nloaded 12 mods\n").is_empty());
    }

    #[test]
    fn the_folder_to_allow_is_the_one_holding_the_file() {
        assert_eq!(folder_to_allow(Path::new("/home/u/Documents/schematics/house.litematic")), PathBuf::from("/home/u/Documents/schematics"));
    }

    #[test]
    fn other_programs_secrets_are_never_offered() {
        let home = Path::new("/home/u");
        assert!(is_protected(Path::new("/home/u/.config/discord/Local Storage/x"), Some(home)));
        assert!(is_protected(Path::new("/home/u/.ssh/id_ed25519"), Some(home)));
        assert!(!is_protected(Path::new("/home/u/Documents/schematics"), Some(home)));
    }

    #[test]
    fn a_scan_reads_the_latest_run_and_notices_a_refused_network() {
        let root = std::env::temp_dir().join(format!("sandbox-scan-{}", std::process::id()));
        std::fs::create_dir_all(root.join("logs")).unwrap();
        std::fs::write(
            root.join("logs/latest.log"),
            "java.net.SocketException: Permission denied\njava.nio.file.AccessDeniedException: /home/u/Documents/a.txt\n",
        )
        .unwrap();
        let scan = scan_instance(&root, Some(std::time::Duration::from_secs(300)));
        std::fs::remove_dir_all(&root).unwrap();
        assert!(scan.network_refused);
        assert_eq!(scan.denials.len(), 1);
        assert_eq!(scan.denials[0].path, PathBuf::from("/home/u/Documents/a.txt"));
    }
}
