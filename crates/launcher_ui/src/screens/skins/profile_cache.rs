use vertex_i18n::tr;
use super::*;

/// Fetches the latest Minecraft profile and persists it back into the cached account
/// snapshot for the active profile.
///
/// `profile_id` should match the active Minecraft profile identifier. `access_token`
/// must be a valid token accepted by the auth backend.
///
/// Returns a user-facing error string on network or cache failures.
pub(super) fn fetch_and_cache_profile(
    profile_id: String,
    access_token: &str,
    display_name: &str,
) -> Result<LoadedProfile, String> {
    tracing::info!(
        target: "vertexlauncher/skins",
        display_name,
        "Fetching latest skin profile."
    );
    let profile = auth::fetch_minecraft_profile(access_token)
        .map_err(|err| tr!("Failed to fetch latest profile: {err}", err = err).into_owned())?;
    tracing::info!(
        target: "vertexlauncher/skins",
        display_name,
        skins = profile.skins.len(),
        capes = profile.capes.len(),
        "Fetched latest skin profile."
    );
    update_cached_profile(profile_id.as_str(), &profile, display_name)?;
    Ok(LoadedProfile::from_profile(profile))
}

/// Held while the account cache is read, changed and written back.
static CACHE_UPDATE: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// Held while the announced-capes record is compared, updated and announced from.
static ANNOUNCE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Rewrites the cached Minecraft profile snapshot for one cached account if present, and congratulates the account
/// on any cape it did not have the last time capes were checked.
///
/// `profile_id` is matched case-insensitively against cached profile identifiers.
/// Returns `Ok(())` when no matching cache entry exists.
pub(super) fn update_cached_profile(
    profile_id: &str,
    profile: &MinecraftProfileState,
    display_name: &str,
) -> Result<(), String> {
    tracing::info!(
        target: "vertexlauncher/skins",
        display_name,
        "Updating cached account profile snapshot."
    );
    let previous = {
        let _one_at_a_time = CACHE_UPDATE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut cache =
            auth::load_cached_accounts().map_err(|err| tr!("Cache read failed: {err}", err = err).into_owned())?;
        let Some(account) = cache
            .accounts
            .iter_mut()
            .find(|account| account.minecraft_profile.id.eq_ignore_ascii_case(profile_id))
        else {
            tracing::info!(
                target: "vertexlauncher/skins",
                display_name,
                "No matching cached account found to update."
            );
            return Ok(());
        };
        let previous = std::mem::replace(&mut account.minecraft_profile, profile.clone());
        account.cached_at_unix_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        auth::save_cached_accounts(&cache).map_err(|err| tr!("Cache write failed: {err}", err = err).into_owned())?;
        previous
    };
    // Accounts with no cache entry never reach here: with nothing to compare against, every cape would look new.
    announce_new_capes(profile_id, display_name, &previous, profile);
    Ok(())
}

/// Congratulates the account on capes in `profile` that it has not been told about. For a profile that something
/// else (a token renewal) has just stored: that cache write already seeded the record, so the capes it brought in
/// are newer than it.
pub(super) fn announce_capes_of_stored_profile(profile: &MinecraftProfileState) {
    announce_new_capes(&profile.id, &profile.name, profile, profile);
}

/// The cape ids the account was last told about. A read failure counts as no record.
fn previously_announced(profile_id: &str) -> Option<Vec<String>> {
    auth::announced_cape_ids(profile_id).unwrap_or_else(|err| {
        tracing::warn!(target: "vertexlauncher/skins", error = %err, "Could not read the announced capes record.");
        None
    })
}

/// Names of the capes in `fetched` that the account was not known to have.
///
/// Known means the ids in `announced` (what the account was last told about). The account cache cannot be the
/// baseline once a record exists: token renewals and sign-ins rewrite it with the capes they fetched, so a cape gained
/// between two checks would already be in it. Without a record, `cached` is the baseline.
fn capes_gained(announced: Option<&[String]>, cached: &MinecraftProfileState, fetched: &MinecraftProfileState) -> Vec<String> {
    let is_known = |id: &str| match announced {
        Some(ids) => ids.iter().any(|known| known == id),
        None => cached.capes.iter().any(|known| known.id == id),
    };
    fetched
        .capes
        .iter()
        .filter(|cape| !is_known(&cape.id))
        .map(|cape| cape.alias.clone().unwrap_or_else(|| tr!("Unknown cape").into_owned()))
        .collect()
}

