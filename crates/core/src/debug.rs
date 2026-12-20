//! The "Copy Debug Info" bundle.
//!
//! One block of text to paste into a bug report, shared by GUI and CLI.
//! Nothing here fails: an unreadable fact is reported as unavailable.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::paths::Layout;
use crate::product::ProductCode;
use crate::proton::ProtonRelease;

/// Where crash dumps and error reports land inside a WoW install. Not
/// `Logs`: the client writes `Connection.log` and others there every session,
/// and a clean one was reported as the crash (GlitchTip #40, #43).
const ERROR_DIRS: &[&str] = &["Errors", "Crashes"];

/// Everything the bundle reports about one machine.
#[derive(Debug, Clone, Default)]
pub struct DebugInfo {
    pub app_version: String,
    pub product: String,
    pub action_state: String,
    pub install_path: Option<PathBuf>,
    pub build_version: Option<String>,
    pub build_key: Option<String>,
    pub proton: Option<String>,
    pub proton_path: Option<PathBuf>,
    pub dxvk: Option<String>,
    pub vkd3d: Option<String>,
    pub nvapi: Option<String>,
    pub prefix: PathBuf,
    /// Distribution and kernel, as fields so a report can be tagged with them.
    pub os: String,
    pub kernel: String,
    /// Display server and desktop, e.g. `wayland (KDE)`.
    pub session: Option<String>,
    /// Kernel driver and PCI id behind each render node, e.g. `amdgpu 1002:744c`.
    pub gpu_driver: Option<String>,
    /// The proprietary NVIDIA module's version, when that is what is loaded.
    pub nvidia: Option<String>,
    /// What the renderer picked, and over which API; empty from the CLI.
    pub graphics: Option<String>,
    pub graphics_backend: Option<String>,
    /// Processor model and total RAM, from the same place.
    pub cpu: Option<String>,
    pub memory: Option<u64>,
    /// Most recent crash/error log: path, modified time, and its tail.
    pub last_crash: Option<CrashLog>,
    /// What the Battle.net client did about launches and installs; see
    /// [`client_excerpt`]. Filled in by the GUI, for a report only.
    pub client_log: Option<CrashLog>,
    /// The end of Lightforge's own log; see [`log_tail`].
    pub own_log: Option<String>,
    /// Game account and character names, taken out of the rendered text.
    pub wtf_names: Vec<WtfName>,
}

/// A name the client keeps a `WTF/Account` folder for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WtfName {
    Account(String),
    Character(String),
}

#[derive(Debug, Clone)]
pub struct CrashLog {
    pub path: PathBuf,
    pub modified: Option<std::time::SystemTime>,
    pub tail: String,
}

/// Lines of a log to keep.
const TAIL_LINES: usize = 40;

impl DebugInfo {
    /// Gather what can be read. `proton` is the build the product would launch
    /// under, if one is resolvable.
    pub fn gather(
        layout: &Layout,
        code: &ProductCode,
        action_state: &str,
        proton: Option<&ProtonRelease>,
    ) -> Self {
        let install = layout.product_dir(code);
        let info = crate::buildinfo::BuildInfo::load(layout.build_info(code)).ok();
        let cell = |column: &str| {
            info.as_ref()
                .and_then(|i| i.get(code, column).ok())
                .map(str::to_owned)
                .filter(|v| !v.is_empty())
        };

        Self {
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            product: code.as_str().to_owned(),
            action_state: action_state.to_owned(),
            install_path: install.is_dir().then(|| install.clone()),
            build_version: cell(crate::buildinfo::COL_VERSION),
            build_key: cell(crate::buildinfo::COL_BUILD_KEY),
            proton: proton.map(|p| p.version.clone()),
            proton_path: proton.map(|p| p.path.clone()),
            dxvk: proton.and_then(|p| component_version(&p.path, "dxvk")),
            vkd3d: proton.and_then(|p| component_version(&p.path, "vkd3d-proton")),
            nvapi: proton.and_then(|p| component_version(&p.path, "nvapi")),
            prefix: layout.prefix(),
            os: os_release(),
            kernel: kernel(),
            session: session(),
            gpu_driver: gpu_driver(),
            nvidia: nvidia_version(),
            graphics: None,
            graphics_backend: None,
            cpu: None,
            memory: None,
            last_crash: newest_log(&install),
            client_log: None,
            own_log: None,
            wtf_names: wtf_names(&install),
        }
    }

