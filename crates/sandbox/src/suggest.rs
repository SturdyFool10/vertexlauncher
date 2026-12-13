use std::collections::BTreeSet;
use std::path::Path;

use crate::capability::Capability;

/// Capabilities that the mods in `<instance>/mods` probably need, judged from their file names. Only a suggestion, shown to the
/// user, never granted on its own: a file can be named anything, and a malicious mod must not be able to ask for access by
/// calling itself "vivecraft".
pub fn suggested_capabilities(instance_root: &Path) -> BTreeSet<Capability> {
    let Ok(entries) = std::fs::read_dir(instance_root.join("mods")) else {
        return BTreeSet::new();
    };
    suggested_for_names(entries.filter_map(Result::ok).filter_map(|entry| entry.file_name().into_string().ok()))
}

pub(crate) fn suggested_for_names(names: impl IntoIterator<Item = String>) -> BTreeSet<Capability> {
    let mut suggested = BTreeSet::new();
    for name in names {
        let name = name.to_lowercase();
        if !name.ends_with(".jar") && !name.ends_with(".jar.disabled") {
            continue;
        }
        if name.contains("vivecraft") {
            suggested.insert(Capability::Vr);
        }
        if name.contains("controllify") || name.contains("midnightcontrols") || name.contains("controlify") {
            suggested.insert(Capability::Controllers);
        }
        if name.contains("voicechat") || name.contains("voice-chat") || name.contains("plasmovoice") || name.contains("simple-voice") {
            suggested.insert(Capability::Microphone);
        }
    }
    suggested
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn well_known_mods_suggest_what_they_need() {
        let names = ["vivecraft-1.21.1-1.2.jar", "controllify-neoforge-2.0.jar", "voicechat-fabric-1.21-2.5.jar", "sodium.jar", "notes.txt"]
            .map(str::to_owned);
        let suggested = suggested_for_names(names);
        assert_eq!(suggested, [Capability::Vr, Capability::Controllers, Capability::Microphone].into_iter().collect());
    }

    #[test]
    fn unrelated_mods_suggest_nothing() {
        assert!(suggested_for_names(["sodium.jar".to_owned(), "lithium.jar".to_owned()]).is_empty());
    }
}
