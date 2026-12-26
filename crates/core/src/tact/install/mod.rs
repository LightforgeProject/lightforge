//! Driving a whole install: version service -> plan -> download -> store.
//!
//! Shared by both front ends, reporting through [`Event`]s. The order matters:
//!
//! 1. Archive indices are cached first. Nothing can be *located* without them.
//! 2. What the store already holds is subtracted, so a download resumes.
//! 3. `.build.info` is written **last, and only on a complete run**:
//!    [`crate::state::Local`] reads it as proof, and a partial run would offer
//!    PLAY on a broken game. See [`Summary::complete`].

mod execute;
mod locale;
mod prepare;
#[cfg(test)]
mod tests;

pub use execute::{execute, run};
pub use locale::{current_locale, locale_name, LOCALES};
pub use prepare::{offerings, prepare, Offerings, Prepared, StoreProbe};

use std::path::{Path, PathBuf};

use crate::product::ProductCode;
use crate::tact::download::{self, Progress};
use crate::tact::indices::Step;
use crate::tact::version::Region;
use crate::tact::writer::Summary as StoreSummary;
// The tests reach the locale rules directly.
#[cfg(test)]
use locale::*;

/// How a run is tuned. The limits are for development: any of them makes the
/// run partial, and [`Summary::complete`] then refuses `.build.info`.
#[derive(Debug, Clone)]
pub struct Options {
    pub region: Region,
    /// Which of Blizzard's client builds to install; the host's by default.
    pub cpu: Cpu,
    /// Client locale, e.g. `enUS`. Selects which of a build's files are wanted.
    pub locale: String,
    /// Optional content to opt in to, by tag name, e.g. `HighRes`. See
    /// [`crate::tact::manifest::TagSet::with_optional`].
    pub optional_tags: Vec<String>,
    /// Flavor directory the install files are extracted into, e.g. `_retail_`.
    /// Empty: the one the product config names, else the code's
    /// ([`crate::product::ProductCode::install_dir`]). An existing install's
    /// is passed, so an update never moves it.
    pub flavor: String,
    pub concurrency: usize,
    /// Cap on download speed; the caller may change it during the run.
    pub limit: crate::tact::download::RateLimit,
    /// Ranges this far apart are merged into one request.
    pub gap_bytes: u32,
    /// Upper bound on the checkpoint interval; scaled down for small products.
    pub checkpoint_bytes: u64,
    /// Extract the install manifest's files (the game executable and friends).
    pub install_files: bool,
    /// Pre-download: the build `/bgdl` lists, into the store only. No install
    /// files, no `.build.info` and no `.product.db`, so the installed build
    /// stays what launches; a complete run is recorded in [`crate::tact::staged`].
    pub stage: bool,
    /// Stop after this many archive indices, development only.
    pub limit_archives: Option<usize>,
    /// Truncate the plan to this many coalesced runs, development only.
    pub limit_runs: Option<usize>,
    /// Skip the loose (unarchived) files, development only.
    pub skip_loose: bool,
    /// The install's path as Windows sees it, e.g.
    /// `C:/Program Files (x86)/World of Warcraft`. `None` skips `.product.db`.
    pub windows_path: Option<String>,
    /// Agent's directory, whose `product.db` decides whether Battle.net shows
    /// Play or Install. `None` skips registering (no Battle.net, or a CLI run
    /// against a bare directory).
    pub agent_dir: Option<PathBuf>,
    /// Account and GeoIP country, as Agent would record them. Empty is fine.
    pub account_country: String,
    pub geo_country: String,
}

