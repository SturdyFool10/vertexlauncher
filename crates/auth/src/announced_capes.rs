//! Which capes each account has already been told about.
//!
//! The account cache is rewritten by every token renewal and sign-in, and each of those stores the profile it just
//! fetched, capes included. A cape gained in between would then already be "known" by the time the skin manager
//! looks, and its congratulation would never show. This record is only written when the skin manager has compared
//! and announced, so it answers "new since the skin manager last checked" no matter who else refreshed the cache.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::cache::account_cache_path;
use crate::error::AuthError;
use crate::types::MinecraftProfileState;

const FILENAME: &str = "announced_capes.json";

/// Cape ids per account, keyed by the lowercased profile id.
type Record = BTreeMap<String, Vec<String>>;

fn record_path() -> PathBuf {
    account_cache_path().with_file_name(FILENAME)
}

fn key(profile_id: &str) -> String {
    profile_id.to_ascii_lowercase()
}

/// The cape ids the skin manager last saw for this account, or `None` if it never recorded any.
pub fn announced_cape_ids(profile_id: &str) -> Result<Option<Vec<String>>, AuthError> {
    Ok(read_record(&record_path())?.remove(&key(profile_id)))
}

/// Records the capes this account has now been told about.
pub fn set_announced_cape_ids(profile_id: &str, cape_ids: &[String]) -> Result<(), AuthError> {
    let path = record_path();
    let mut record = read_record(&path)?;
    record.insert(key(profile_id), cape_ids.to_vec());
    write_record(&path, &record)
}

/// Records the capes of every profile that has no record yet, and leaves existing records alone.
///
/// Called with the accounts as they were before they are overwritten (the cache write does it itself; a sign-in
/// that is saved later does it through this), so a cape the overwrite brings in is still newer than the record and
/// gets announced at the next check.
pub fn seed_announced_capes(profiles: &[MinecraftProfileState]) -> Result<(), AuthError> {
    let path = record_path();
    let mut record = read_record(&path)?;
    if !add_missing(&mut record, profiles) {
        return Ok(());
    }
    write_record(&path, &record)
}

/// Adds the profiles that are not in `record`; true if anything was added.
fn add_missing(record: &mut Record, profiles: &[MinecraftProfileState]) -> bool {
    let mut added = false;
    for profile in profiles {
        record.entry(key(&profile.id)).or_insert_with(|| {
            added = true;
            profile.capes.iter().map(|cape| cape.id.clone()).collect()
        });
    }
    added
}

/// A missing file is an empty record. An unreadable one is too: it only means capes are compared against the
/// account cache instead, as they were before this record existed.
fn read_record(path: &Path) -> Result<Record, AuthError> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Record::new()),
        Err(err) => return Err(err.into()),
    };
    Ok(serde_json::from_str(&contents).unwrap_or_else(|err| {
        tracing::warn!(target: "vertexlauncher/auth/capes", path = %path.display(), error = %err, "ignoring unreadable announced-capes record");
        Record::new()
    }))
}

/// Written beside the target and renamed over it, so a crash never leaves half a file.
fn write_record(path: &Path, record: &Record) -> Result<(), AuthError> {
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let staging = path.with_extension("json.tmp");
    fs::write(&staging, serde_json::to_string(record)?)?;
    fs::rename(&staging, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vertex-announced-capes-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join(FILENAME)
    }

    #[test]
    fn missing_file_is_an_empty_record() {
        assert!(read_record(&scratch("missing")).unwrap().is_empty());
    }

    #[test]
    fn written_ids_read_back_per_account() {
        let path = scratch("roundtrip");
        let mut record = Record::new();
        record.insert(key("ABC"), vec!["cape-1".to_owned()]);
        write_record(&path, &record).unwrap();
        let read = read_record(&path).unwrap();
        assert_eq!(read.get(&key("abc")), Some(&vec!["cape-1".to_owned()]));
        assert_eq!(read.get(&key("other")), None);
    }

    #[test]
    fn seeding_only_fills_accounts_without_a_record() {
        let profile = |id: &str, capes: &[&str]| MinecraftProfileState {
            id: id.to_owned(),
            name: String::new(),
            skins: Vec::new(),
            capes: capes
                .iter()
                .map(|cape| crate::types::MinecraftCapeState {
                    id: (*cape).to_owned(),
                    state: String::new(),
                    url: String::new(),
                    alias: None,
                    texture_png_base64: None,
                })
                .collect(),
        };
        let mut record = Record::new();
        record.insert(key("known"), vec!["announced".to_owned()]);
        let added = add_missing(&mut record, &[profile("Known", &["a", "b"]), profile("New", &["c"])]);
        assert!(added);
        assert_eq!(record.get(&key("known")), Some(&vec!["announced".to_owned()]));
        assert_eq!(record.get(&key("new")), Some(&vec!["c".to_owned()]));
        assert!(!add_missing(&mut record, &[profile("new", &["d"])]));
    }

    #[test]
    fn garbage_is_treated_as_empty() {
        let path = scratch("garbage");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "not json").unwrap();
        assert!(read_record(&path).unwrap().is_empty());
    }
}
