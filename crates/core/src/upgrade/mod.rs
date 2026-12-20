//! Getting a newer Lightforge onto this machine, once [`crate::update`] has
//! found one.
//!
//! Who may replace the binary depends on who put it there, read from where it
//! lives: every package ships the same binary.
//!
//! - The installer's copy in `~/.local/bin` is the user's own, and Lightforge
//!   replaces it itself ([`tarball`]). So is an AppImage ([`appimage`]).
//! - A package manager's copy is replaced by that package manager, run in a
//!   terminal where it asks for the password itself ([`terminal`]).
//!   Lightforge only fetches and checks what it will install.
//! - Everything else gets words: COPR, Fedora Atomic and Nix update with the
//!   system, and a build from source is rebuilt the way it was built.
//!
//! Lightforge never runs anything as root.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::net::{Http, NetError};

pub mod appimage;
pub mod tarball;
pub mod terminal;

/// Where every release's files are published.
const DOWNLOADS: &str = "https://github.com/LightforgeProject/lightforge/releases/download";

/// The Arch packages, as the release left them on `main`: the tag still has
/// `sha256sums=('SKIP')`, the checksums are committed after it.
const PKGBUILDS: &str =
    "https://raw.githubusercontent.com/LightforgeProject/lightforge/main/packaging/aur";

/// The one-line install for everyone the routes below cannot help.
pub(crate) const INSTALLER_COMMAND: &str = "curl -fsSL https://raw.githubusercontent.com/LightforgeProject/lightforge/main/packaging/installer/install.sh | bash";

const NIX_STORE: &str = "/nix/store";

/// The COPR repository's file, as `dnf copr enable` writes it.
const COPR_REPO: &str = "etc/yum.repos.d/_copr:copr.fedorainfracloud.org:simplykenny:lightforge.repo";

/// How this copy of Lightforge was installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// `install.sh`, the double-click installer, or the tarball by hand into
    /// the same place: `~/.local/bin`.
    Installer { bin_dir: PathBuf },
    /// The AppImage, wherever the user keeps it.
    AppImage { path: PathBuf },
    /// One of the PKGBUILDs, `lightforge` or `lightforge-bin`.
    Pacman { package: String },
    /// The `.deb` from the release page.
    Deb,
    /// The COPR repository; `atomic` on Bazzite and other Fedora Atomic
    /// systems, where it is layered onto the image.
    Copr { atomic: bool },
    /// The `.rpm` from the release page.
    Rpm { atomic: bool },
    /// An RPM on openSUSE, whose MicroOS, Aeon and Kalpa install into a
    /// snapshot of a read-only root.
    Zypper { transactional: bool },
    /// Built from a checkout, and run from its `target/`.
    Checkout { repo: PathBuf },
    /// `cargo install`.
    Cargo,
    /// Anything in the Nix store.
    Nix,
    /// None of these.
    Unknown,
}

impl Origin {
    /// This process's own, read at start: once replaced, the path reads `(deleted)`.
    pub fn detect() -> Self {
        if let Some(path) = appimage::running() {
            return Self::AppImage { path };
        }
        let Ok(exe) = std::env::current_exe() else { return Self::Unknown };
        // `current_exe` comes resolved, so these have to be too: on older
        // Fedora Atomic `/home` is a link to `/var/home`.
        let resolved = |path: PathBuf| path.canonicalize().unwrap_or(path);
        let home = home().map(resolved).unwrap_or_default();
        let cargo_home = std::env::var_os("CARGO_HOME").map(PathBuf::from).map(resolved);
        Self::detect_at(&exe, &home, cargo_home.as_deref(), Path::new("/"))
    }

