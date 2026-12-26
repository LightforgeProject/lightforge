//! Starting a game signed in: `lightforge-gamelogin.exe` runs in
//! the game's place, leaves its sign-in in the registry and starts it.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use lightforge_core::launch::DirectLaunch;
use lightforge_core::paths::Layout;
use lightforge_core::product::WowAccount;
use lightforge_core::{clientlocale, fsutil, standalone, ProductCode};
use lightforge_gamelogin::Request;
use tempfile::NamedTempFile;

use crate::account::WOW;
use crate::site::GameAccount;
use crate::{Error, Result, Token};

const HELPER: &str = "lightforge-gamelogin.exe";

/// `None` in a build from source that was not given one; see `build.rs`.
#[cfg(gamelogin_built_in)]
const BUILT_IN: Option<&[u8]> = Some(include_bytes!(env!("LIGHTFORGE_GAMELOGIN_EXE")));
#[cfg(not(gamelogin_built_in))]
const BUILT_IN: Option<&[u8]> = None;

/// The helper as a file Wine can start: the one compiled in, written to
/// `data_dir`, or the one `make gamelogin` leaves beside our own binary.
///
/// Compiled in rather than packaged as a file: the in-place update up to
/// beta.15 takes only the two binaries out of a release.
pub fn helper(data_dir: &Path) -> Result<PathBuf> {
    if let Some(exe) = BUILT_IN {
        return written(exe, data_dir).map_err(Error::Helper);
    }
    std::env::current_exe()
        .ok()
        .map(|exe| exe.with_file_name(HELPER))
        .filter(|path| path.is_file())
        .ok_or(Error::NoHelper)
}

/// Only when it differs: a running game may still have the old one open.
fn written(exe: &[u8], data_dir: &Path) -> std::io::Result<PathBuf> {
    let path = data_dir.join(HELPER);
    if std::fs::read(&path).map_or(true, |old| old != exe) {
        fsutil::write_atomic(&path, exe)?;
    }
    Ok(path)
}

/// The request on disk, deleted by the helper, or with this if it never ran.
#[must_use = "dropping it deletes the request before the game has read it"]
pub struct Handoff(#[allow(dead_code, reason = "held for its Drop")] NamedTempFile);

/// Turn a World of Warcraft `launch` into one that starts signed in as `account`. `token` must be
/// from [`crate::wow_token`], and is spent.
pub fn sign_in(
    launch: &mut DirectLaunch,
    helper: PathBuf,
    layout: &Layout,
    code: &ProductCode,
    account: &WowAccount,
    token: &Token,
) -> Result<Handoff> {
    let locale = clientlocale::get(&layout.wtf_dir(code).join("Config.wtf"));
    let request = Request {
        program: WOW.to_owned(),
        token: token.secret().to_owned(),
        settings: settings(&account.region, &account.name, locale.as_deref().unwrap_or("enUS")),
        exe: layout.windows_path(&launch.exe),
        // What the official client starts the game with.
        args: ["-launcherlogin", "-uid", code.as_str()].map(str::to_owned).into(),
        is_starter: false,
    };
    hand_over(launch, helper, layout, request)
}

/// [`sign_in`] for any other game. `token` must be one for `account`'s program.
pub fn sign_in_other(
    launch: &mut DirectLaunch,
    helper: PathBuf,
    layout: &Layout,
    code: &ProductCode,
    account: &GameAccount,
    locale: &str,
    token: &Token,
) -> Result<Handoff> {
    let request = other_request(layout.windows_path(&launch.exe), code, account, locale, token);
    hand_over(launch, helper, layout, request)
}

fn other_request(exe: String, code: &ProductCode, account: &GameAccount, locale: &str, token: &Token) -> Request {
    let game = standalone::of(code);
    let own = game.map_or(&[][..], |game| game.arguments);
    let uid = game.map_or(code.as_str(), |game| game.uid);
    Request {
        program: account.program.clone(),
        token: token.secret().to_owned(),
        settings: settings(&account.region, &account.name, locale),
        exe,
        args: own.iter().chain(&["-uid", uid]).map(|&argument| argument.to_owned()).collect(),
        is_starter: game.is_some_and(standalone::Standalone::is_started_by_another),
    }
}

fn hand_over(launch: &mut DirectLaunch, helper: PathBuf, layout: &Layout, mut request: Request) -> Result<Handoff> {
    request.args.append(&mut launch.args);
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
fn settings(region: &str, account: &str, locale: &str) -> BTreeMap<String, String> {
    // Test realms are `XX` to the game.
    let region = match region {
        "PTR" => "XX",
        region => region,
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    [
        ("REGION", region),
        ("GAME_ACCOUNT", account),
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

    #[test]
    fn the_game_is_told_which_account_to_play_on() {
        let eu = settings("EU", "WoW2", "deDE");
        assert_eq!((eu["GAME_ACCOUNT"].as_str(), eu["REGION"].as_str(), eu["LOCALE"].as_str()), ("WoW2", "EU", "deDE"));
        assert_eq!(settings("PTR", "WoW2", "enUS")["REGION"], "XX");
    }

    #[test]
    fn another_game_is_signed_in_under_its_own_program() {
        let account = GameAccount {
            program: "W1R".into(),
            name: String::new(),
            region: "GLOBAL".into(),
            game: String::new(),
            status: String::new(),
        };
        let code = ProductCode::from("w1r".to_owned());
        let token = Token::parse("US-0123456789abcdef").unwrap();
        let request = other_request(r"E:\x86\Warcraft.exe".into(), &code, &account, "deDE", &token);
        assert_eq!(request.program, "W1R");
        assert_eq!(request.args, ["-uid", "w1r"]);
        let setting = |name: &str| request.settings[name].as_str();
        assert_eq!((setting("REGION"), setting("GAME_ACCOUNT"), setting("LOCALE")), ("GLOBAL", "", "deDE"));

        let hearthstone = ProductCode::from("hsb".to_owned());
        let request = other_request(r"E:\Hearthstone.exe".into(), &hearthstone, &account, "deDE", &token);
        assert_eq!(request.args, ["-launch", "-uid", "hs_beta"]);
        assert!(!request.is_starter);

        let heroes = ProductCode::from("hero".to_owned());
        let request = other_request(r"E:\Support64\HeroesSwitcher_x64.exe".into(), &heroes, &account, "deDE", &token);
        assert_eq!(request.args, ["-sso=1", "-launch", "-uid", "heroes"]);
        assert!(request.is_starter);
    }

    #[test]
    fn a_helper_from_another_version_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = written(b"MZ old", dir.path()).unwrap();
        let inode = |path: &Path| std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(path).unwrap());
        let before = inode(&path);
        assert_eq!(inode(&written(b"MZ old", dir.path()).unwrap()), before);
        written(b"MZ new", dir.path()).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"MZ new");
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
            is_starter: false,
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