    /// Render the bundle as the block that gets copied.
    pub fn render(&self) -> String {
        let mut out = String::new();
        let row = |out: &mut String, key: &str, value: &str| {
            let _ = writeln!(out, "{key:<16}{value}");
        };
        let opt = |v: &Option<String>| v.clone().unwrap_or_else(|| "unavailable".to_owned());
        let opt_path =
            |v: &Option<PathBuf>| v.as_ref().map_or("unavailable".to_owned(), |p| p.display().to_string());

        let _ = writeln!(out, "--- Lightforge debug info ---");
        row(&mut out, "lightforge", &self.app_version);
        row(&mut out, "product", &self.product);
        row(&mut out, "state", &self.action_state);
        row(&mut out, "install", &opt_path(&self.install_path));
        row(&mut out, "version", &opt(&self.build_version));
        row(&mut out, "build key", &opt(&self.build_key));
        row(&mut out, "proton", &opt(&self.proton));
        row(&mut out, "proton path", &opt_path(&self.proton_path));
        row(&mut out, "dxvk", &opt(&self.dxvk));
        row(&mut out, "vkd3d", &opt(&self.vkd3d));
        row(&mut out, "nvapi", &opt(&self.nvapi));
        row(&mut out, "prefix", &self.prefix.display().to_string());
        row(&mut out, "os", &self.os);
        row(&mut out, "kernel", &self.kernel);
        row(&mut out, "session", &opt(&self.session));
        row(&mut out, "gpu", &opt(&self.graphics));
        row(&mut out, "gpu driver", &opt(&self.gpu_driver));
        row(&mut out, "nvidia", &opt(&self.nvidia));
        row(&mut out, "renderer", &opt(&self.graphics_backend));
        row(&mut out, "cpu", &opt(&self.cpu));
        row(
            &mut out,
            "memory",
            &self.memory.map_or("unavailable".to_owned(), |b| {
                format!("{:.1} GiB", b as f64 / (1024.0 * 1024.0 * 1024.0))
            }),
        );

        match &self.last_crash {
            Some(log) => {
                let _ = writeln!(out, "\n--- last crash log: {} ---", log.path.display());
                let _ = writeln!(out, "{}", log.tail);
            }
            None => {
                let _ = writeln!(out, "\nno crash log found");
            }
        }
        if let Some(log) = &self.client_log {
            let _ = writeln!(out, "\n--- Battle.net launches and installs: {} ---", log.path.display());
            let _ = writeln!(out, "{}", log.tail);
        }
        if let Some(tail) = &self.own_log {
            let _ = writeln!(out, "\n--- Lightforge log ---\n{tail}");
        }
        scrub_wtf_names(&scrub(&out), &self.wtf_names)
    }
}

/// Every game account and character with settings in `install`:
/// `WTF/Account/<account>/<realm>/<character>`, `SavedVariables` beside them.
fn wtf_names(install: &Path) -> Vec<WtfName> {
    let folders = |dir: &Path| -> Vec<(PathBuf, String)> {
        let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
        entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|entry| Some((entry.path(), entry.file_name().into_string().ok()?)))
            .filter(|(_, name)| name != "SavedVariables")
            .collect()
    };
    let mut names = Vec::new();
    for (account, account_name) in folders(&install.join("WTF/Account")) {
        for (realm, _) in folders(&account) {
            names.extend(folders(&realm).into_iter().map(|(_, name)| WtfName::Character(name)));
        }
        names.push(WtfName::Account(account_name));
    }
    names
}

/// Replace each name where it stands as a whole word: a character called
/// "Mage" leaves "Image" alone.
fn scrub_wtf_names(text: &str, names: &[WtfName]) -> String {
    let mut out = text.to_owned();
    for name in names {
        let (name, placeholder) = match name {
            WtfName::Account(name) => (name, "<account>"),
            WtfName::Character(name) => (name, "<character>"),
        };
        if name.chars().count() >= MIN_NAME {
            out = replace_words(&out, name, placeholder);
        }
    }
    out
}

/// `word` replaced by `with` wherever it is not part of a longer word.
fn replace_words(text: &str, word: &str, with: &str) -> String {
    let letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(word) {
        let after = &rest[at + word.len()..];
        let whole = !letter(rest[..at].chars().next_back()) && !letter(after.chars().next());
        kept.push_str(&rest[..at]);
        kept.push_str(if whole { with } else { word });
        rest = after;
    }
    kept.push_str(rest);
    kept
}