    /// The same question, with every place it looks passed in. `root` is
    /// where the system's own directories are read from.
    pub(crate) fn detect_at(exe: &Path, home: &Path, cargo_home: Option<&Path>, root: &Path) -> Self {
        let bin_dir = exe.parent().unwrap_or(Path::new("/"));
        if bin_dir == home.join(".local/bin") {
            return Self::Installer { bin_dir: bin_dir.to_path_buf() };
        }
        let cargo_bin = cargo_home.map(|c| c.join("bin")).unwrap_or_else(|| home.join(".cargo/bin"));
        if bin_dir == cargo_bin {
            return Self::Cargo;
        }
        // `current_exe` resolves profile symlinks to the store path.
        if bin_dir.starts_with(NIX_STORE) {
            return Self::Nix;
        }
        // `<repo>/target/<profile>/`, or deeper for a custom target dir.
        if let Some(repo) = exe
            .ancestors()
            .skip(2)
            .take(4)
            .find(|dir| dir.join("Cargo.toml").is_file() && dir.join("crates/launcher-gui").is_dir())
        {
            return Self::Checkout { repo: repo.to_path_buf() };
        }
        if !bin_dir.starts_with("/usr") {
            return Self::Unknown;
        }

        if let Some(package) = pacman_package(&root.join("var/lib/pacman/local")) {
            return Self::Pacman { package };
        }
        if root.join("var/lib/dpkg/info/lightforge.list").is_file() {
            return Self::Deb;
        }
        let atomic = root.join("run/ostree-booted").exists();
        if root.join(COPR_REPO).is_file() {
            return Self::Copr { atomic };
        }
        if root.join("usr/bin/zypper").is_file() {
            let transactional =
                root.join("usr/sbin/transactional-update").is_file() && crate::fsutil::read_only(root);
            return Self::Zypper { transactional };
        }
        if root.join("usr/lib/sysimage/rpm").is_dir() || root.join("var/lib/rpm").is_dir() {
            return Self::Rpm { atomic };
        }
        Self::Unknown
    }

    /// What the update dialog offers for `version`.
    pub fn route(&self, version: &str) -> Route {
        let say = |commands: &[&str], note: &str| Route::Instructions {
            commands: commands.iter().map(|c| (*c).to_owned()).collect(),
            note: note.to_owned(),
        };
        match self {
            Self::Installer { .. } | Self::AppImage { .. } => Route::InPlace,
            Self::Pacman { package } => Route::Terminal(Package::Pacman { package: package.clone() }),
            Self::Deb => Route::Terminal(Package::Deb),
            Self::Rpm { atomic: false } => Route::Terminal(Package::Rpm),
            Self::Zypper { transactional } => Route::Terminal(Package::Zypper { transactional: *transactional }),
            Self::Copr { atomic: false } => say(
                &["sudo dnf upgrade --refresh lightforge"],
                "Lightforge comes from its COPR repository, so it also arrives with your \
                 normal system updates. COPR builds it a few minutes after a release.",
            ),
            Self::Copr { atomic: true } => say(
                &["rpm-ostree upgrade", "systemctl reboot"],
                "On Bazzite and other Fedora Atomic systems Lightforge updates with the \
                 system image: run these, or let the system update itself, and the new \
                 version is there after the restart. COPR builds it a few minutes after \
                 a release.",
            ),
            Self::Rpm { atomic: true } => say(
                &["sudo dnf5 copr enable simplykenny/lightforge", "rpm-ostree upgrade"],
                "This system boots from an image, and a downloaded .rpm does not update \
                 itself there. The COPR repository does: enable it once, and Lightforge \
                 updates with the system from then on.",
            ),
            Self::Checkout { repo } => Route::Instructions {
                commands: vec![format!(
                    "cd {} && git pull && cargo build --release",
                    terminal::quote(repo)
                )],
                note: "This Lightforge was built from source, so the new version is built \
                       the same way."
                    .to_owned(),
            },
            Self::Cargo => Route::Instructions {
                commands: vec![format!(
                    "cargo install --locked --git https://github.com/LightforgeProject/lightforge \
                     --tag v{version} lightforge-gui"
                )],
                note: "This Lightforge was installed with cargo.".to_owned(),
            },
            // No command: the store path does not say how it was installed.
            Self::Nix => say(
                &[],
                "Lightforge comes from Nix, so it updates the way the rest of the system \
                 does: update what it came from, such as its flake input, and rebuild your \
                 NixOS or Home Manager configuration. Installed with `nix profile`, \
                 `nix profile upgrade lightforge` does both.",
            ),
            Self::Unknown => say(
                &[INSTALLER_COMMAND],
                "Lightforge cannot tell how it was installed here. The installer puts it \
                 in your home folder, and from then on an update is one click.",
            ),
        }
    }
}

/// What the update dialog can do about a new version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// Lightforge replaces its own files.
    InPlace,
    /// A package manager does, in a terminal.
    Terminal(Package),
    /// Nothing to press: commands to copy, and why.
    Instructions { commands: Vec<String>, note: String },
}

/// A package manager that owns the binary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Package {
    Pacman { package: String },
    Deb,
    Rpm,
    Zypper { transactional: bool },
}

