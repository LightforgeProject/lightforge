//! Blizzard's games that have a folder of their own: no flavour folders,
//! nothing shared with another game.
//!
//! Some are plain files, and the install manifest is the whole game. A file is
//! right when its MD5 is the manifest's, so a stopped download goes on, a
//! repair and an update are all the same run: [`install`].
//!
//! Others ([`Standalone::store`]) keep their data in a CASC store as World of
//! Warcraft does, and are downloaded as it is: [`crate::tact::install`].

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::buildinfo::{self, BuildInfo, BuildInfoError};
use crate::library::Library;
use crate::net::Http;
use crate::paths::Layout;
use crate::preflight::{games_running, GameProcess};
use crate::product::ProductCode;
use crate::tact::archive::FileIndex;
use crate::tact::cdn::Client;
use crate::tact::config::{BuildConfig, CdnConfig};
use crate::tact::download::{self, Arrived, Cancel, Catalog, InstallFile, InstallReport, Source};
use crate::tact::encoding::Encoding;
use crate::tact::indices::{IndexCache, Locations};
use crate::tact::install::{Cpu, InstallError};
use crate::tact::manifest::{InstallManifest, TagSet};
use crate::tact::productdb::agent_tags;
use crate::tact::storage::EKey;
use crate::tact::version::{self, Region};

/// What a game's product config says about it, kept here so that starting and
/// removing it needs no network. The config is held to this by a test.
#[derive(Debug, PartialEq, Eq)]
pub struct Standalone {
    code: &'static str,
    /// Battle.net's name for the install, which the game is told with `-uid`.
    pub uid: &'static str,
    /// What Blizzard starts it with, before that.
    pub arguments: &'static [&'static str],
    /// Its folder in a library.
    pub folder: &'static str,
    /// Where in that folder the install manifest's files go.
    pub subfolder: &'static str,
    /// Below the game's folder.
    pub executable: &'static str,
    /// The program that is the game, where the executable only starts it and
    /// ends.
    started: Option<&'static str>,
    /// What an uninstall deletes there. The rest is the player's.
    owned: &'static [&'static str],
    /// The player's own, inside what an uninstall deletes.
    kept: &'static [&'static str],
    /// Its data is in a CASC store of its own, not in plain files.
    pub store: bool,
    /// The folder of that store.
    data: &'static str,
    /// What its manifests call Windows, where that is not `Windows x86_64`.
    platform: Option<&'static str>,
    /// Its one account plays in the region the launcher names, not in the
    /// account's.
    regional: bool,
}