/// Take the person's name out of a rendered bundle.
///
/// `$HOME` becomes `~`, and the name itself is replaced wherever it survived:
/// `/run/media/<name>/…`, paths in a crash log.
pub fn scrub(text: &str) -> String {
    let home = directories::UserDirs::new().map(|d| d.home_dir().to_path_buf());
    scrub_with(text, home.as_deref())
}

/// The shortest account name substituted on its own: not "jo" in "going".
const MIN_NAME: usize = 3;

/// The body of [`scrub`], with the home directory passed in so it is testable
/// without reaching for the environment.
fn scrub_with(text: &str, home: Option<&Path>) -> String {
    let Some(home) = home else { return text.to_owned() };

    // Home first, so the longer match wins: `/home/ann/Games` becomes
    // `~/Games`, not `/home/<user>/Games`.
    let out = text.replace(&home.display().to_string(), "~");

    match home.file_name().and_then(|n| n.to_str()).filter(|n| n.len() >= MIN_NAME) {
        Some(name) => replace_words(&out, name, "<user>"),
        None => out,
    }
}

/// Read a bundled component's version out of a Proton build.
///
/// Several locations: the layout has moved between releases.
/// A component Proton bundles, as `git describe` names it: `v3.1-19-g601930949`.
///
/// Valve's and GE's builds (10 and 11 checked) keep it in
/// `files/lib/wine/<component>/version` as ` <commit> <name> (<describe>)`.
fn component_version(proton: &Path, component: &str) -> Option<String> {
    let candidates = [
        proton.join("files/lib/wine").join(component).join("version"),
        proton.join(format!("{component}.version")),
        proton.join("files").join(format!("lib64/{component}/version")),
        proton.join("files").join(format!("share/{component}/version")),
    ];
    let text = candidates.iter().find_map(|p| std::fs::read_to_string(p).ok())?;
    let line = text.trim();
    let described = line.rsplit_once(" (").and_then(|(_, rest)| rest.strip_suffix(')'));
    Some(described.unwrap_or(line).to_owned()).filter(|v| !v.is_empty())
}

/// The newest file in any of the install's error/log directories.
fn newest_log(install: &Path) -> Option<CrashLog> {
    let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;

    for dir in ERROR_DIRS {
        let Ok(entries) = std::fs::read_dir(install.join(dir)) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            // A minidump beside the text log is binary: no tail to show.
            if !meta.is_file() || entry.path().extension().is_some_and(|e| e.eq_ignore_ascii_case("dmp")) {
                continue;
            }
            let Ok(modified) = meta.modified() else { continue };
            if newest.as_ref().is_none_or(|(t, _)| modified > *t) {
                newest = Some((modified, entry.path()));
            }
        }
    }

    let (modified, path) = newest?;
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    let tail = lines[lines.len().saturating_sub(TAIL_LINES)..].join("\n");

    Some(CrashLog { path, modified: Some(modified), tail })
}

/// What the client logs about a game starting, installing, updating or
/// exiting, and about itself quitting.
const CLIENT_MARKERS: [&str; 9] = [
    "LaunchBinary",
    "Launched ",
    "Game is ",
    "InstallState (",
    "Update: uid=",
    "Update completed",
    "Starting [Auto]",
    "Destroying AppController",
    "Logged into Battle.net successfully",
];

/// A line naming the account or carrying a credential, never sent: the
/// client logs its account id and sign-in challenge URLs.
fn sensitive(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    ["account", "token", "ticket", "challenge", "password", "bnet=", "@"].iter().any(|word| lower.contains(word))
}

