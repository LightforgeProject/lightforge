//! Starting World of Warcraft signed in: `lightforge-gamelogin.exe` runs in
//! the game's place, leaves its sign-in in the registry and starts it.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use lightforge_core::launch::DirectLaunch;
use lightforge_core::paths::Layout;
use lightforge_core::{clientlocale, ProductCode};
use lightforge_gamelogin::Request;
use tempfile::NamedTempFile;

use crate::site::GameAccount;
use crate::{Error, Result, Token};

const HELPER: &str = "lightforge-gamelogin.exe";
/// Points at a helper elsewhere, for running from the source tree.
const HELPER_VAR: &str = "LIGHTFORGE_GAMELOGIN";

/// Beside our own binary, or where a package keeps what is not for `PATH`.
pub fn helper() -> Result<PathBuf> {
    if let Some(named) = std::env::var_os(HELPER_VAR) {
        return Some(PathBuf::from(named)).filter(|path| path.is_file()).ok_or(Error::NoHelper);
    }
    let exe = std::env::current_exe().map_err(|_| Error::NoHelper)?;
    let dir = exe.parent().ok_or(Error::NoHelper)?;
    [dir.join(HELPER), dir.join("../lib/lightforge").join(HELPER)]
        .into_iter()
        .find(|path| path.is_file())
        .ok_or(Error::NoHelper)
}

/// The request on disk, deleted by the helper, or with this if it never ran.
#[must_use = "dropping it deletes the request before the game has read it"]
pub struct Handoff(#[allow(dead_code, reason = "held for its Drop")] NamedTempFile);

/// Turn `launch` into one that starts signed in as `account`. `token` must be
/// one for `WoW`, and is spent.
pub fn sign_in(
    launch: &mut DirectLaunch,
    helper: PathBuf,
    layout: &Layout,
    code: &ProductCode,
    account: &GameAccount,
    token: &Token,
) -> Result<Handoff> {
    let locale = clientlocale::get(&layout.wtf_dir(code).join("Config.wtf"));
    let request = Request {
        program: account.program.clone(),
        token: token.secret().to_owned(),
        settings: settings(account, locale.as_deref().unwrap_or("enUS")),
        exe: layout.windows_path(&launch.exe),
        // What the official client starts the game with.
        args: ["-launcherlogin", "-uid", code.as_str()]
            .map(str::to_owned)
            .into_iter()
            .chain(std::mem::take(&mut launch.args))
            .collect(),
    };
    // A tmpfs, so the token never reaches a disk.
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).ok_or(Error::NoRuntimeDir)?;
    let file = write(&dir, &request).map_err(Error::Request)?;
    launch.args = vec![layout.windows_path(file.path())];
    launch.exe = helper;
    Ok(Handoff(file))
}

/// Created with a random name, for the user alone (`tempfile`'s default).
fn write(dir: &Path, request: &Request) -> std::io::Result<NamedTempFile> {
    let mut file = tempfile::Builder::new().prefix("lightforge-login-").suffix(".json").tempfile_in(dir)?;
    let json = zeroize::Zeroizing::new(serde_json::to_vec(request)?);
    file.write_all(&json)?;
    Ok(file)
}

/// The values the official client leaves beside the token.
fn settings(account: &GameAccount, locale: &str) -> BTreeMap<String, String> {
    // Test realms are `XX` to the game.
    let region = match account.region.as_str() {
        "PTR" => "XX",
        region => region,
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    [
        ("REGION", region),
        ("GAME_ACCOUNT", &account.name),
        ("LOCALE", locale),
        ("LOCALE_AUDIO", locale),
        ("LAUNCH_64BIT", "false"),
        ("CONNECTION_STRING", ""),
        ("ACCOUNT_TS", &now.to_string()),
    ]
    .map(|(name, value)| (name.to_owned(), value.to_owned()))
    .into()
}

/// Whether the client started at `since` turned its token down and asked for
/// a web sign-in, from the log it writes beside `exe`.
pub fn was_refused(exe: &Path, since: SystemTime) -> bool {
    let log = exe.with_file_name("Logs").join("Connection.log");
    let fresh = std::fs::metadata(&log).and_then(|meta| meta.modified()).is_ok_and(|at| at >= since);
    fresh && std::fs::read(&log).is_ok_and(|text| String::from_utf8_lossy(&text).contains("external challenge received"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn account(region: &str) -> GameAccount {
        GameAccount {
            program: "WoW".into(),
            name: "WoW2".into(),
            region: region.into(),
            game: String::new(),
            status: String::new(),
        }
    }

    #[test]
    fn the_game_is_told_which_account_to_play_on() {
        let eu = settings(&account("EU"), "deDE");
        assert_eq!((eu["GAME_ACCOUNT"].as_str(), eu["REGION"].as_str(), eu["LOCALE"].as_str()), ("WoW2", "EU", "deDE"));
        assert_eq!(settings(&account("PTR"), "enUS")["REGION"], "XX");
    }

    #[test]
    fn the_request_is_private_and_goes_with_its_guard() {
        let dir = tempfile::tempdir().unwrap();
        let request = Request {
            program: "WoW".into(),
            token: "US-0123456789abcdef".into(),
            settings: BTreeMap::new(),
            exe: r"D:\_retail_\Wow.exe".into(),
            args: vec!["-uid".into(), "wow".into()],
        };
        let file = write(dir.path(), &request).unwrap();
        let path = file.path().to_path_buf();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        let read = Request::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!((read.exe, read.args), (request.exe, request.args));
        drop(file);
        assert!(!path.exists());
    }

    #[test]
    fn a_refusal_counts_only_in_a_log_from_this_launch() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("Wow.exe");
        let log = dir.path().join("Logs/Connection.log");
        std::fs::create_dir(log.parent().unwrap()).unwrap();
        std::fs::write(&log, "Battle.net external challenge received usedSSO=\"true\"").unwrap();
        let minute = std::time::Duration::from_secs(60);
        assert!(was_refused(&exe, SystemTime::now() - minute));
        assert!(!was_refused(&exe, SystemTime::now() + minute));
    }
}