/// Only games that were tried: another one's config can ask for more.
const GAMES: &[Standalone] = &[
    Standalone {
        code: "w1r",
        uid: "w1r",
        arguments: &[],
        folder: "Warcraft I Remastered",
        subfolder: ".",
        executable: "x86/Warcraft.exe",
        started: None,
        owned: &["Data", "x86"],
        kept: &[],
        store: false,
        data: "Data",
        platform: None,
        regional: false,
    },
    Standalone {
        code: "hsb",
        uid: "hs_beta",
        arguments: &["-launch"],
        folder: "Hearthstone",
        subfolder: ".",
        executable: "Hearthstone.exe",
        started: None,
        owned: &[
            "Data", "DBF", "Hearthstone_Data", "Logs", "Mono", "MonoBleedingEdge", "Update", "Updates",
            "Strings", "webviewsupport.cef904430", "token_fetcher", "Imprint", ".agent.db", ".build.db",
            ".patch.result", "battle.net.dll", "bnet_client.log", "client.config", "ConnectLog.txt",
            "Hearthstone Beta Launcher.exe", "Hearthstone Launcher.exe", "Hearthstone.exe", "Hearthstone.mfil",
            "Hearthstone.tfil", "Launcher.db", "manifest-achieves.csv", "manifest-cards.csv", "metadata.blob",
            "msvcp100.dll", "msvcp140.dll", "msvcr100.dll", "streaming.config", "UnityPlayer.dll",
            "UnityPlayer_Symbols.pdb", "ucrtbase.dll", "api-ms-win-crt-utility-l1-1-0.dll",
            "api-ms-win-crt-time-l1-1-0.dll", "api-ms-win-crt-convert-l1-1-0.dll",
            "api-ms-win-crt-math-l1-1-0.dll", "api-ms-win-crt-filesystem-l1-1-0.dll",
            "api-ms-win-crt-locale-l1-1-0.dll", "api-ms-win-crt-string-l1-1-0.dll",
            "api-ms-win-crt-stdio-l1-1-0.dll", "api-ms-win-crt-runtime-l1-1-0.dll",
            "api-ms-win-crt-environment-l1-1-0.dll", "api-ms-win-crt-heap-l1-1-0.dll",
            "vcruntime140_clr0400.dll", "vcruntime140.dll", "msvcp140_1.dll", "msvcp140_2.dll",
            // Installed since, and missing from the config's own list.
            "D3D12", "vcruntime140_1.dll",
        ],
        kept: &[],
        store: false,
        data: "Data",
        platform: None,
        regional: false,
    },
    Standalone {
        code: "osi",
        uid: "osi",
        arguments: &[],
        folder: "Diablo II Resurrected",
        subfolder: ".",
        executable: "D2R.exe",
        started: None,
        owned: &[
            "Data",
            "BlizzardError.exe",
            "Diablo II Resurrected Launcher.exe",
            "D2R.exe",
            "BlizzardError.log",
            "blz-log.txt",
            "d3d12.dll",
            "dxilconv7.dll",
            "nvngx_dlss.dll",
            // Installed since 3.4, and missing from the config's own list.
            "D2R_loader.dll",
        ],
        kept: &[],
        store: true,
        data: "Data",
        platform: None,
        regional: true,
    },
    Standalone {
        code: "fenris",
        uid: "fenris",
        arguments: &["-nostreamline", "-sso", "-launch"],
        folder: "Diablo IV",
        subfolder: ".",
        executable: "Diablo IV.exe",
        started: None,
        owned: &[
            "BlizzardBrowser", "BlizzardError", "D3D12", "Data", "GPUCache", "bink2w64.dll", "BuildRevision.txt",
            "CUESDK.x64_2015.dll", "curl-ca-bundle.crt", "d3d12on7.dll", "Diablo IV.exe", "Diablo IV Launcher.exe",
            "dstorage.dll", "dstoragecore.dll", "dxilconv7.dll", "FenrisDebug.txt", "GFSDK_Aftermath_Lib.x64.dll",
            "icudt49.dll", "icudt67l.dat", "icuin49.dll", "icuuc49.dll", "igxess.dll", "libxess.dll", "msvcp100.dll",
            "msvcp140.dll", "msvcp140_1.dll", "msvcp140_2.dll", "msvcp140_codecvt_ids.dll", "msvcr100.dll",
            "nvngx_dlss.dll", "nvngx_dlssg.dll", "ortp_x64.dll", "sl.common.dll", "sl.dlss.dll", "sl.dlss_g.dll",
            "sl.interposer.dll", "sl.reflex.dll", "Tolk.dll", "vcruntime140.dll", "vcruntime140_1.dll", "vivoxsdk.dll",
            "vivoxsdk_x64.dll", "XeFX.dll", "XeFX_Loader.dll",
            // Installed by 3.3, and missing from the config's own list.
            "amd_fidelityfx_framegeneration_dx12.dll", "amd_fidelityfx_loader_dx12.dll",
            "amd_fidelityfx_upscaler_dx12.dll", "Diablo4Attributions_ADDITIVE_THIRD_PARTY_LICENSES.txt",
            "diablo_iv_loader.dll", "icudt71l.dat", "libxell.dll", "libxess_fg.dll", "sl.pcl.dll",
            "xess_sdk_license.txt",
        ],
        kept: &[],
        store: true,
        data: "Data",
        platform: None,
        // One world for all regions: its account says `GLOBAL`, and so does the launcher.
        regional: false,
    },
    Standalone {
        code: "d3",
        uid: "diablo3",
        arguments: &["-launch"],
        folder: "Diablo III",
        subfolder: ".",
        executable: "x64/Diablo III64.exe",
        started: None,
        owned: &[
            "Bnet", "Data", "Data_D3", "InspectorReporter", "Logs", "Updates", "x64", "Scene", "Versions",
            "Diablo III.mfil", "Diablo III.pfil", "Diablo III.tfil", "D3Debug.txt", ".agent.db", ".build.db",
            ".patch.result", "Launcher.db", "SetupWin.mpq", "Diablo III.exe", "Diablo III Launcher.exe",
            "Diablo III Public Test Launcher.exe", "BattlenetAccount.url", "fmodex.dll", "icudt49.dll",
            "icuin49.dll", "icuuc49.dll", "icudt44.dll", "icuin44.dll", "icuuc44.dll", "ijl15.dll",
            "Manual.url", "Microsoft.VC90.CRT.manifest", "msvcp90.dll", "msvcr90.dll", "msvcp100.dll",
            "msvcr100.dll", "msvcp110.dll", "msvcr110.dll", "api-ms-win-core-console-l1-1-0.dll",
            "api-ms-win-core-datetime-l1-1-0.dll", "api-ms-win-core-debug-l1-1-0.dll",
            "api-ms-win-core-errorhandling-l1-1-0.dll", "api-ms-win-core-file-l1-1-0.dll",
            "api-ms-win-core-file-l1-2-0.dll", "api-ms-win-core-file-l2-1-0.dll",
            "api-ms-win-core-handle-l1-1-0.dll", "api-ms-win-core-heap-l1-1-0.dll",
            "api-ms-win-core-interlocked-l1-1-0.dll", "api-ms-win-core-libraryloader-l1-1-0.dll",
            "api-ms-win-core-localization-l1-2-0.dll", "api-ms-win-core-memory-l1-1-0.dll",
            "api-ms-win-core-namedpipe-l1-1-0.dll", "api-ms-win-core-processenvironment-l1-1-0.dll",
            "api-ms-win-core-processthreads-l1-1-0.dll", "api-ms-win-core-processthreads-l1-1-1.dll",
            "api-ms-win-core-profile-l1-1-0.dll", "api-ms-win-core-rtlsupport-l1-1-0.dll",
            "api-ms-win-core-string-l1-1-0.dll", "api-ms-win-core-synch-l1-1-0.dll",
            "api-ms-win-core-synch-l1-2-0.dll", "api-ms-win-core-sysinfo-l1-1-0.dll",
            "api-ms-win-core-timezone-l1-1-0.dll", "api-ms-win-core-util-l1-1-0.dll",
            "api-ms-win-crt-conio-l1-1-0.dll", "api-ms-win-crt-convert-l1-1-0.dll",
            "api-ms-win-crt-environment-l1-1-0.dll", "api-ms-win-crt-filesystem-l1-1-0.dll",
            "api-ms-win-crt-heap-l1-1-0.dll", "api-ms-win-crt-locale-l1-1-0.dll",
            "api-ms-win-crt-math-l1-1-0.dll", "api-ms-win-crt-multibyte-l1-1-0.dll",
            "api-ms-win-crt-private-l1-1-0.dll", "api-ms-win-crt-process-l1-1-0.dll",
            "api-ms-win-crt-runtime-l1-1-0.dll", "api-ms-win-crt-stdio-l1-1-0.dll",
            "api-ms-win-crt-string-l1-1-0.dll", "api-ms-win-crt-time-l1-1-0.dll",
            "api-ms-win-crt-utility-l1-1-0.dll", "concrt140.dll", "CUESDK_2015.dll", "icudt57.dll",
            "icuin57.dll", "icuuc57.dll", "msvcp140.dll", "ucrtbase.dll", "vcruntime140.dll",
            "TechSupport.url",
        ],
        kept: &[],
        store: true,
        data: "Data",
        platform: None,
        // It has an account in every region, of which the web site lists only the US one.
        regional: true,
    },
    Standalone {
        code: "w3",
        uid: "w3",
        arguments: &["-launch"],
        folder: "Warcraft III",
        subfolder: "_retail_",
        executable: "_retail_/x86_64/Warcraft III.exe",
        started: None,
        owned: &[
            "Data", "Warcraft III Launcher.exe",
            // Battle.net's own, where it did the install.
            ".battle.net", ".patch.result", ".product.db", "Launcher.db",
            "_retail_/.flavor.info", "_retail_/x86", "_retail_/x86_64",
        ],
        kept: &[],
        store: true,
        data: "Data",
        platform: None,
        regional: false,
    },
    Standalone {
        code: "hero",
        uid: "heroes",
        // The first is what its config has for a start with a sign-in.
        arguments: &["-sso=1", "-launch"],
        folder: "Heroes of the Storm",
        subfolder: ".",
        executable: "Support64/HeroesSwitcher_x64.exe",
        started: Some("HeroesOfTheStorm_x64.exe"),
        owned: &[
            "HeroesData", "Mods", "Support", "Support64", "Versions", ".agent.db", ".patch.result", ".build.db",
            "Heroes of the Storm.exe", "Blizzard All-Stars.exe", "Blizzard All-Stars Editor.exe", "Launcher.db",
            "maps/Heroes/(10)TryMeMode.StormMap", "SetupWin.mpq",
        ],
        kept: &[],
        store: true,
        data: "HeroesData",
        platform: None,
        // Its progress is kept per region, as Diablo III's.
        regional: true,
    },
    Standalone {
        code: "w2r",
        uid: "w2r",
        arguments: &[],
        folder: "Warcraft II Remastered",
        subfolder: ".",
        executable: "x86/Warcraft II.exe",
        started: None,
        owned: &["Data", "x86"],
        kept: &[],
        store: false,
        data: "Data",
        platform: None,
        regional: false,
    },
    Standalone {
        code: "pro",
        uid: "prometheus",
        arguments: &[],
        folder: "Overwatch",
        subfolder: "_retail_",
        executable: "_retail_/Overwatch.exe",
        started: None,
        owned: &[
            "data", "Overwatch Launcher.exe", ".patch.result", ".product.db", "Launcher.db",
            "_retail_/.flavor.info", "_retail_/.build.db", "_retail_/BlizzardBrowser", "_retail_/D3D12",
            "_retail_/ErrorReporting", "_retail_/GPUCache", "_retail_/Manifest", "_retail_/WebBrowserProxy",
            "_retail_/cache", "_retail_/prism", "_retail_/sl", "_retail_/GameClientApp.exe",
            "_retail_/Overwatch.exe", "_retail_/Overwatch Launcher.exe", "_retail_/Overwatch_loader.dll",
            "_retail_/amd_fidelityfx_framegeneration_dx12.dll", "_retail_/amd_fidelityfx_loader_dx12.dll",
            "_retail_/amd_fidelityfx_upscaler_dx12.dll", "_retail_/bink2w64.dll", "_retail_/ca-bundle.crt",
            "_retail_/libxess.dll", "_retail_/nvngx_dlss.dll", "_retail_/ortp_x64.dll", "_retail_/pso.list",
            "_retail_/vivoxsdk.dll", "_retail_/vivoxsdk_x64.dll",
        ],
        kept: &[],
        store: true,
        data: "data/casc",
        platform: Some("TPWin SPWin DevReg EExt DX11 DX12"),
        // Battle.net's log signs it in as `Pro:retail region=EU`.
        regional: true,
    },
    Standalone {
        code: "s2",
        uid: "s2",
        // As Heroes of the Storm.
        arguments: &["-sso=1", "-launch"],
        folder: "StarCraft II",
        subfolder: ".",
        executable: "Support64/SC2Switcher_x64.exe",
        started: Some("SC2_x64.exe"),
        owned: &[
            "Battle.net", "Campaigns", "Interfaces", "Logs", "Mods/Core.SC2Mod", "Mods/Liberty.SC2Mod",
            "Mods/LibertyMulti.SC2Mod", "Mods/Swarm.SC2Mod", "Mods/SwarmMulti.SC2Mod", "Mods/War3.SC2Mod",
            "Mods/War3Data.SC2Mod", "Mods/War3Multi.SC2Mod", "SC2Data", "Support", "Support64", "Temp", "Updates",
            "Versions", "Starcraft II.mfil", "StarCraft II.tfil", "StarCraft II.exe", "StarCraft II Beta.exe",
            "StarCraft II Public Test.exe", "StarCraft II Editor.exe", "StarCraft II Editor_x64.exe",
            "Mods/Challenges.SC2Mod", "Mods/Streamlined.SC2Interface", "Mods/Split_1v1.SC2Interface",
            "Mods/WCS_2.0.SC2Interface", "Mods/WCS_2.2.SC2Interface", ".agent.db", ".build.db", ".patch.result",
            "Launcher.db", "SetupWin.mpq",
        ],
        kept: &[],
        store: true,
        data: "SC2Data",
        platform: None,
        regional: true,
    },
    Standalone {
        code: "s1",
        uid: "s1",
        arguments: &["-launch"],
        folder: "StarCraft",
        subfolder: ".",
        executable: "x86_64/StarCraft.exe",
        started: None,
        owned: &[
            "Assets", "Maps", "StarEditHelp", "cef", "Data", "locales", "ShadersGLSL", "Telemetry", "ShadersHLSL",
            "x86", "x86_64", "BlizzardError.exe", "BrooDat.mpq", "BroodWar.mpq", "ClientSdk.dll",
            "ClientSdkFirewallHelper.exe", "ClientSdkMDNSHost.exe", "D3DX9_42.dll", "D3DCompiler_42.dll",
            "EditLocal.dll", "Launcher.db", "License.html", "License.txt", "Local.dll", "Release Notes.txt",
            "Riched20.dll", "SEditDEU.loc", "SEditENU.loc", "SEditESP.loc", "SEditFRA.loc", "SEditITA.loc",
            "SEditPTB.loc", "SEditPTG.loc", "StarCraft Launcher.exe", "StarCraft Manual.pdf", "StarCraft.exe",
            "StarDat.mpq", "StarEdit.exe", "Starcraft.mpq", "SystemSurvey.exe", "patch_rt.mpq", "patch_ed.mpq",
            "storm.dll", "BlizzardPrepatch.exe", "msvcr120.dll", "msvcp120.dll", "bncache.dat", "BnetLog.txt",
            "bnupdate.log", "bnupdate.exe", "StarCraft Install Log.html", "InstCC.exe", "noboot.dat",
            "scr-gameLimitsLog.txt",
        ],
        // Blizzard's own uninstall deletes the last: maps other players sent.
        kept: &["Maps/save", "Maps/replays", "Maps/download"],
        store: true,
        data: "Data",
        // Without the last, the files for internet cafes come too.
        platform: Some("Windows x86_64 noigr"),
        regional: false,
    },
    Standalone {
        code: "anbs",
        uid: "anbs",
        arguments: &["--dx11", "--sound-api=wwise", "--start=Python"],
        folder: "Diablo Immortal",
        subfolder: ".",
        executable: "Engine/Binaries/Win64/DiabloImmortal.exe",
        started: None,
        owned: &["BlizzardBrowser", "Data", "Engine", "LocalData", "Package", "Diablo Immortal Launcher.exe"],
        kept: &[],
        store: false,
        data: "Data",
        platform: None,
        regional: false,
    },
];