/// The newest client log in `logs`, down to [`CLIENT_MARKERS`] lines.
///
/// Every product's `InstallState` at sign-in (`Install`/`New` for each one
/// not installed) is left out, a launch's arguments are cut (a game that
/// signs in with a token may be handed it there), and so are the ` |bnet=…`
/// account ids the client appends to its sign-in line.
pub fn client_excerpt(logs: &Path) -> Option<CrashLog> {
    let (modified, path) = std::fs::read_dir(logs)
        .ok()?
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("battle.net-"))
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .max_by_key(|(modified, _)| *modified)?;
    let text = std::fs::read_to_string(&path).ok()?;
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| CLIENT_MARKERS.iter().any(|marker| line.contains(marker)))
        .filter(|line| !line.ends_with("currentOperation=Install currentOperationStatus=New"))
        .map(|line| line.split_once(" with args:").map_or(line, |(launched, _)| launched))
        .map(|line| line.split_once(" |").map_or(line, |(said, _)| said))
        .filter(|line| !sensitive(line) && !line.contains("://"))
        .collect();
    let tail = lines[lines.len().saturating_sub(TAIL_LINES)..].join("\n");
    Some(CrashLog { path, modified: Some(modified), tail })
}

/// The last lines of a log of Lightforge's own, without any that name an
/// account or carry a credential.
pub fn log_tail(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let lines: Vec<&str> = text.lines().filter(|line| !sensitive(line)).collect();
    Some(lines[lines.len().saturating_sub(TAIL_LINES)..].join("\n")).filter(|tail| !tail.is_empty())
}

/// Display server and desktop, from the session's environment.
fn session() -> Option<String> {
    let var = |key: &str| std::env::var(key).ok().filter(|v| !v.is_empty());
    match (var("XDG_SESSION_TYPE"), var("XDG_CURRENT_DESKTOP")) {
        (Some(kind), Some(desktop)) => Some(format!("{kind} ({desktop})")),
        (Some(kind), None) => Some(kind),
        (None, Some(desktop)) => Some(desktop),
        (None, None) => None,
    }
}

/// Which kernel driver sits behind each card, and which card it is.
fn gpu_driver() -> Option<String> {
    let cards = cards();
    (!cards.is_empty()).then(|| cards.join(", "))
}

/// Each card as `driver pci-id`, e.g. `amdgpu 1002:744c`, sorted.
///
/// From `/sys` (`uevent`), not `vulkaninfo` or `glxinfo`, which may be missing.
pub(crate) fn cards() -> Vec<String> {
    let Ok(entries) = std::fs::read_dir("/sys/class/drm") else {
        return Vec::new();
    };
    let mut cards: Vec<String> = Vec::new();

    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        // `card0` is a device; `card0-DP-1` is a connector hanging off it.
        if !name.starts_with("card") || name.contains('-') {
            continue;
        }
        let Ok(uevent) = std::fs::read_to_string(entry.path().join("device/uevent")) else {
            continue;
        };
        let field = |key: &str| {
            uevent.lines().find_map(|l| l.strip_prefix(key).map(|v| v.to_ascii_lowercase()))
        };
        if let Some(driver) = field("DRIVER=") {
            cards.push(match field("PCI_ID=") {
                Some(id) => format!("{driver} {id}"),
                None => driver,
            });
        }
    }

    cards.sort();
    cards.dedup();
    cards
}

/// The proprietary module's version, when it is the one loaded.
pub(crate) fn nvidia_version() -> Option<String> {
    let text = std::fs::read_to_string("/proc/driver/nvidia/version").ok()?;
    // "NVRM version: NVIDIA UNIX x86_64 Kernel Module  580.82.07  ...", the
    // first dotted number on the line is the one anybody quotes.
    text.split_whitespace()
        .find(|word| word.split('.').count() >= 3 && word.starts_with(|c: char| c.is_ascii_digit()))
        .map(str::to_owned)
}

/// Write the machine's identity to the log, at every start.
pub fn log_environment() {
    tracing::info!(
        "system: {}, kernel {}, session {}, gpu {}, nvidia {}",
        os_release(),
        kernel(),
        session().as_deref().unwrap_or("unknown"),
        gpu_driver().as_deref().unwrap_or("unknown"),
        nvidia_version().as_deref().unwrap_or("none"),
    );
}

fn os_release() -> String {
    std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|text| {
            text.lines()
                .find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_owned()))
        })
        .unwrap_or_else(|| "unknown".to_owned())
}