impl Options {
    /// A download into `code`'s own install, as the launcher makes it: the
    /// configured locale and speed cap, the install's flavor, and Battle.net's
    /// record, so it lists the game as installed instead of offering to
    /// install what is already there.
    pub fn for_managed(
        layout: &crate::paths::Layout,
        config: &crate::config::Config,
        code: &crate::product::ProductCode,
        region: Region,
    ) -> Self {
        // Battle.net keeps no record of a game Lightforge has to itself.
        let recorded = crate::standalone::of(code).is_none();
        let (account_country, geo_country) = super::productdb::countries(&layout.agent_dir());
        Self {
            region,
            locale: config.locale_for(code).to_owned(),
            account_country,
            geo_country,
            // Empty for a new install: its product config decides.
            flavor: layout.known_flavor(code).unwrap_or_default().to_owned(),
            limit: crate::tact::download::RateLimit::new(config.download_limit_bytes()),
            agent_dir: recorded.then(|| layout.agent_dir()),
            windows_path: recorded.then(|| layout.windows_wow_path(code)),
            ..Self::default()
        }
    }
}

impl Default for Options {
    fn default() -> Self {
        Self {
            region: Region::default(),
            cpu: Cpu::host(),
            locale: "enUS".to_owned(),
            optional_tags: Vec::new(),
            flavor: String::new(),
            // 32 measured 2.4x the throughput of 8 on a real product: these
            // transfers are request-latency-bound, not bandwidth-bound.
            concurrency: 32,
            limit: crate::tact::download::RateLimit::new(0),
            gap_bytes: 64 * 1024,
            checkpoint_bytes: 4096 * 1024 * 1024,
            install_files: true,
            stage: false,
            limit_archives: None,
            limit_runs: None,
            skip_loose: false,
            windows_path: Some(crate::paths::WINDOWS_WOW_PATH.to_owned()),
            agent_dir: None,
            account_country: String::new(),
            geo_country: String::new(),
        }
    }
}

impl Options {
    /// The tag expression a `.build.info` carries for this machine in
    /// `locale`: the one asked for, or another, see [`shipped_locale`].
    ///
    /// In Agent's form: `.build.info` must read as it writes it, or Agent marks
    /// the install unfinished and Battle.net will not start it. The `?`s select
    /// the same files.
    fn tag_column_for(&self, code: &ProductCode, locale: &str) -> String {
        crate::tact::productdb::agent_tags(
            &crate::standalone::platform_tags(code, self.cpu),
            self.region.as_str(),
            locale,
            &self.account_country,
            &self.geo_country,
        )
    }

    /// True when any option truncates the plan.
    pub fn limited(&self) -> bool {
        self.limit_archives.is_some() || self.limit_runs.is_some() || self.skip_loose
    }
}

/// The processor a client build is for. WoW's product config names both
/// (`tags_64bit`, `tags_arm64`) and an ARM binary, `Wow-ARM64.exe`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cpu {
    X86_64,
    Arm64,
}

impl Cpu {
    pub fn host() -> Self {
        match cfg!(target_arch = "aarch64") {
            true => Self::Arm64,
            false => Self::X86_64,
        }
    }

    /// The install and download manifests' architecture tag.
    pub fn tag(self) -> &'static str {
        match self {
            Self::X86_64 => "x86_64",
            Self::Arm64 => "arm64",
        }
    }
}

/// What the run is doing, as it happens.
#[derive(Debug, Clone)]
pub enum Event {
    Build {
        versions_name: String,
        build_config: String,
        archives: usize,
    },
    Encoding {
        entries: usize,
    },
    Manifests {
        download: usize,
        install: usize,
        unknown_tags: Vec<String>,
    },
    Wanted {
        files: usize,
        bytes: u64,
    },
    /// One step of the archive-index prelude; `done`/`total` count indices.
    Indices(Step),
    IndicesDone {
        cached: usize,
        downloaded: usize,
        bytes: u64,
    },
    /// The install root refused a file and its owner-write bit was added:
    /// a change to the user's directory, so it is reported.
    Repaired {
        dir: PathBuf,
    },
    /// Optional content this build offers, by tag name.
    Optional {
        names: Vec<String>,
    },
    Loose {
        files: usize,
    },
    Located {
        located: usize,
        wanted: usize,
    },
    Planned {
        requests: usize,
        files: usize,
        bytes: u64,
        padding: u64,
        already_present: usize,
        missing: usize,
    },
    /// Transfer progress, once per stored file: coalesce before redrawing.
    Progress(Progress),
    InstallFile {
        path: PathBuf,
        bytes: u64,
    },
    Extracted {
        files: usize,
        bytes: u64,
        unchanged: usize,
    },
    BuildInfo {
        path: PathBuf,
        version: String,
    },
    /// A pre-download finished: `version` is in the store, waiting for release.
    Staged {
        version: String,
    },
    ProductDb {
        path: PathBuf,
    },
    /// The product was merged into Agent's registry, so Battle.net lists it
    /// as installed without being asked to look for it.
    Registered {
        code: String,
    },
    /// The run finished short of a complete install, and why.
    Incomplete {
        reasons: Vec<String>,
    },
}