pub fn of(code: &ProductCode) -> Option<&'static Standalone> {
    GAMES.iter().find(|game| game.code == code.as_str())
}

/// The product codes of the standalone games.
pub fn codes() -> Vec<String> {
    GAMES.iter().map(|game| game.code.to_owned()).collect()
}

/// The CDN's code for a standalone game that Battle.net has under another.
pub fn cdn_code(code: &ProductCode) -> Option<ProductCode> {
    let game = GAMES.iter().find(|game| game.uid == code.as_str() && game.uid != game.code)?;
    Some(ProductCode::from(game.code.to_owned()))
}

/// Whether `code` is a standalone game without a CASC store.
pub fn is_plain_files(code: &ProductCode) -> bool {
    of(code).is_some_and(|game| !game.store)
}

/// The tags that say which platform's files of `code` to install.
pub fn platform_tags(code: &ProductCode, cpu: Cpu) -> String {
    of(code).and_then(|game| game.platform).map_or_else(|| format!("Windows {}", cpu.tag()), str::to_owned)
}

/// The config with the keys to the encrypted part of `code`'s `build`.
pub fn key_ring<'a>(code: &ProductCode, build: &'a version::Version) -> Option<&'a str> {
    of(code).and(build.key_ring.as_deref())
}

/// The folder in an install that `code`'s CASC store is in.
pub fn data_dir(code: &ProductCode) -> &'static str {
    of(code).map_or("Data", |game| game.data)
}

/// [`data_dir`] of whichever game is in `install`.
pub fn data_dir_in(install: &Path) -> PathBuf {
    let own = GAMES.iter().map(|game| game.data).find(|data| *data != "Data" && install.join(data).is_dir());
    install.join(own.unwrap_or("Data"))
}

/// The standalone games that have a folder in `library`, whoever put it there.
pub fn folders_in(library: &Library) -> Vec<(&'static Standalone, PathBuf)> {
    GAMES
        .iter()
        .map(|game| (game, library.games().join(game.folder)))
        .filter(|(_, folder)| folder.is_dir())
        .collect()
}

/// The `.build.info` of the build an unfinished update replaces, kept for
/// which files that one had.
const REPLACED: &str = ".lightforge-replaced";

/// A build on the CDN, and where each of its files is.
pub struct Build {
    pub remote: version::Version,
    pub files: usize,
    pub bytes: u64,
    client: Client,
    located: Vec<InstallFile>,
    paths: HashSet<PathBuf>,
    cdn: version::Cdn,
    tag_column: String,
}

/// How big a game is, without looking up where its files are.
pub struct Size {
    pub remote: version::Version,
    pub files: usize,
    pub bytes: u64,
}

