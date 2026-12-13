//! The sandbox settings editor, shared by the launcher-wide settings and an instance's own settings.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use sandbox::{Capability, SandboxMode, SandboxSettings};
use vertex_i18n::tr;
use vertex_shell::sturdy::ui::Ui;

use super::super::kit::{ButtonKind, Kit, TextRole};

fn mode_label(mode: SandboxMode) -> String {
    match mode {
        SandboxMode::Standard => tr!("On").into_owned(),
        SandboxMode::Strict => tr!("On, without network").into_owned(),
        SandboxMode::Off => tr!("Off").into_owned(),
    }
}

fn capability_label(capability: Capability) -> String {
    match capability {
        Capability::Audio => tr!("Sound").into_owned(),
        Capability::Microphone => tr!("Microphone").into_owned(),
        Capability::Controllers => tr!("Game controllers").into_owned(),
        Capability::Vr => tr!("Virtual reality").into_owned(),
        Capability::RawDevices => tr!("Bluetooth and USB devices").into_owned(),
        Capability::Webcam => tr!("Camera").into_owned(),
    }
}

fn capability_info(capability: Capability) -> String {
    match capability {
        Capability::Audio => tr!("Lets the game play sound.").into_owned(),
        Capability::Microphone => tr!("Lets mods record from your microphone, for voice chat mods.").into_owned(),
        Capability::Controllers => tr!("Lets the game read gamepads and joysticks (Controllify). Keyboards and mice are not included.").into_owned(),
        Capability::Vr => tr!("Lets the game reach your VR runtime (SteamVR, Monado) and its settings, for Vivecraft. Only the runtime's own folders are opened, not the rest of Steam.").into_owned(),
        Capability::RawDevices => tr!("Lets the game talk to Bluetooth and USB devices directly, which some VR headsets and controllers need.").into_owned(),
        Capability::Webcam => tr!("Lets mods use your camera.").into_owned(),
    }
}

/// Draws the sandbox settings. `id` is a unique prefix for the controls. True when something changed.
pub fn editor(ui: &mut Ui<'_>, kit: &mut Kit, id: &str, settings: &mut SandboxSettings) -> bool {
    let mut changed = false;
    if let Some(mode) = kit.choice_setting(
        ui,
        &format!("{id}::mode"),
        &tr!("Game sandbox"),
        Some(&tr!("Runs the game, and every mod in it, with access only to its own folder, your graphics and the devices below. Your browsers, Discord, password managers, SSH keys and the launcher's own accounts stay out of reach of mods. The game still has your Minecraft login and the network, so this limits what a mod can read, not what it can send.")),
        settings.mode,
        &[SandboxMode::Standard, SandboxMode::Strict, SandboxMode::Off],
        mode_label,
    ) {
        settings.mode = mode;
        changed = true;
    }
    if settings.mode == SandboxMode::Off {
        kit.text(ui, TextRole::Muted, &tr!("Mods in this game can read and change everything your account can."));
        return changed;
    }
    for capability in Capability::ALL {
        // Sound is the basics of a game; everything else is opt-in and shown the same way.
        let mut on = settings.capabilities.contains(&capability);
        if kit.toggle_setting(
            ui,
            &format!("{id}::capability::{capability:?}"),
            &capability_label(capability),
            Some(&capability_info(capability)),
            &mut on,
        ) {
            if on {
                settings.capabilities.insert(capability);
            } else {
                settings.capabilities.remove(&capability);
            }
            changed = true;
        }
    }
    if cfg!(windows) && (settings.capabilities.contains(&Capability::Vr) || settings.capabilities.contains(&Capability::RawDevices)) {
        kit.text(
            ui,
            TextRole::Muted,
            &tr!("On Windows, VR and Bluetooth/USB devices cannot be given to a sandboxed game, so this instance will run without the sandbox."),
        );
    }
    let mut folders = settings
        .extra_folders
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join("; ");
    if kit.text_setting(
        ui,
        &format!("{id}::folders"),
        &tr!("Extra folders"),
        Some(&tr!("Folders besides the instance folder that mods may read and change, separated by semicolons: a shared schematics folder, for example. Only add folders you are sure about.")),
        &mut folders,
        &tr!("None"),
        false,
    ) {
        settings.extra_folders = folders
            .split(';')
            .map(str::trim)
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .collect();
        changed = true;
    }
    let mut read_folders = settings
        .extra_read_folders
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join("; ");
    if kit.text_setting(
        ui,
        &format!("{id}::read-folders"),
        &tr!("Extra read-only folders"),
        Some(&tr!("Folders mods may read but not change, separated by semicolons: a shared schematics or resources folder, for example.")),
        &mut read_folders,
        &tr!("None"),
        false,
    ) {
        settings.extra_read_folders = read_folders
            .split(';')
            .map(str::trim)
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .collect();
        changed = true;
    }
    if kit.toggle_setting(
        ui,
        &format!("{id}::fallback"),
        &tr!("Run without the sandbox when this system cannot sandbox"),
        Some(&tr!("On Linux the sandbox needs kernel 5.13 or newer with Landlock enabled. When it is missing, the game does not start unless this is on.")),
        &mut settings.allow_unsandboxed_fallback,
    ) {
        changed = true;
    }
    changed
}

/// The mods folder is looked at again only this often, not every frame.
const SUGGESTION_REFRESH: Duration = Duration::from_secs(3);

static SUGGESTIONS: Mutex<Option<(PathBuf, Instant, BTreeSet<Capability>)>> = Mutex::new(None);