/// What a run achieved.
#[derive(Debug, Clone)]
pub struct Summary {
    pub outcome: download::Outcome,
    pub store: StoreSummary,
    /// Keys the plan could not locate in any archive or the file index.
    pub missing: usize,
    /// True only if this run produced a whole, launchable install, the same
    /// condition that gates `.build.info`.
    pub complete: bool,
    /// Why the run is not complete, each with the first cause where there is
    /// one, e.g. `3 files failed (first: connection reset)`. Empty when it is.
    pub reasons: Vec<String>,
    /// Present when `complete`; the version `.build.info` now names. `None`
    /// after a pre-download, which names none.
    pub version: Option<String>,
    /// The folder the game went into, and its binary's name when the product
    /// config said: what the front end records for the paths to use.
    pub flavor: String,
    pub executable: Option<String>,
}

impl Summary {
    /// A run stopped before it stored anything.
    pub fn cancelled(data_dir: PathBuf) -> Self {
        Self {
            outcome: download::Outcome { cancelled: true, ..Default::default() },
            store: StoreSummary { data_dir, archives: 0, files: 0, bytes: 0, indices: Vec::new() },
            missing: 0,
            complete: false,
            reasons: vec!["cancelled".to_owned()],
            version: None,
            flavor: String::new(),
            executable: None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    #[error(transparent)]
    Version(#[from] crate::tact::version::VersionError),

    #[error(transparent)]
    Cdn(#[from] crate::tact::cdn::CdnError),

    #[error(transparent)]
    Config(#[from] crate::tact::config::ConfigError),

    #[error(transparent)]
    Manifest(#[from] crate::tact::manifest::ManifestError),

    #[error(transparent)]
    Encoding(#[from] crate::tact::encoding::EncodingError),

    #[error(transparent)]
    Indices(#[from] crate::tact::indices::IndexError),

    #[error(transparent)]
    Archive(#[from] crate::tact::archive::ArchiveError),

    #[error(transparent)]
    Download(#[from] crate::tact::download::DownloadError),

    #[error(transparent)]
    Writer(#[from] crate::tact::writer::WriteError),

    #[error(transparent)]
    Storage(#[from] crate::tact::storage::StorageError),

    #[error(transparent)]
    BuildInfo(#[from] crate::buildinfo::BuildInfoError),

    #[error(transparent)]
    ProductDb(#[from] crate::tact::productdb::ProductDbError),

    #[error(transparent)]
    Staged(#[from] crate::tact::staged::StagedError),

    #[error("the {0} table is empty for this region")]
    EmptyTable(&'static str),

    #[error("Blizzard lists no build to pre-download in this region")]
    NothingStaged,

    #[error("the build config has no {0} manifest")]
    MissingManifest(&'static str),

    #[error("{code} has no {cpu} client")]
    NoClientFor { code: String, cpu: &'static str },

    /// Downloaded and extracted; only the bookkeeping failed. Its own variant,
    /// so the message says which file in the install root it was.
    #[error("{dir} will not accept new files, so this install cannot be finished")]
    Unwritable {
        dir: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("the download finished but {what} could not be updated")]
    Metadata {
        what: &'static str,
        #[source]
        source: crate::buildinfo::BuildInfoError,
    },

    #[error("i/o error at {path}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> InstallError + '_ {
    move |source| InstallError::Io { path: path.to_path_buf(), source }
}