pub async fn size(http: &Http, code: &ProductCode, region: Region) -> Result<Size, InstallError> {
    let (remote, cdn) = served(http, code, region).await?;
    let client = Client::from_cdn(&cdn)?;
    let build = BuildConfig::parse(&client.fetch_config(http, &remote.build_config).await?)?;
    let manifest = install_manifest(http, &client, &build).await?;
    let entries = manifest.select(&TagSet::parse(&tag_column(region, "enUS")));
    Ok(Size { files: entries.len(), bytes: entries.iter().map(|entry| u64::from(entry.size)).sum(), remote })
}

async fn served(http: &Http, code: &ProductCode, region: Region) -> Result<(version::Version, version::Cdn), InstallError> {
    let versions = version::versions(http, region, code.as_str()).await?;
    let remote =
        version::for_region(&versions, region, |v| &v.region).cloned().ok_or(InstallError::EmptyTable("versions"))?;
    Ok((remote, cdn(http, code, region).await?))
}

fn tag_column(region: Region, locale: &str) -> String {
    agent_tags("Windows x86_64", region.as_str(), locale, "", "")
}

/// The build `region` serves now, and where its files are. Fetches manifests
/// only.
pub async fn latest(http: &Http, code: &ProductCode, region: Region, locale: &str) -> Result<Build, InstallError> {
    let (remote, cdn) = served(http, code, region).await?;
    let client = Client::from_cdn(&cdn)?;

    let build = BuildConfig::parse(&client.fetch_config(http, &remote.build_config).await?)?;
    let cdn_config = CdnConfig::parse(&client.fetch_config(http, &remote.cdn_config).await?)?;
    let encoding_key = build.encoding.ekey.ok_or(InstallError::MissingManifest("encoding"))?;
    let encoding = Encoding::parse(&client.fetch_loose(http, &encoding_key, &build.encoding.ckey).await?)?;
    let manifest = install_manifest(http, &client, &build).await?;

    let tag_column = tag_column(region, locale);
    let entries = manifest.select(&TagSet::parse(&tag_column));
    let wanted: HashSet<EKey> = entries.iter().filter_map(|entry| encoding.ekey_for(&entry.ckey)).collect();

    // Two small indices: not worth a cache beside the game.
    let dir = tempfile::tempdir().map_err(|source| InstallError::Io { path: std::env::temp_dir(), source })?;
    let mut locations = Locations::default();
    IndexCache::new(dir.path())
        .ensure(http, &client, &cdn_config.archive_indices(), 8, |_| {}, |index| {
            locations.absorb(&index, &wanted);
        })
        .await?;
    let loose = match &cdn_config.file_index {
        Some(hash) => client.fetch_index(http, hash, cdn_config.file_index_size, FileIndex::parse).await?.1,
        None => FileIndex::default(),
    };

    Ok(Build {
        files: entries.len(),
        bytes: entries.iter().map(|entry| u64::from(entry.size)).sum(),
        paths: entries.iter().filter_map(|entry| entry.relative_path()).collect(),
        located: download::locate_install(
            &entries,
            Catalog { encoding: &encoding, locations: &locations, loose: &loose },
        ),
        client,
        remote,
        cdn,
        tag_column,
    })
}

async fn cdn(http: &Http, code: &ProductCode, region: Region) -> Result<version::Cdn, InstallError> {
    let cdns = version::cdns(http, region, code.as_str()).await?;
    version::for_region(&cdns, region, |c| &c.name).cloned().ok_or(InstallError::EmptyTable("cdns"))
}

async fn install_manifest(http: &Http, client: &Client, build: &BuildConfig) -> Result<InstallManifest, InstallError> {
    let pair = build.install.ok_or(InstallError::MissingManifest("install"))?;
    let ekey = pair.ekey.ok_or(InstallError::MissingManifest("install"))?;
    Ok(InstallManifest::parse(&client.fetch_loose(http, &ekey, &pair.ckey).await?)?)
}

/// Make `dest` hold `build`, fetching only what is missing or different.
/// `.build.info` is written last, and only when every file is there. `on_file`
/// hears of every file, and of the parts of large ones.
pub async fn install(
    http: &Http,
    dest: &Path,
    code: &ProductCode,
    build: &Build,
    options: &download::Options,
    cancel: &Cancel,
    on_file: impl FnMut(Arrived<'_>),
) -> Result<InstallReport, InstallError> {
    crate::paths::ensure_writable(dest)
        .map_err(|source| InstallError::Unwritable { dir: dest.to_path_buf(), source })?;
    // A half-updated game must not read as installed: its files are of two builds.
    let info_path = dest.join(".build.info");
    let other_build = BuildInfo::load(&info_path)
        .is_ok_and(|info| info.get(code, buildinfo::COL_BUILD_KEY).is_ok_and(|key| key != build.remote.build_config));
    let replaced = dest.join(REPLACED);
    if other_build {
        std::fs::rename(&info_path, &replaced).map_err(|source| InstallError::Io { path: info_path, source })?;
    }
    let source = Source { http, client: &build.client };
    let report = download::extract_install(source, &build.located, dest, options, cancel, on_file).await?;
    if report.is_complete() {
        record(dest, code, build).map_err(|source| InstallError::Metadata { what: ".build.info", source })?;
        if replaced.is_file() {
            // The game is up to date without it: only disk space is lost.
            if let Err(e) = drop_leftovers(http, dest, code, build, &replaced).await {
                tracing::warn!("{code}: files of the replaced build stay: {}", crate::error::chain(&e));
            }
            let _ = std::fs::remove_file(&replaced);
        }
    }
    tracing::info!(
        "{code} {} into {}: {} files fetched, {} already right, {} failed, cancelled={}",
        build.remote.versions_name,
        dest.display(),
        report.written.len(),
        report.unchanged,
        report.failed.len(),
        report.cancelled,
    );
    Ok(report)
}

/// Delete the files that came with the build in `replaced` and are not in
/// `build`.
async fn drop_leftovers(
    http: &Http,
    dest: &Path,
    code: &ProductCode,
    build: &Build,
    replaced: &Path,
) -> Result<(), InstallError> {
    let info = BuildInfo::load(replaced)?;
    let config = BuildConfig::parse(&build.client.fetch_config(http, info.get(code, buildinfo::COL_BUILD_KEY)?).await?)?;
    let manifest = install_manifest(http, &build.client, &config).await?;
    let gone = leftovers(&manifest, &TagSet::parse(info.get(code, "Tags")?), &build.paths);
    let deleted = gone.iter().filter(|path| std::fs::remove_file(dest.join(path)).is_ok()).count();
    tracing::info!("{code}: {deleted} files of the replaced build deleted");
    Ok(())
}

fn leftovers(old: &InstallManifest, tags: &TagSet, kept: &HashSet<PathBuf>) -> Vec<PathBuf> {
    // A file whose name only changed case was written over the old one.
    let folded = |path: &Path| path.to_string_lossy().to_ascii_lowercase();
    let kept: HashSet<String> = kept.iter().map(|path| folded(path)).collect();
    let paths = old.select(tags).into_iter().filter_map(|entry| entry.relative_path());
    paths.filter(|path| !kept.contains(&folded(path))).collect()
}

fn record(dest: &Path, code: &ProductCode, build: &Build) -> Result<(), BuildInfoError> {
    // Always afresh: no other product has a row here.
    let mut info = BuildInfo::with_default_schema();
    info.set_product(
        code,
        &[
            ("Branch", &build.remote.region),
            ("Active", "1"),
            ("Build Key", &build.remote.build_config),
            ("CDN Key", &build.remote.cdn_config),
            ("CDN Path", &build.cdn.path),
            ("CDN Hosts", &build.cdn.hosts.join(" ")),
            ("CDN Servers", &build.cdn.servers.join(" ")),
            ("Tags", &build.tag_column),
            ("Version", &build.remote.versions_name),
        ],
    )?;
    info.save(dest.join(".build.info"))
}

/// What a check of an install against its own build found.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Check {
    pub files: usize,
    pub missing: Vec<String>,
    pub damaged: Vec<String>,
}