/// What starts this Lightforge again later: `current_exe`, the AppImage
/// rather than the mount inside it, or for a Nix install a profile's link,
/// since a store path is deleted by garbage collection after an update.
pub fn lasting_exe() -> std::io::Result<PathBuf> {
    if let Some(appimage) = appimage::running() {
        return Ok(appimage);
    }
    // Set by the flake's wrapper, which starts this binary through steam-run.
    let exe = match std::env::var_os("LIGHTFORGE_WRAPPER") {
        Some(wrapper) => PathBuf::from(wrapper),
        None => std::env::current_exe()?,
    };
    if !exe.starts_with(NIX_STORE) {
        return Ok(exe);
    }
    // Linux appends this once the running binary is deleted.
    let exe = exe.to_str().and_then(|path| path.strip_suffix(" (deleted)")).map(PathBuf::from).unwrap_or(exe);
    let user = std::env::var_os("USER").unwrap_or_default();
    Ok(nix_profile_link(&exe, home().as_deref(), &user, Path::new("/")).unwrap_or(exe))
}

/// Another version's link would start that version, so only a link to `exe`,
/// unless `exe` is gone.
fn nix_profile_link(exe: &Path, home: Option<&Path>, user: &OsStr, root: &Path) -> Option<PathBuf> {
    let name = exe.file_name()?;
    let exe = std::fs::canonicalize(exe).ok();
    let mut bins = vec![
        root.join("run/current-system/sw/bin"),
        root.join("etc/profiles/per-user").join(user).join("bin"),
    ];
    if let Some(home) = home {
        bins.push(home.join(".nix-profile/bin"));
        bins.push(home.join(".local/state/nix/profile/bin"));
    }
    bins.push(root.join("nix/var/nix/profiles/default/bin"));
    bins.into_iter().map(|bin| bin.join(name)).find(|link| match std::fs::canonicalize(link) {
        Ok(target) => exe.as_ref().is_none_or(|exe| *exe == target),
        Err(_) => false,
    })
}

fn home() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|d| d.home_dir().to_path_buf())
}

/// `lightforge` or `lightforge-bin`, from pacman's database folders, which
/// are named `<package>-<version>-<release>`.
fn pacman_package(local: &Path) -> Option<String> {
    let entries = std::fs::read_dir(local).ok()?;
    entries.filter_map(Result::ok).find_map(|entry| {
        let name = entry.file_name().to_string_lossy().into_owned();
        let rest = name.strip_prefix("lightforge-")?;
        match rest.strip_prefix("bin-") {
            Some(version) if version.starts_with(|c: char| c.is_ascii_digit()) => Some("lightforge-bin".to_owned()),
            _ if rest.starts_with(|c: char| c.is_ascii_digit()) => Some("lightforge".to_owned()),
            _ => None,
        }
    })
}

/// Far above any release asset (16 MB for beta.13's tarball and AppImage);
/// what unpacking one is allowed, too.
const MAX_ASSET_BYTES: u64 = 512 << 20;

/// Download the release asset whose name ends in `suffix` into `dir`, and
/// check it against the release's `SHA256SUMS`, the file `install.sh`
/// checks against too.
pub async fn fetch_asset(
    http: &Http,
    version: &str,
    suffix: &str,
    dir: &Path,
    on_progress: impl FnMut(u64, Option<u64>),
) -> Result<PathBuf, UpgradeError> {
    let base = format!("{DOWNLOADS}/v{version}");
    let sums = http.get_text(&format!("{base}/SHA256SUMS")).await?;
    let (expected, name) = listed(&sums, suffix).ok_or_else(|| UpgradeError::NotPublished {
        version: version.to_owned(),
        what: suffix.to_owned(),
    })?;
    // A name is a single file name, or it is not one of ours.
    if name.contains('/') || name.starts_with('.') {
        return Err(UpgradeError::NotPublished { version: version.to_owned(), what: suffix.to_owned() });
    }

    let path = dir.join(name);
    http.download(&format!("{base}/{name}"), &path, MAX_ASSET_BYTES, on_progress).await?;
    let actual = sha256_of(&path)?;
    if !actual.eq_ignore_ascii_case(expected) {
        let _ = std::fs::remove_file(&path);
        return Err(UpgradeError::ChecksumMismatch { file: name.to_owned() });
    }
    Ok(path)
}

/// The digest and name of the one `SHA256SUMS` line naming a file that ends
/// in `suffix`.
fn listed<'a>(sums: &'a str, suffix: &str) -> Option<(&'a str, &'a str)> {
    sums.lines().find_map(|line| {
        let (digest, name) = line.split_once(char::is_whitespace)?;
        let name = name.trim_start().trim_start_matches('*');
        name.ends_with(suffix).then_some((digest, name))
    })
}

fn sha256_of(path: &Path) -> Result<String, UpgradeError> {
    let mut file = std::fs::File::open(path).map_err(io(path))?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher).map_err(io(path))?;
    Ok(crate::text::hex(&hasher.finalize()))
}

