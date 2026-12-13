//! Builds the macOS Seatbelt profile for a policy. Plain text generation, so it is tested on every system; only the macOS
//! backend runs it.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::path::Path;

use crate::policy::SandboxPolicy;

/// A string literal for the profile language: quotes and backslashes escaped.
fn literal(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A regular expression matching exactly `text` as a prefix of a path.
fn prefix_regex(text: &str) -> String {
    let mut escaped = String::from("^");
    for ch in text.chars() {
        if ".+()[]{}^$|\\?*".contains(ch) {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    format!("#\"{}\"", escaped.replace('"', "\\\""))
}

fn subpath(path: &Path) -> String {
    format!("(subpath {})", literal(&path.display().to_string()))
}

/// The profile for `policy`. macOS has no allowlist for reading that works with its system frameworks, so this starts from
/// "allow", denies the places other programs keep secrets, denies writing anywhere the policy did not grant, and, in strict
/// mode, denies the network except this machine's own.
pub(crate) fn profile(policy: &SandboxPolicy) -> String {
    let mut out = String::from("(version 1)\n(allow default)\n");
    // Other programs' secrets: neither read nor written.
    for path in &policy.deny {
        let text = path.display().to_string();
        match text.strip_suffix('*') {
            Some(prefix) => out.push_str(&format!("(deny file-read* file-write* (regex {}))\n", prefix_regex(prefix))),
            None => out.push_str(&format!("(deny file-read* file-write* {})\n", subpath(path))),
        }
    }
    // Writing: only the granted folders, the per-user temporary folders the system frameworks use, and the few device nodes
    // every program writes to.
    out.push_str("(deny file-write*\n  (require-not\n    (require-any\n");
    for path in &policy.read_write {
        out.push_str(&format!("      {}\n", subpath(path)));
    }
    for fixed in ["/private/var/folders", "/private/tmp", "/dev/null", "/dev/dtracehelper", "/dev/tty", "/dev/zero"] {
        out.push_str(&format!("      (subpath {})\n", literal(fixed)));
    }
    out.push_str("      (regex #\"^/dev/ttys[0-9]+$\"))))\n");
    // A granted folder that sits inside a denied one (an instance kept under an old launcher's folder) is still usable: this
    // comes after the denials, and the last matching rule wins.
    for path in &policy.read_write {
        out.push_str(&format!("(allow file-read* file-write* {})\n", subpath(path)));
    }
    if !policy.network {
        out.push_str("(deny network*)\n");
        out.push_str("(allow network* (remote unix-socket))\n");
        out.push_str("(allow network* (local ip \"localhost:*\") (remote ip \"localhost:*\"))\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn policy() -> SandboxPolicy {
        SandboxPolicy {
            read_write: vec![PathBuf::from("/Users/u/Library/Application Support/vertex/instances/one")],
            deny: vec![
                PathBuf::from("/Users/u/Library/Application Support/discord"),
                PathBuf::from("/Users/u/.local/share/Steam/ssfn*"),
                PathBuf::from("/Users/u/odd\"name"),
            ],
            network: true,
            ..SandboxPolicy::default()
        }
    }

    #[test]
    fn secrets_are_denied_and_the_instance_is_allowed_back_after_them() {
        let text = profile(&policy());
        let deny = text.find("(deny file-read* file-write* (subpath \"/Users/u/Library/Application Support/discord\"))").expect("deny");
        let allow = text.find("(allow file-read* file-write* (subpath \"/Users/u/Library/Application Support/vertex/instances/one\"))").expect("allow");
        assert!(deny < allow, "the grant must come after the denials: the last matching rule wins");
        assert!(text.contains("(regex #\"^/Users/u/\\.local/share/Steam/ssfn\")"));
    }

    #[test]
    fn quotes_in_paths_are_escaped() {
        assert!(profile(&policy()).contains("(subpath \"/Users/u/odd\\\"name\")"));
    }

    #[test]
    fn writes_are_limited_to_the_granted_folders() {
        let text = profile(&policy());
        assert!(text.contains("(deny file-write*\n  (require-not"));
        assert!(text.contains("(subpath \"/Users/u/Library/Application Support/vertex/instances/one\")"));
    }

    #[test]
    fn the_network_is_denied_only_in_strict_mode() {
        assert!(!profile(&policy()).contains("(deny network*)"));
        let strict = SandboxPolicy { network: false, ..policy() };
        assert!(profile(&strict).contains("(deny network*)"));
    }
}