impl Check {
    pub fn is_healthy(&self) -> bool {
        self.missing.is_empty() && self.damaged.is_empty()
    }
}

/// Hash every file of the build `.build.info` names, which can be older than
/// the latest.
pub async fn verify(http: &Http, dest: &Path, code: &ProductCode, region: Region) -> Result<Check, InstallError> {
    let info = BuildInfo::load(dest.join(".build.info"))?;
    let client = Client::from_cdn(&cdn(http, code, region).await?)?;
    let build_key = info.get(code, buildinfo::COL_BUILD_KEY)?;
    let build = BuildConfig::parse(&client.fetch_config(http, build_key).await?)?;
    let manifest = install_manifest(http, &client, &build).await?;
    let dest = dest.join(of(code).map_or(".", |game| game.subfolder));
    Ok(check(&dest, &manifest, &TagSet::parse(info.get(code, "Tags")?)))
}

fn check(dest: &Path, manifest: &InstallManifest, tags: &TagSet) -> Check {
    let mut check = Check::default();
    for entry in manifest.select(tags) {
        check.files += 1;
        match download::is_right_on_disk(dest, entry) {
            Some(true) => {}
            Some(false) => check.damaged.push(entry.path.clone()),
            None => check.missing.push(entry.path.clone()),
        }
    }
    check
}

/// A region as the games write it. Korea's servers are all of Asia's.
pub fn region_name(region: Region) -> &'static str {
    match region {
        Region::Us => "US",
        Region::Eu => "EU",
        Region::Kr | Region::Cn | Region::Tw | Region::Sg => "KR",
    }
}

/// What removing the game from `dest` deletes, and how much that frees.
#[derive(Debug, PartialEq, Eq)]
pub struct Removal {
    pub paths: Vec<PathBuf>,
    pub bytes: u64,
}

impl Standalone {
    /// The file name the running game goes by.
    pub fn process(&self) -> &'static str {
        self.started.unwrap_or_else(|| self.executable.rsplit('/').next().unwrap_or(self.executable))
    }

    /// The game's process in the prefix, while it is up.
    pub fn running(&self, layout: &Layout) -> Option<GameProcess> {
        games_running(layout).into_iter().find(|running| running.name.eq_ignore_ascii_case(self.process()))
    }

    /// Whether the executable ends once the game itself is up.
    pub fn is_started_by_another(&self) -> bool {
        self.started.is_some()
    }

    /// The region to sign in to, `None` for the account's own.
    pub fn play_region(&self, configured: Region) -> Option<&'static str> {
        self.regional.then(|| region_name(configured))
    }

    /// `name` below `dest`, or what is in it when some of that is the player's.
    fn without_kept(&self, dest: &Path, name: &str) -> Vec<PathBuf> {
        let folder = dest.join(name);
        let kept: Vec<PathBuf> = self.kept.iter().map(|path| dest.join(path)).collect();
        if !kept.iter().any(|path| path.starts_with(&folder)) {
            return vec![folder];
        }
        let inside = std::fs::read_dir(&folder).into_iter().flatten().flatten().map(|entry| entry.path());
        // The game is a Windows program, and those mix case.
        let is_kept = |path: &PathBuf| kept.iter().any(|kept| kept.as_os_str().eq_ignore_ascii_case(path));
        inside.filter(|path| !is_kept(path)).collect()
    }

    /// Touches nothing. An unfinished download has no `.build.info`, so the
    /// caller vouches for `dest` being this game's.
    pub fn plan_removal(&self, dest: &Path) -> Removal {
        let paths: Vec<PathBuf> = self
            .owned
            .iter()
            .chain(&[".build.info", REPLACED, crate::tact::staged::FILE])
            .flat_map(|name| self.without_kept(dest, name))
            .filter(|path| path.symlink_metadata().is_ok())
            .collect();
        let bytes = paths.iter().map(|path| crate::fsutil::entry_size(path)).sum();
        Removal { paths, bytes }
    }
}