/// Works out which of `fetched`'s capes are new, records them all as announced, then congratulates the account on the
/// new ones. The record is written first so a cape is congratulated exactly once; if it cannot be written the
/// announcement is skipped, not repeated at every check.
fn announce_new_capes(profile_id: &str, display_name: &str, cached: &MinecraftProfileState, fetched: &MinecraftProfileState) {
    let _one_at_a_time = ANNOUNCE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let new_capes = capes_gained(previously_announced(profile_id).as_deref(), cached, fetched);
    let ids: Vec<String> = fetched.capes.iter().map(|cape| cape.id.clone()).collect();
    if let Err(err) = auth::set_announced_cape_ids(profile_id, &ids) {
        tracing::warn!(target: "vertexlauncher/skins", display_name, error = %err, "Could not record the announced capes.");
        return;
    }
    if !new_capes.is_empty() {
        congratulate(display_name, new_capes);
    }
}

/// The congratulation popup. Capes found by separate checks while one is still showing merge into it
/// ("...got three new capes: A, B, and C, Congrats!").
fn congratulate(display_name: &str, new_capes: Vec<String>) {
    let account_name = display_name.to_owned();
    crate::notification::NotificationBuilder::new(
        crate::notification::Severity::Info,
        "skins",
        String::new(),
    )
    .icon(crate::assets::CONFETTI_SVG)
    .stack(
        format!("new_capes:{account_name}"),
        new_capes,
        move |capes| new_capes_message(&account_name, capes).unwrap_or_default(),
    )
    .emit();
}

/// Congratulation text for the capes an account gained, worded for one, two, or many capes.
/// `None` when there is nothing new.
fn new_capes_message(account_name: &str, cape_names: &[String]) -> Option<String> {
    use crate::notification::natural_language::join_natural;
    if cape_names.is_empty() {
        return None;
    }
    Some(vertex_i18n::trn!(
        cape_names.len(),
        "Your account {account_name} got a new cape: {capes}, Congrats!",
        "Your account {account_name} got {amount} new capes: {capes}, Congrats!",
        account_name = account_name,
        amount = crate::notification::natural_language::count_word(cape_names.len()),
        capes = join_natural(cape_names)
    ))
}

#[cfg(test)]
mod tests {
    use super::{capes_gained, new_capes_message};
    use auth::{MinecraftCapeState, MinecraftProfileState};

    fn profile(cape_ids: &[&str]) -> MinecraftProfileState {
        MinecraftProfileState {
            id: "p".to_owned(),
            name: "Steve".to_owned(),
            skins: Vec::new(),
            capes: cape_ids
                .iter()
                .map(|id| MinecraftCapeState {
                    id: (*id).to_owned(),
                    state: "INACTIVE".to_owned(),
                    url: String::new(),
                    alias: Some(format!("Cape {id}")),
                    texture_png_base64: None,
                })
                .collect(),
        }
    }

    #[test]
    fn without_a_record_the_cache_is_the_baseline() {
        let gained = capes_gained(None, &profile(&["a"]), &profile(&["a", "b"]));
        assert_eq!(gained, vec!["Cape b".to_owned()]);
    }

    #[test]
    fn a_cape_already_in_the_cache_is_still_new_if_it_was_never_announced() {
        // A token renewal put "b" in the cache before the skin manager looked.
        let announced = vec!["a".to_owned()];
        let gained = capes_gained(Some(&announced), &profile(&["a", "b"]), &profile(&["a", "b"]));
        assert_eq!(gained, vec!["Cape b".to_owned()]);
    }

    #[test]
    fn announced_capes_are_not_announced_again() {
        let announced = vec!["a".to_owned(), "b".to_owned()];
        assert!(capes_gained(Some(&announced), &profile(&["a"]), &profile(&["a", "b"])).is_empty());
    }

    fn names(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn message_matches_the_number_of_new_capes() {
        assert_eq!(new_capes_message("Steve", &[]), None);
        assert_eq!(
            new_capes_message("Steve", &names(&["Migrator"])).as_deref(),
            Some("Your account Steve got a new cape: Migrator, Congrats!")
        );
        assert_eq!(
            new_capes_message("Steve", &names(&["Migrator", "Vanilla"])).as_deref(),
            Some("Your account Steve got two new capes: Migrator and Vanilla, Congrats!")
        );
        assert_eq!(
            new_capes_message("Steve", &names(&["Migrator", "Vanilla", "Mojang"])).as_deref(),
            Some(
                "Your account Steve got three new capes: Migrator, Vanilla, and Mojang, Congrats!"
            )
        );
    }
}