/// The PKGBUILD for `package`, as it stands on `main`, once it is the one for
/// `version`.
///
/// `main` gets the PKGBUILD after the release, and its checksums a commit
/// later; until then this waits.
pub async fn fetch_pkgbuild(http: &Http, package: &str, version: &str) -> Result<String, UpgradeError> {
    let text = http.get_text(&format!("{PKGBUILDS}/{package}/PKGBUILD")).await?;
    let pkgver = text.lines().find_map(|line| line.strip_prefix("pkgver=")).map(str::trim);
    // `1.0.0-beta.7` is `1.0.0beta.7` to pacman, which allows no hyphen.
    let current = pkgver == Some(version.replace('-', "").as_str());
    let checked = !text.lines().any(|line| line.starts_with("sha256sums=") && line.contains("SKIP"));
    match current && checked {
        true => Ok(text),
        false => Err(UpgradeError::NotPublished {
            version: version.to_owned(),
            what: format!("the {package} PKGBUILD"),
        }),
    }
}

#[derive(Debug, thiserror::Error)]
pub enum UpgradeError {
    #[error(transparent)]
    Net(#[from] NetError),

    #[error("{what} for Lightforge {version} is not published yet; try again in a while")]
    NotPublished { version: String, what: String },

    #[error("{file} does not match its published checksum, so nothing was installed")]
    ChecksumMismatch { file: String },

    #[error("{0} does not look like a Lightforge release")]
    NotARelease(PathBuf),

    #[error(transparent)]
    Archive(#[from] crate::archive::ArchiveError),

    #[error("no terminal to run the update in was found")]
    NoTerminal,

    #[error("i/o error at {path}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> UpgradeError + '_ {
    move |source| UpgradeError::Io { path: path.to_path_buf(), source }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A throwaway root with the given files and folders in it.
    fn root(name: &str, files: &[&str], dirs: &[&str]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("lightforge-origin-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for dir in dirs {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        for file in files {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        root
    }

    fn detect(exe: &str, root: &Path) -> Origin {
        Origin::detect_at(Path::new(exe), Path::new("/home/u"), None, root)
    }

    #[test]
    fn the_installers_copy_is_the_one_in_the_home_folder() {
        let empty = root("installer", &[], &[]);
        assert_eq!(
            detect("/home/u/.local/bin/lightforge-gui", &empty),
            Origin::Installer { bin_dir: "/home/u/.local/bin".into() }
        );
        assert_eq!(detect("/home/u/.cargo/bin/lightforge-gui", &empty), Origin::Cargo);
        assert_eq!(detect("/opt/lightforge/lightforge-gui", &empty), Origin::Unknown);
        assert_eq!(detect("/nix/store/aaaa-lightforge-1/bin/lightforge-gui", &empty), Origin::Nix);
        let _ = std::fs::remove_dir_all(&empty);
    }

    #[test]
    fn a_package_is_named_by_its_package_managers_own_records() {
        let arch = root("arch", &[], &["var/lib/pacman/local/lightforge-bin-1.0.0beta.6-1", "var/lib/pacman/local/lightforged-2-1"]);
        assert_eq!(
            detect("/usr/bin/lightforge-gui", &arch),
            Origin::Pacman { package: "lightforge-bin".into() }
        );
        let source = root("arch-src", &[], &["var/lib/pacman/local/lightforge-1.0.0beta.6-1"]);
        assert_eq!(
            detect("/usr/bin/lightforge-gui", &source),
            Origin::Pacman { package: "lightforge".into() }
        );

        let debian = root("deb", &["var/lib/dpkg/info/lightforge.list"], &[]);
        assert_eq!(detect("/usr/bin/lightforge-gui", &debian), Origin::Deb);

        let bazzite = root("copr", &[COPR_REPO, "run/ostree-booted"], &["usr/lib/sysimage/rpm"]);
        assert_eq!(detect("/usr/bin/lightforge-gui", &bazzite), Origin::Copr { atomic: true });

        let fedora = root("rpm", &[], &["usr/lib/sysimage/rpm"]);
        assert_eq!(detect("/usr/bin/lightforge-gui", &fedora), Origin::Rpm { atomic: false });

        // A writable root: Tumbleweed with transactional-update installed.
        let tumbleweed =
            root("zypper", &["usr/bin/zypper", "usr/sbin/transactional-update"], &["usr/lib/sysimage/rpm"]);
        assert_eq!(detect("/usr/bin/lightforge-gui", &tumbleweed), Origin::Zypper { transactional: false });

        for dir in [arch, source, debian, bazzite, fedora, tumbleweed] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn a_nix_install_is_kept_by_the_profile_that_links_to_it() {
        use std::os::unix::fs::symlink;

        let root = root(
            "nix",
            &["nix/store/aaaa-lightforge-1/bin/lightforge-gui", "nix/store/bbbb-lightforge-2/bin/lightforge-gui"],
            &[
                "run/current-system/sw/bin",
                "etc/profiles/per-user/u/bin",
                "home/u/.nix-profile/bin",
                "nix/var/nix/profiles/default/bin",
            ],
        );
        let (old, new) = (
            root.join("nix/store/aaaa-lightforge-1/bin/lightforge-gui"),
            root.join("nix/store/bbbb-lightforge-2/bin/lightforge-gui"),
        );
        let home = root.join("home/u");
        let link = |profile: &str, to: &Path| {
            let at = root.join(profile).join("lightforge-gui");
            symlink(to, &at).unwrap();
            at
        };
        let find = |exe: &Path| nix_profile_link(exe, Some(&home), "u".as_ref(), &root);

        assert_eq!(find(&new), None, "`nix run`: no profile has it");
        let default = link("nix/var/nix/profiles/default/bin", &new);
        assert_eq!(find(&new), Some(default.clone()), "multi-user Nix on another distribution");
        let system = link("run/current-system/sw/bin", &old);
        let users = link("home/u/.nix-profile/bin", &new);
        assert_eq!(find(&new), Some(users));
        assert_eq!(nix_profile_link(&new, None, "u".as_ref(), &root), Some(default), "no home folder, no profile in it");
        let per_user = link("etc/profiles/per-user/u/bin", &new);
        assert_eq!(find(&new), Some(per_user), "the NixOS profiles come first");

        let gone = root.join("nix/store/0000-lightforge-0/bin/lightforge-gui");
        assert_eq!(find(&gone), Some(system));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_build_from_a_checkout_is_rebuilt_there() {
        let repo = root("checkout", &["Cargo.toml"], &["crates/launcher-gui", "target/release"]);
        let exe = repo.join("target/release/lightforge-gui");
        assert_eq!(
            Origin::detect_at(&exe, Path::new("/home/u"), None, Path::new("/nonexistent")),
            Origin::Checkout { repo: repo.clone() }
        );
        let Route::Instructions { commands, .. } = (Origin::Checkout { repo: repo.clone() }).route("1.0.0") else {
            panic!("a checkout gets instructions");
        };
        assert!(commands[0].contains("git pull") && commands[0].contains(&*repo.to_string_lossy()));
        let _ = std::fs::remove_dir_all(&repo);
    }

    #[test]
    fn a_checkout_path_with_a_quote_stays_one_shell_word() {
        let repo = PathBuf::from("/home/u/Kenny's code/lightforge");
        let Route::Instructions { commands, .. } = (Origin::Checkout { repo }).route("1.0.0") else {
            panic!("a checkout gets instructions");
        };
        assert!(commands[0].starts_with(r"cd '/home/u/Kenny'\''s code/lightforge' && "), "{}", commands[0]);
    }

    #[test]
    fn only_the_home_folder_and_the_three_package_managers_get_a_button() {
        let pressable = |origin: Origin| !matches!(origin.route("1.0.0"), Route::Instructions { .. });
        assert!(pressable(Origin::Installer { bin_dir: "/home/u/.local/bin".into() }));
        assert!(pressable(Origin::Pacman { package: "lightforge-bin".into() }));
        assert!(pressable(Origin::Deb));
        assert!(pressable(Origin::Rpm { atomic: false }));
        assert!(pressable(Origin::Zypper { transactional: true }));
        for words in [
            Origin::Copr { atomic: false },
            Origin::Copr { atomic: true },
            Origin::Rpm { atomic: true },
            Origin::Cargo,
            Origin::Nix,
            Origin::Unknown,
        ] {
            assert!(!pressable(words.clone()), "{words:?}");
        }
    }

    #[test]
    fn an_asset_is_found_by_its_ending_in_the_checksum_list() {
        let sums = "\
aaaa  lightforge-1.0.0-beta.7-x86_64-linux.tar.gz
bbbb  lightforge_1.0.0.beta.7-1_amd64.deb
cccc  lightforge-1.0.0.beta.7-1.x86_64.rpm
";
        assert_eq!(listed(sums, "_amd64.deb"), Some(("bbbb", "lightforge_1.0.0.beta.7-1_amd64.deb")));
        assert_eq!(listed(sums, "-x86_64-linux.tar.gz").map(|(d, _)| d), Some("aaaa"));
        assert_eq!(listed(sums, ".pkg.tar.zst"), None);
    }
}