fn suggestions(instance_root: &Path) -> BTreeSet<Capability> {
    let Ok(mut cache) = SUGGESTIONS.lock() else {
        return BTreeSet::new();
    };
    if let Some((root, at, found)) = cache.as_ref()
        && root == instance_root
        && at.elapsed() < SUGGESTION_REFRESH
    {
        return found.clone();
    }
    let found = sandbox::suggested_capabilities(instance_root);
    *cache = Some((instance_root.to_path_buf(), Instant::now(), found.clone()));
    found
}

/// A hint under an instance's sandbox settings when its mods look like they need something the sandbox does not give them yet
/// (VR for Vivecraft, the microphone for voice chat). `effective` is what the instance runs with now. Returns the capabilities
/// the user chose to add, if they pressed the button.
pub fn suggestion_hint(
    ui: &mut Ui<'_>,
    kit: &mut Kit,
    id: &str,
    instance_root: &Path,
    effective: &SandboxSettings,
) -> Option<BTreeSet<Capability>> {
    if !effective.mode.enabled() {
        return None;
    }
    let missing: BTreeSet<Capability> =
        suggestions(instance_root).into_iter().filter(|capability| !effective.capabilities.contains(capability)).collect();
    if missing.is_empty() {
        return None;
    }
    let names = missing.iter().map(|capability| capability_label(*capability)).collect::<Vec<_>>().join(", ");
    kit.text(
        ui,
        TextRole::Muted,
        &tr!("The mods in this instance look like they need: {names}. Without it they may not work. Only turn this on for mods you trust.", names = names),
    );
    kit.button(ui, &format!("{id}::enable-suggested"), &tr!("Enable for this instance"), ButtonKind::Neutral, true).then_some(missing)
}

static BLOCKED: Mutex<Option<(PathBuf, Vec<sandbox::Denial>)>> = Mutex::new(None);

/// "Check for blocked access": reads the instance's logs for paths the sandbox refused and lists them with a button to allow each
/// (read, or read and write). Other programs' credentials are listed as protected and have no button. Returns the folder to add
/// and whether it may be written, when the user pressed a button.
pub fn blocked_access(
    ui: &mut Ui<'_>,
    kit: &mut Kit,
    id: &str,
    instance_root: &Path,
) -> Option<(PathBuf, bool)> {
    let mut chosen = None;
    kit.text(ui, TextRole::Muted, &tr!("If a mod does not work, it may have been blocked from a folder. Check the last run's logs for blocked access."));
    if kit.button(ui, &format!("{id}::check-blocked"), &tr!("Check for blocked access"), ButtonKind::Neutral, true) {
        let found = sandbox::scan_instance_logs(instance_root);
        if let Ok(mut blocked) = BLOCKED.lock() {
            *blocked = Some((instance_root.to_path_buf(), found));
        }
    }
    let shown = BLOCKED.lock().ok().and_then(|blocked| blocked.clone());
    let Some((root, denials)) = shown else {
        return None;
    };
    if root != instance_root {
        return None;
    }
    if denials.is_empty() {
        kit.text(ui, TextRole::Muted, &tr!("Nothing was blocked in the last run."));
        return None;
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
    for (index, denial) in denials.iter().take(8).enumerate() {
        let path = denial.path.display().to_string();
        if sandbox::is_protected(&denial.path, home.as_deref()) {
            kit.text(ui, TextRole::Muted, &tr!("Blocked, and kept blocked on purpose (another program's private data): {path}", path = path));
            continue;
        }
        let folder = sandbox::folder_to_allow(&denial.path);
        kit.text(
            ui,
            TextRole::Body,
            &if denial.write {
                tr!("A mod was blocked from changing {path}", path = path).into_owned()
            } else {
                tr!("A mod was blocked from reading {path}", path = path).into_owned()
            },
        );
        if kit.button(ui, &format!("{id}::allow-read-{index}"), &tr!("Allow reading {folder}", folder = folder.display().to_string()), ButtonKind::Neutral, true) {
            chosen = Some((folder.clone(), false));
        }
        if denial.write
            && kit.button(ui, &format!("{id}::allow-write-{index}"), &tr!("Allow reading and changing {folder}", folder = folder.display().to_string()), ButtonKind::Neutral, true)
        {
            chosen = Some((folder, true));
        }
    }
    chosen
}

static SELF_TEST: Mutex<Option<Vec<sandbox::Check>>> = Mutex::new(None);

/// "Test the sandbox": runs the sandbox's self-test in a scratch folder and lists what passed and what did not.
pub fn self_test_panel(ui: &mut Ui<'_>, kit: &mut Kit, id: &str, settings: &SandboxSettings) {
    if !settings.mode.enabled() {
        return;
    }
    if kit.button(ui, &format!("{id}::self-test"), &tr!("Test the sandbox"), ButtonKind::Neutral, true) {
        let scratch = app_paths::cache_root().join("sandbox-self-test");
        let _ = std::fs::create_dir_all(&scratch);
        let results = sandbox::self_test(&scratch, settings);
        if let Ok(mut slot) = SELF_TEST.lock() {
            *slot = Some(results);
        }
    }
    let results = SELF_TEST.lock().ok().and_then(|slot| slot.clone());
    match results {
        Some(results) if results.is_empty() => {
            kit.text(ui, TextRole::Muted, &tr!("The sandbox test is not available on this system yet."));
        }
        Some(results) => {
            for check in results {
                let mark = if check.ok { tr!("Passed") } else { tr!("Failed") };
                kit.text(ui, if check.ok { TextRole::Muted } else { TextRole::Body }, &format!("{mark}: {} ({})", check.name, check.detail));
            }
        }
        None => {}
    }
}