/// Delete what `removal` lists, then the folders that leaves empty, `dest` too.
pub fn remove(dest: &Path, removal: &Removal) -> Result<(), InstallError> {
    for path in &removal.paths {
        let deleted = match path.symlink_metadata() {
            Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(path),
            _ => std::fs::remove_file(path),
        };
        deleted.map_err(|source| InstallError::Io { path: path.clone(), source })?;
    }
    // Fails on a folder with something of the player's in it, as it should.
    for folder in removal.paths.iter().filter_map(|path| path.parent()).chain([dest]) {
        let _ = std::fs::remove_dir(folder);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn w1r() -> &'static Standalone {
        of(&ProductCode::from("w1r".to_owned())).unwrap()
    }

    /// `w1r` as the EU CDN served it on 2026-12-24.
    #[test]
    fn warcraft_1_is_what_its_product_config_says() {
        let config: Value = serde_json::from_str(include_str!("../tests/fixtures/product-config/w1r.json")).unwrap();
        let text = |pointer: &str| config.pointer(pointer).and_then(Value::as_str).unwrap();
        assert_eq!(text("/all/config/update_method"), "containerless ngdp");
        assert_eq!(text("/all/config/form/game_dir/dirname"), w1r().folder);
        assert_eq!(text("/platform/win/config/binaries/game/relative_path"), w1r().executable);
        let deleted = config
            .pointer("/platform/win/config/uninstall")
            .and_then(Value::as_array)
            .unwrap()
            .iter()
            .find_map(|step| step.pointer("/delete_folder/relative_paths"))
            .unwrap();
        assert_eq!(deleted, &serde_json::json!(w1r().owned));
    }

    /// `osi` as the EU CDN served it on 2026-12-24.
    #[test]
    fn diablo_2_is_what_its_product_config_says() {
        let game = of(&ProductCode::from("osi".to_owned())).unwrap();
        let config: Value = serde_json::from_str(include_str!("../tests/fixtures/product-config/osi.json")).unwrap();
        let text = |pointer: &str| config.pointer(pointer).and_then(Value::as_str).unwrap();
        assert_eq!(text("/all/config/update_method"), "ngdp");
        assert_eq!(text("/all/config/data_dir"), "Data/");
        assert_eq!(text("/all/config/form/game_dir/dirname"), game.folder);
        assert_eq!(text("/platform/win/config/binaries/game/relative_path"), game.executable);
        let steps = config.pointer("/platform/win/config/uninstall").and_then(Value::as_array).unwrap();
        for list in ["/delete_folder/relative_paths", "/delete_file/relative_paths"] {
            let deleted = steps.iter().find_map(|step| step.pointer(list)).and_then(Value::as_array).unwrap();
            assert!(deleted.iter().all(|path| game.owned.contains(&path.as_str().unwrap())), "{list}");
        }
    }

    /// `fenris` as the US CDN served it on 2026-12-25.
    #[test]
    fn diablo_4_is_what_its_product_config_says() {
        let game = of(&ProductCode::from("fenris".to_owned())).unwrap();
        let config: Value = serde_json::from_str(include_str!("../tests/fixtures/product-config/fenris.json")).unwrap();
        let text = |pointer: &str| config.pointer(pointer).and_then(Value::as_str).unwrap();
        assert_eq!(text("/all/config/update_method"), "ngdp");
        assert_eq!(text("/all/config/data_dir"), "Data/");
        assert_eq!(text("/all/config/form/game_dir/dirname"), game.folder);
        assert_eq!(text("/platform/win/config/binaries/game/relative_path"), game.executable);
        let arguments = config.pointer("/platform/win/config/binaries/game/launch_arguments").unwrap();
        assert_eq!(arguments, &serde_json::json!(game.arguments));
        let steps = config.pointer("/platform/win/config/uninstall").and_then(Value::as_array).unwrap();
        for list in ["/delete_folder/relative_paths", "/delete_file/relative_paths"] {
            let deleted = steps.iter().find_map(|step| step.pointer(list)).and_then(Value::as_array).unwrap();
            for path in deleted.iter().map(|path| path.as_str().unwrap()) {
                // Old logs, by pattern. They stay.
                assert!(path == "_FenrisDebug-*" || game.owned.contains(&path), "{path}");
            }
        }
    }

    /// `d3` as the EU CDN served it on 2026-12-25.
    #[test]
    fn diablo_3_is_what_its_product_config_says() {
        let game = of(&ProductCode::from("d3".to_owned())).unwrap();
        let config: Value = serde_json::from_str(include_str!("../tests/fixtures/product-config/d3.json")).unwrap();
        let text = |pointer: &str| config.pointer(pointer).and_then(Value::as_str).unwrap();
        assert_eq!(text("/all/config/update_method"), "ngdp");
        assert_eq!(text("/all/config/form/game_dir/dirname"), game.folder);
        assert_eq!(text("/platform/win/config/binaries/game/relative_path_64"), game.executable);
        let arguments = config.pointer("/platform/win/config/binaries/game/launch_arguments").unwrap();
        assert_eq!(arguments, &serde_json::json!(game.arguments));
        let steps = config.pointer("/platform/win/config/uninstall").and_then(Value::as_array).unwrap();
        for list in steps.iter().flat_map(|step| [step.get("delete_folder"), step.get("delete_file")]).flatten() {
            for path in list["relative_paths"].as_array().unwrap().iter().map(|path| path.as_str().unwrap()) {
                assert!(list["root"] != "%game%" || path == ".build.info" || game.owned.contains(&path), "{path}");
            }
        }
    }

    /// `w3` as the EU CDN served it on 2026-12-25. Most of what its config
    /// deletes is from versions before the store.
    #[test]
    fn warcraft_3_is_what_its_product_config_says() {
        let game = of(&ProductCode::from("w3".to_owned())).unwrap();
        let config: Value = serde_json::from_str(include_str!("../tests/fixtures/product-config/w3.json")).unwrap();
        let text = |pointer: &str| config.pointer(pointer).and_then(Value::as_str).unwrap();
        assert_eq!(text("/all/config/update_method"), "ngdp");
        assert_eq!(text("/all/config/shared_container_default_subfolder"), game.subfolder);
        assert_eq!(text("/platform/win/config/form/game_dir/dirname"), game.folder);
        let executable = text("/platform/win/config/binaries/game/relative_path");
        assert_eq!(format!("{}/{executable}", game.subfolder), game.executable);
        let arguments = config.pointer("/platform/win/config/binaries/game/launch_arguments").unwrap();
        assert_eq!(arguments, &serde_json::json!(game.arguments));
        for folder in config.pointer("/platform/win/config/shared_container_delete_list").unwrap().as_array().unwrap() {
            assert!(game.owned.contains(&format!("{}/{}", game.subfolder, folder.as_str().unwrap()).as_str()));
        }
    }

    /// `hero` as the US CDN served it on 2026-12-25.
    #[test]
    fn heroes_is_what_its_product_config_says() {
        let game = of(&ProductCode::from("hero".to_owned())).unwrap();
        let config: Value = serde_json::from_str(include_str!("../tests/fixtures/product-config/hero.json")).unwrap();
        let text = |pointer: &str| config.pointer(pointer).and_then(Value::as_str).unwrap();
        assert_eq!(text("/all/config/update_method"), "ngdp");
        assert_eq!(text("/all/config/data_dir"), format!("{}/", game.data));
        assert_eq!(text("/all/config/form/game_dir/dirname"), game.folder);
        assert_eq!(text("/platform/win/config/binaries/game/relative_path"), game.executable);
        assert!(text("/platform/win/config/binaries/game/regex").contains("HeroesOfTheStorm_x64"));
        assert_eq!(game.process(), "HeroesOfTheStorm_x64.exe");
        let sso = text("/all/config/opaque_product_specific/sso_launch_argument");
        assert_eq!(game.arguments, [sso, text("/platform/win/config/binaries/game/launch_arguments/0")]);
        let steps = config.pointer("/platform/win/config/uninstall").and_then(Value::as_array).unwrap();
        for list in ["/delete_folder/relative_paths", "/delete_file/relative_paths"] {
            let deleted = steps.iter().find_map(|step| step.pointer(list)).and_then(Value::as_array).unwrap();
            for path in deleted.iter().map(|path| path.as_str().unwrap()) {
                assert!(path == ".build.info" || game.owned.contains(&path), "{path}");
            }
        }
    }

    /// `pro` as the US CDN served it on 2026-12-25.
    #[test]
    fn overwatch_is_what_its_product_config_says() {
        let game = of(&ProductCode::from("pro".to_owned())).unwrap();
        let config: Value = serde_json::from_str(include_str!("../tests/fixtures/product-config/pro.json")).unwrap();
        let text = |pointer: &str| config.pointer(pointer).and_then(Value::as_str).unwrap();
        assert_eq!(text("/all/config/update_method"), "ngdp");
        assert_eq!(text("/all/config/data_dir"), format!("{}/", game.data));
        assert_eq!(text("/all/config/form/game_dir/dirname"), game.folder);
        assert_eq!(text("/all/config/shared_container_default_subfolder"), game.subfolder);
        let executable = text("/platform/win/config/binaries/game/relative_path");
        assert_eq!(format!("{}/{executable}", game.subfolder), game.executable);
        let tags: Vec<&str> = game.platform.unwrap().split(' ').collect();
        assert_eq!(config.pointer("/platform/win/config/tags").unwrap(), &serde_json::json!(tags));
        let steps = config.pointer("/platform/win/config/uninstall").and_then(Value::as_array).unwrap();
        for step in steps.iter().filter_map(|step| step.get("delete_folder").or(step.get("delete_file"))) {
            let below = match step["root"].as_str().unwrap() {
                "%titlepath%" => "",
                "%game%" => "_retail_/",
                _ => continue,
            };
            for path in step["relative_paths"].as_array().unwrap().iter().map(|path| path.as_str().unwrap()) {
                // The anti-cheat of the Chinese build, which no other region gets.
                let chinese = path.contains("Neac");
                assert!(chinese || game.owned.contains(&format!("{below}{path}").as_str()), "{path}");
            }
        }
    }

    /// What `game`'s config has an uninstall delete below its folder, without
    /// the patterns: those are for files of old versions.
    fn deleted_by(config: &Value) -> Vec<String> {
        let steps = config.pointer("/platform/win/config/uninstall").and_then(Value::as_array).unwrap();
        steps
            .iter()
            .filter_map(|step| step.get("delete_folder").or(step.get("delete_file")))
            .filter(|step| step["root"] == "%game%")
            .flat_map(|step| step["relative_paths"].as_array().unwrap())
            .map(|path| path.as_str().unwrap().to_owned())
            .filter(|path| !path.contains('*') && path != ".build.info")
            .collect()
    }

    /// `s2` as the US CDN served it on 2026-12-26.
    #[test]
    fn starcraft_2_is_what_its_product_config_says() {
        let game = of(&ProductCode::from("s2".to_owned())).unwrap();
        let config: Value = serde_json::from_str(include_str!("../tests/fixtures/product-config/s2.json")).unwrap();
        let text = |pointer: &str| config.pointer(pointer).and_then(Value::as_str).unwrap();
        assert_eq!(text("/all/config/update_method"), "ngdp");
        assert_eq!(text("/all/config/data_dir"), format!("{}/", game.data));
        assert_eq!(text("/all/config/form/game_dir/dirname"), game.folder);
        assert_eq!(text("/platform/win/config/binaries/game/relative_path_64"), game.executable);
        assert!(text("/platform/win/config/binaries/game/regex").contains("SC2(_x64)?"));
        assert_eq!(game.process(), "SC2_x64.exe");
        let sso = text("/all/config/opaque_product_specific/sso_launch_argument");
        assert_eq!(game.arguments, [sso, text("/platform/win/config/binaries/game/launch_arguments/0")]);
        assert_eq!(deleted_by(&config), game.owned);
    }

    /// `s1` as the US CDN served it on 2026-12-26.
    #[test]
    fn starcraft_is_what_its_product_config_says() {
        let game = of(&ProductCode::from("s1".to_owned())).unwrap();
        let config: Value = serde_json::from_str(include_str!("../tests/fixtures/product-config/s1.json")).unwrap();
        let text = |pointer: &str| config.pointer(pointer).and_then(Value::as_str).unwrap();
        assert_eq!(text("/all/config/update_method"), "ngdp");
        assert_eq!(text("/all/config/data_dir"), format!("{}/", game.data));
        assert_eq!(text("/platform/win/config/form/game_dir/dirname"), game.folder);
        assert_eq!(text("/platform/win/config/binaries/game/relative_path_64"), game.executable);
        assert_eq!(game.arguments, [text("/platform/win/config/binaries/game/launch_arguments/0")]);
        assert!(game.platform.unwrap().ends_with(text("/all/config/noigr_tags/0")));
        assert_eq!(deleted_by(&config), game.owned);
    }

    /// `anbs` as the US CDN served it on 2026-12-26.
    #[test]
    fn diablo_immortal_is_what_its_product_config_says() {
        let game = of(&ProductCode::from("anbs".to_owned())).unwrap();
        let config: Value = serde_json::from_str(include_str!("../tests/fixtures/product-config/anbs.json")).unwrap();
        let text = |pointer: &str| config.pointer(pointer).and_then(Value::as_str).unwrap();
        assert_eq!(text("/all/config/update_method"), "containerless ngdp");
        assert_eq!(text("/all/config/form/game_dir/dirname"), game.folder);
        assert_eq!(text("/platform/win/config/binaries/game/relative_path"), game.executable);
        let arguments = config.pointer("/platform/win/config/binaries/game/launch_arguments").unwrap();
        assert_eq!(arguments, &serde_json::json!(game.arguments));
        assert_eq!(deleted_by(&config), game.owned);
    }

    #[test]
    fn removing_starcraft_keeps_saves_replays_and_downloaded_maps() {
        let game = of(&ProductCode::from("s1".to_owned())).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join(game.folder);
        for file in ["Maps/(2)Boxer.scm", "Maps/ladder/a.scx", "Maps/save/b.snx", "Maps/Replays/c.rep", "Maps/download/d.scx"] {
            std::fs::create_dir_all(dest.join(file).parent().unwrap()).unwrap();
            std::fs::write(dest.join(file), b"x").unwrap();
        }
        remove(&dest, &game.plan_removal(&dest)).unwrap();
        assert!(!dest.join("Maps/ladder").exists() && !dest.join("Maps/(2)Boxer.scm").exists());
        assert!(["save/b.snx", "Replays/c.rep", "download/d.scx"].iter().all(|file| dest.join("Maps").join(file).is_file()));
    }

    /// `w2r` as the US CDN served it on 2026-12-25.
    #[test]
    fn warcraft_2_is_what_its_product_config_says() {
        let game = of(&ProductCode::from("w2r".to_owned())).unwrap();
        let config: Value = serde_json::from_str(include_str!("../tests/fixtures/product-config/w2r.json")).unwrap();
        let text = |pointer: &str| config.pointer(pointer).and_then(Value::as_str).unwrap();
        assert_eq!(text("/all/config/update_method"), "containerless ngdp");
        assert_eq!(text("/all/config/form/game_dir/dirname"), game.folder);
        assert_eq!(text("/platform/win/config/binaries/game/relative_path"), game.executable);
        assert_eq!(game.process(), "Warcraft II.exe");
        let steps = config.pointer("/platform/win/config/uninstall").and_then(Value::as_array).unwrap();
        let deleted = steps.iter().find_map(|step| step.pointer("/delete_folder/relative_paths")).unwrap();
        assert_eq!(deleted, &serde_json::json!(game.owned));
    }

    #[test]
    fn a_store_is_found_under_the_name_its_game_gives_it() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(data_dir_in(dir.path()), dir.path().join("Data"));
        std::fs::create_dir(dir.path().join("HeroesData")).unwrap();
        assert_eq!(data_dir_in(dir.path()), dir.path().join("HeroesData"));
        assert_eq!(data_dir(&ProductCode::Retail), "Data");
    }

    #[test]
    fn removing_warcraft_3_leaves_no_empty_folder_and_no_file_of_the_players_missing() {
        let game = of(&ProductCode::from("w3".to_owned())).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join(game.folder);
        for with_notes in [true, false] {
            std::fs::create_dir_all(dest.join("_retail_/x86_64")).unwrap();
            std::fs::write(dest.join(game.executable), b"MZ").unwrap();
            std::fs::write(dest.join("_retail_/.flavor.info"), b"w3").unwrap();
            if with_notes {
                std::fs::write(dest.join("_retail_/notes.txt"), b"mine").unwrap();
            }
            remove(&dest, &game.plan_removal(&dest)).unwrap();
            assert_eq!(dest.exists(), with_notes);
            let _ = std::fs::remove_file(dest.join("_retail_/notes.txt"));
        }
    }

    /// `hsb` as the EU CDN served it on 2026-12-24.
    #[test]
    fn hearthstone_is_what_its_product_config_says() {
        let game = of(&ProductCode::from("hsb".to_owned())).unwrap();
        let config: Value = serde_json::from_str(include_str!("../tests/fixtures/product-config/hsb.json")).unwrap();
        let text = |pointer: &str| config.pointer(pointer).and_then(Value::as_str).unwrap();
        assert_eq!(text("/all/config/update_method"), "containerless ngdp");
        assert_eq!(text("/all/config/register_game_info/uid_format_string"), game.uid);
        assert_eq!(text("/all/config/form/game_dir/dirname"), game.folder);
        assert_eq!(text("/platform/win/config/binaries/game/relative_path"), game.executable);
        let arguments = config.pointer("/platform/win/config/binaries/game/launch_arguments").unwrap();
        assert_eq!(arguments, &serde_json::json!(game.arguments));

        let steps = config.pointer("/platform/win/config/uninstall").and_then(Value::as_array).unwrap();
        let in_game = |list: &str| -> Vec<&str> {
            let step = steps.iter().filter_map(|step| step.get(list)).find(|step| step["root"] == "%game%").unwrap();
            step["relative_paths"].as_array().unwrap().iter().map(|path| path.as_str().unwrap()).collect()
        };
        for path in in_game("delete_folder").into_iter().chain(in_game("delete_file")) {
            // MPQ archives have not been shipped for years.
            let old = path.to_ascii_lowercase().ends_with(".mpq");
            assert!(old || path == ".build.info" || game.owned.contains(&path), "{path}");
        }
    }

    #[test]
    fn hearthstone_goes_by_the_cdns_code() {
        let code = |code: &str| ProductCode::from(code.to_owned());
        assert_eq!(cdn_code(&code("hs_beta")), Some(code("hsb")));
        assert_eq!(cdn_code(&code("hsb")), None);
        assert_eq!(cdn_code(&code("w1r")), None);
    }

    #[test]
    fn an_update_leaves_behind_only_what_the_new_build_lacks() {
        let old = manifest(&[("Data\\Win\\cards1.unity3d", b"a"), ("Data\\Win\\cards2.unity3d", b"b")]);
        let kept = HashSet::from([PathBuf::from("Data/Win/cards2.unity3d")]);
        let gone = leftovers(&old, &TagSet::parse("Windows"), &kept);
        assert_eq!(gone, [PathBuf::from("Data/Win/cards1.unity3d")]);
    }

    #[test]
    fn a_file_whose_name_only_changed_case_is_not_left_behind() {
        let old = manifest(&[("Data\\foo.dll", b"a")]);
        let kept = HashSet::from([PathBuf::from("Data/Foo.dll")]);
        assert!(leftovers(&old, &TagSet::parse("Windows"), &kept).is_empty());
    }

    #[test]
    fn games_with_progress_per_region_are_told_where_to_play() {
        let region = |code: &str, region| of(&ProductCode::from(code.to_owned())).unwrap().play_region(region);
        assert_eq!(region("osi", Region::Us), Some("US"));
        assert_eq!(region("osi", Region::Tw), Some("KR"));
        assert_eq!(region("d3", Region::Eu), Some("EU"));
        assert_eq!(region("hero", Region::Eu), Some("EU"));
        assert_eq!(region("pro", Region::Us), Some("US"));
        assert_eq!(region("s2", Region::Eu), Some("EU"));
        assert_eq!(region("w1r", Region::Us), None);
        assert_eq!(region("w3", Region::Us), None);
        assert_eq!(region("hsb", Region::Us), None);
        assert_eq!(region("fenris", Region::Us), None);
    }

    #[test]
    fn world_of_warcraft_and_untried_games_are_not_standalone() {
        for code in ["wow", "wowf", "osit", "s2t", "w3t"] {
            assert_eq!(of(&ProductCode::from(code.to_owned())), None, "{code}");
        }
    }

    #[test]
    fn a_removal_keeps_what_the_game_did_not_install() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join(w1r().folder);
        std::fs::create_dir_all(dest.join("x86/data")).unwrap();
        std::fs::write(dest.join("x86/data/a.bin"), b"1234").unwrap();
        std::fs::write(dest.join(".build.info"), b"x").unwrap();
        std::fs::write(dest.join("notes.txt"), b"mine").unwrap();

        let removal = w1r().plan_removal(&dest);
        assert_eq!(removal.paths, [dest.join("x86"), dest.join(".build.info")]);
        assert_eq!(removal.bytes, 5);
        remove(&dest, &removal).unwrap();
        assert!(!dest.join("x86").exists() && dest.join("notes.txt").exists());

        std::fs::remove_file(dest.join("notes.txt")).unwrap();
        remove(&dest, &w1r().plan_removal(&dest)).unwrap();
        assert!(!dest.exists());
    }

    /// `build_config` with one file that is nowhere on the CDN.
    fn unfetchable(build_config: &str) -> Build {
        let cdn = version::Cdn {
            name: "eu".into(),
            path: "tpr/w1r-live".into(),
            hosts: vec!["127.0.0.1:9".into()],
            servers: Vec::new(),
            config_path: String::new(),
        };
        let manifest = manifest(&[("x86\\Warcraft.exe", b"client")]);
        let (encoding, locations, loose) = (Encoding::default(), Locations::default(), FileIndex::default());
        let entries: Vec<_> = manifest.entries().iter().collect();
        Build {
            files: 1,
            bytes: 6,
            paths: HashSet::from([PathBuf::from("x86/Warcraft.exe")]),
            client: Client::from_cdn(&cdn).unwrap(),
            located: download::locate_install(
                &entries,
                Catalog { encoding: &encoding, locations: &locations, loose: &loose },
            ),
            remote: version::Version {
                region: "eu".into(),
                build_config: build_config.into(),
                cdn_config: "2615dd6d742014a24ec31ba8835bddd8".into(),
                key_ring: None,
                build_id: 2762,
                versions_name: "1.0.0.2762".into(),
                product_config: String::new(),
            },
            cdn,
            tag_column: "Windows".into(),
        }
    }

    #[tokio::test]
    async fn an_unfinished_update_no_longer_reads_as_installed_and_a_failed_repair_does() {
        let dir = tempfile::tempdir().unwrap();
        let code = ProductCode::from("w1r".to_owned());
        let http = Http::new().unwrap();
        let old = unfetchable("31a3f666d19c9bcfecb16e353c3aa9ec");
        let new = unfetchable("00000000000000000000000000000001");
        record(dir.path(), &code, &old).unwrap();

        for (build, still_installed) in [(&old, true), (&new, false)] {
            let options = download::Options::default();
            let report =
                install(&http, dir.path(), &code, build, &options, &Cancel::new(), |_| {}).await.unwrap();
            assert!(!report.is_complete());
            assert_eq!(dir.path().join(".build.info").exists(), still_installed);
        }
    }

    /// One tag covering every entry, as in `w1r`'s own manifest.
    fn manifest(files: &[(&str, &[u8])]) -> InstallManifest {
        let mut out = b"IN\x01\x10\x00\x01".to_vec();
        out.extend(u32::try_from(files.len()).unwrap().to_be_bytes());
        out.extend(b"Windows\0\x00\x02");
        out.extend(vec![0xff; files.len().div_ceil(8)]);
        for (path, content) in files {
            out.extend(path.as_bytes());
            out.push(0);
            out.extend(*md5::compute(content));
            out.extend(u32::try_from(content.len()).unwrap().to_be_bytes());
        }
        InstallManifest::parse(&out).unwrap()
    }

    #[test]
    fn a_check_tells_missing_files_from_damaged_ones() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("x86")).unwrap();
        std::fs::write(dir.path().join("x86/right"), b"right").unwrap();
        std::fs::write(dir.path().join("x86/wrong"), b"wr0ng").unwrap();
        let manifest = manifest(&[("x86\\right", b"right"), ("x86\\wrong", b"wrong"), ("x86\\gone", b"gone")]);

        let check = check(dir.path(), &manifest, &TagSet::parse("Windows"));
        assert_eq!(check.files, 3);
        assert_eq!(check.damaged, ["x86\\wrong"]);
        assert_eq!(check.missing, ["x86\\gone"]);
    }
}