fn kernel() -> String {
    std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|s| s.trim().to_owned())
        .unwrap_or_else(|_| "unknown".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bundle_renders_every_row_even_with_nothing_available() {
        let info = DebugInfo {
            app_version: "0.1.0".into(),
            product: "wow".into(),
            action_state: "Install".into(),
            prefix: PathBuf::from("/tmp/prefix"),
            ..DebugInfo::default()
        };
        let text = info.render();

        for key in [
            "lightforge",
            "product",
            "proton",
            "dxvk",
            "vkd3d",
            "nvapi",
            "prefix",
            "os",
            "kernel",
            "session",
            "gpu",
            "gpu driver",
            "renderer",
            "cpu",
            "memory",
        ] {
            assert!(text.contains(key), "missing row: {key}");
        }
        assert!(text.contains("unavailable"));
        assert!(text.contains("no crash log found"));
    }

    #[test]
    fn a_bundled_component_reports_its_git_describe() {
        let proton = std::env::temp_dir().join("lightforge-debug-proton");
        let _ = std::fs::remove_dir_all(&proton);
        let dir = proton.join("files/lib/wine/dxvk");
        std::fs::create_dir_all(&dir).unwrap();
        // GE-Proton11-7's file, verbatim.
        std::fs::write(dir.join("version"), " 601930949d111edbbcf9dd463948426d9f8f6ddd dxvk (v3.1-19-g601930949)\n")
            .unwrap();

        assert_eq!(component_version(&proton, "dxvk").as_deref(), Some("v3.1-19-g601930949"));
        assert_eq!(component_version(&proton, "vkd3d-proton"), None);
    }

    #[test]
    fn the_newest_log_across_directories_wins_and_is_tailed() {
        let dir = std::env::temp_dir().join("lightforge-debug-logs");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Errors")).unwrap();
        std::fs::create_dir_all(dir.join("Crashes")).unwrap();

        std::fs::write(dir.join("Crashes/old.dmp"), "old\n").unwrap();
        let body: String = (0..100).map(|i| format!("line {i}\n")).collect();
        std::fs::write(dir.join("Errors/crash.txt"), &body).unwrap();

        let log = newest_log(&dir).expect("a log");
        assert!(log.path.ends_with("crash.txt"));
        // Tailed, not whole: only the last TAIL_LINES survive.
        assert_eq!(log.tail.lines().count(), TAIL_LINES);
        assert!(log.tail.contains("line 99"));
        assert!(!log.tail.contains("line 10\n"));
    }

    #[test]
    fn a_session_log_is_not_a_crash_log() {
        let dir = std::env::temp_dir().join("lightforge-debug-session-log");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Logs")).unwrap();
        std::fs::write(dir.join("Logs/Connection.log"), "[N][Connection] Client disconnected\n").unwrap();

        assert!(newest_log(&dir).is_none());
    }

    #[test]
    fn a_path_under_home_loses_the_home_directory() {
        let home = PathBuf::from("/home/ann");
        let text = scrub_with("install         /home/ann/Games/Blizzard\n", Some(&home));
        assert_eq!(text, "install         ~/Games/Blizzard\n");
    }

    #[test]
    fn the_account_name_goes_even_where_the_path_is_not_under_home() {
        let home = PathBuf::from("/home/ann");
        // A library on a second drive, and a crash log that named the person
        // twice: neither starts with `$HOME`, so the home rewrite misses both.
        let text = scrub_with(
            "install         /run/media/ann/games/Blizzard\nERROR: /run/media/ann/games/Wow.exe\n",
            Some(&home),
        );
        assert!(!text.contains("ann"), "name survived: {text}");
        assert_eq!(text.matches("<user>").count(), 2);
    }

    #[test]
    fn the_account_name_inside_another_word_is_left_alone() {
        let home = PathBuf::from("/home/ann");
        let text = scrub_with("announce: ann signed in\n", Some(&home));
        assert_eq!(text, "announce: <user> signed in\n");
    }

    #[test]
    fn a_name_too_short_to_be_distinctive_is_left_alone() {
        let home = PathBuf::from("/home/jo");
        let text = scrub_with("install         /home/jo/Games\ngoing to the store\n", Some(&home));
        // The path still loses home; the bare "jo" in "going" is not touched.
        assert!(text.starts_with("install         ~/Games"));
        assert!(text.contains("going to the store"));
    }

    #[test]
    fn with_no_home_directory_the_text_is_unchanged() {
        let text = "install         /home/ann/Games\n";
        assert_eq!(scrub_with(text, None), text);
    }

    #[test]
    fn a_rendered_bundle_is_scrubbed_on_the_way_out() {
        let home = directories::UserDirs::new().map(|d| d.home_dir().to_path_buf());
        let Some(home) = home else { return };
        let info = DebugInfo {
            app_version: "0.1.0".into(),
            product: "wow".into(),
            action_state: "Play".into(),
            install_path: Some(home.join("Games/Blizzard")),
            prefix: home.join(".local/share/lightforge/prefix"),
            ..DebugInfo::default()
        };
        let text = info.render();

        assert!(text.contains("~/Games/Blizzard"));
        assert!(!text.contains(&home.display().to_string()));
    }

    #[test]
    fn account_and_character_names_leave_the_bundle() {
        let install = tempfile::tempdir().unwrap();
        let account = install.path().join("WTF/Account/478511984#1");
        std::fs::create_dir_all(account.join("Silvermoon/Thrallsbane/SavedVariables")).unwrap();
        std::fs::create_dir_all(account.join("SavedVariables")).unwrap();
        let names = wtf_names(install.path());

        let text = scrub_wtf_names("Thrallsbane of 478511984#1 crashed on Silvermoon", &names);

        assert_eq!(text, "<character> of <account> crashed on Silvermoon");
    }

    #[test]
    fn a_character_name_inside_a_longer_word_is_left_alone() {
        let names = [WtfName::Character("Mage".to_owned())];
        assert_eq!(scrub_wtf_names("Image loaded for Mage", &names), "Image loaded for <character>");
    }

    /// Real lines from client 2.53.6 logs, the account id and challenge id zeroed.
    const CLIENT_LOG: &str = "\
I 2026-11-05 10:09:32.775828 [LoginController] {Main} External Challenge URL: https://eu.account.battle.net/login/challenge/00000000-0000-0000-0000-000000000000
D 2026-11-05 10:09:34.430467 [GSAccountProvider] {Main} Querying account level info for account: 1:0:00000000
I 2026-11-05 10:09:34.738893 [BAPIGateway] {Main} Using cached auth token on startup. tokenType=Default
D 2026-11-05 10:09:35.398285 [ProductState] {Main} InstallState (osi): currentOperation=Install currentOperationStatus=New
I 2026-11-05 10:09:34.941025 [BNLogin] {Main} Logged into Battle.net successfully. |bnet=1:0:00000000|game=2:000000000:00000000
E 2026-11-05 20:45:07.346281 [Qt] {Main} EnableNonClientDpiScaling() failed for HWND 0x129018a (120) (Call not implemented.)
I 2026-11-05 18:25:32.414450 [GameLaunchController] {Main} LaunchBinary: uid=wowf selectedRegion=EU binaryType=game
I 2026-11-05 18:25:32.630745 [InstallManager] {Main} Launched H:/World of Warcraft/_forever_/Wow.exe with args: -launcherlogin -uid wowf, pid: 2488
D 2026-11-05 18:25:33.205293 [InstallManager] {Main} Game is running: wowf
";

    #[test]
    fn the_client_excerpt_keeps_launches_and_drops_the_account() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("libcef-20261105T100925.log"), "not this one").unwrap();
        std::fs::write(dir.path().join("battle.net-20261105T100924.log"), CLIENT_LOG).unwrap();

        let tail = client_excerpt(dir.path()).unwrap().tail;

        assert_eq!(tail.lines().count(), 4, "{tail}");
        assert!(tail.contains("Logged into Battle.net successfully"));
        assert!(tail.contains("LaunchBinary: uid=wowf"));
        assert!(tail.ends_with("Game is running: wowf"));
        assert!(tail.contains("Launched H:/World of Warcraft/_forever_/Wow.exe\n"), "arguments are cut: {tail}");
        for gone in ["1:0:", "bnet=", "challenge", "token", "InstallState (osi)", "EnableNonClientDpiScaling"] {
            assert!(!tail.contains(gone), "{gone} in {tail}");
        }
    }

    #[test]
    fn no_client_log_is_no_excerpt() {
        let dir = tempfile::tempdir().unwrap();
        assert!(client_excerpt(dir.path()).is_none());
        assert!(client_excerpt(&dir.path().join("missing")).is_none());
    }

    #[test]
    fn the_own_log_tail_leaves_out_what_names_an_account() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lightforge-gui.log");
        std::fs::write(&path, "INFO hand-off to Battle.net for hs_beta\nINFO contact a@b.example\n").unwrap();
        assert_eq!(log_tail(&path).as_deref(), Some("INFO hand-off to Battle.net for hs_beta"));
    }
}
