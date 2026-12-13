//! Where other programs keep what a malicious mod would want: saved passwords, login tokens, keys. A platform whose sandbox
//! is an allowlist (Linux) never grants these, so the catalog is not what protects it, but it is how the tests check that the
//! allowlist leaves them out; on a platform whose sandbox is a deny list (macOS, Windows' fallback) it is what is denied.

use std::path::{Path, PathBuf};

/// Home-relative folders and files, on every system.
const HOME_RELATIVE: &[&str] = &[
    // Keys and credentials.
    ".ssh",
    ".gnupg",
    ".aws",
    ".azure",
    ".kube",
    ".docker",
    ".netrc",
    ".git-credentials",
    ".config/gcloud",
    ".config/gh",
    ".config/git",
    ".npmrc",
    ".cargo/credentials.toml",
    // Keyrings, wallets and password managers.
    ".local/share/keyrings",
    ".local/share/kwalletd",
    ".local/share/kwalletd5",
    ".password-store",
    ".config/KeePass",
    ".config/keepassxc",
    ".config/Bitwarden",
    ".config/1Password",
    ".config/Enpass",
    ".electrum",
    ".bitcoin",
    ".monero",
    ".ethereum",
    // Browsers.
    ".mozilla",
    ".librewolf",
    ".config/google-chrome",
    ".config/chromium",
    ".config/BraveSoftware",
    ".config/microsoft-edge",
    ".config/vivaldi",
    ".config/opera",
    ".config/zen",
    ".cache/mozilla",
    // Chat and voice clients.
    ".config/discord",
    ".config/discordcanary",
    ".config/discordptb",
    ".config/Vencord",
    ".config/vesktop",
    ".config/legcord",
    ".config/Slack",
    ".config/Signal",
    ".config/Element",
    ".config/teams-for-linux",
    ".local/share/TelegramDesktop",
    ".var/app/com.discordapp.Discord",
    ".var/app/dev.vencord.Vesktop",
    ".var/app/org.mozilla.firefox",
    ".var/app/com.google.Chrome",
    ".var/app/org.chromium.Chromium",
    ".var/app/org.signal.Signal",
    ".var/app/org.telegram.desktop",
    // Steam and other stores: login tokens and saved sessions.
    ".steam",
    ".local/share/Steam/config",
    ".local/share/Steam/ssfn*",
    ".config/heroic",
    ".config/Epic",
    // Other Minecraft launchers' accounts.
    ".minecraft",
    ".local/share/PrismLauncher",
    ".local/share/multimc",
    ".local/share/ModrinthApp",
    ".config/ModrinthApp",
    ".config/ATLauncher",
    ".local/share/gdlauncher_carbon",
    // macOS.
    "Library/Application Support/discord",
    "Library/Application Support/discordcanary",
    "Library/Application Support/Vencord",
    "Library/Application Support/Slack",
    "Library/Application Support/Signal",
    "Library/Application Support/Telegram Desktop",
    "Library/Application Support/Google/Chrome",
    "Library/Application Support/BraveSoftware",
    "Library/Application Support/Microsoft Edge",
    "Library/Application Support/Firefox",
    "Library/Application Support/Steam",
    "Library/Application Support/minecraft",
    "Library/Application Support/PrismLauncher",
    "Library/Application Support/1Password",
    "Library/Application Support/Bitwarden",
    "Library/Keychains",
    "Library/Safari",
    "Library/Cookies",
    "Library/Messages",
    "Library/Mail",
    // Windows (AppData is under the user's folder).
    "AppData/Roaming/discord",
    "AppData/Roaming/discordcanary",
    "AppData/Roaming/Vencord",
    "AppData/Roaming/Slack",
    "AppData/Roaming/Signal",
    "AppData/Roaming/Telegram Desktop",
    "AppData/Roaming/Mozilla",
    "AppData/Roaming/Opera Software",
    "AppData/Roaming/Bitwarden",
    "AppData/Roaming/KeePass",
    "AppData/Roaming/Microsoft/Credentials",
    "AppData/Roaming/Microsoft/Protect",
    "AppData/Roaming/.minecraft",
    "AppData/Roaming/PrismLauncher",
    "AppData/Local/Google/Chrome",
    "AppData/Local/BraveSoftware",
    "AppData/Local/Microsoft/Edge",
    "AppData/Local/Microsoft/Credentials",
    "AppData/Local/Mozilla",
    "AppData/Local/1Password",
    "AppData/Local/Steam",
    "AppData/Local/Programs/Signal",
];

/// The sensitive folders and files under `home`. Entries ending in `*` stand for a prefix (`ssfn*` is Steam's login files).
pub fn sensitive_paths(home: &Path) -> Vec<PathBuf> {
    HOME_RELATIVE.iter().map(|relative| home.join(relative)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalog_names_the_places_the_user_asked_to_protect() {
        let paths = sensitive_paths(Path::new("/home/u"));
        for wanted in [".ssh", ".config/discord", ".mozilla", ".config/google-chrome", ".local/share/keyrings"] {
            assert!(paths.contains(&Path::new("/home/u").join(wanted)), "missing {wanted}");
        }
    }
}
