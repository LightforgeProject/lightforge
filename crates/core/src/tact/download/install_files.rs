use std::pin::pin;

use futures_util::future::{self, Either};
use futures_util::{stream, StreamExt};

use super::{cancelled, large_file, Cancel, DownloadError, Options, Source};
use crate::text::hex;

/// The three lookups that turn a content key into a fetch: what it encodes
/// to, which archive holds it, and whether it is loose instead.
#[derive(Debug, Clone, Copy)]
pub struct Catalog<'a> {
    pub encoding: &'a crate::tact::encoding::Encoding,
    pub locations: &'a crate::tact::indices::Locations,
    pub loose: &'a crate::tact::archive::FileIndex,
}

/// One install-manifest file, written to disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Extracted {
    pub path: std::path::PathBuf,
    pub bytes: u64,
}

/// How far [`extract_install`] has come since it last said so.
#[derive(Debug, Clone, Copy)]
pub struct Arrived<'a> {
    /// Decoded bytes, of a file or of a part of a large one.
    pub bytes: u64,
    /// The file they completed, if any.
    pub file: Option<&'a Extracted>,
    /// Bytes this run fetches in all.
    pub total: u64,
}

/// What extracting the install-manifest files achieved.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstallReport {
    pub written: Vec<Extracted>,
    /// Already on disk with the right content, so left as they were.
    pub unchanged: usize,
    pub failed: Vec<(String, String)>,
    /// Stopped before every file was looked at.
    pub cancelled: bool,
}

impl InstallReport {
    pub fn bytes(&self) -> u64 {
        self.written.iter().map(|e| e.bytes).sum()
    }

    pub fn is_complete(&self) -> bool {
        self.failed.is_empty() && !self.cancelled
    }
}

/// An install-manifest file and where the CDN has its bytes, worked out
/// before the download: the encoding table and the indices it takes are
/// hundreds of MB, not to be held through an hours-long run.
pub struct InstallFile {
    entry: crate::tact::manifest::InstallEntry,
    /// Why it cannot be fetched, when it cannot.
    from: Result<OnCdn, String>,
}

enum OnCdn {
    /// Range-requested out of an archive, as the plan does.
    Archive { archive: String, range: String },
    /// Fetched whole.
    Loose(crate::tact::storage::EKey),
}

/// Where each of `entries` comes from, by `catalog`.
pub fn locate_install(entries: &[&crate::tact::manifest::InstallEntry], catalog: Catalog<'_>) -> Vec<InstallFile> {
    let Catalog { encoding, locations, loose } = catalog;
    let locate = |entry: &crate::tact::manifest::InstallEntry| {
        let ekey = encoding
            .ekey_for(&entry.ckey)
            .ok_or_else(|| format!("encoding does not list content key {}", hex(&entry.ckey)))?;
        if let Some((archive, located)) = locations.get(&ekey) {
            let archive = &locations.archives()[archive as usize];
            let range = located
                .range()
                .ok_or_else(|| format!("encoding key {} has size 0 in archive {archive}", hex(&ekey)))?;
            return Ok(OnCdn::Archive { archive: archive.to_owned(), range });
        }
        match loose.contains(&ekey) {
            true => Ok(OnCdn::Loose(ekey)),
            false => Err(format!("encoding key {} is in no index", hex(&ekey))),
        }
    };
    entries.iter().map(|entry| InstallFile { entry: (*entry).clone(), from: locate(entry) }).collect()
}

/// Whether the file at `entry`'s place below `dest` is the one it names.
/// `None` without a readable one.
pub(crate) fn is_right_on_disk(dest: &std::path::Path, entry: &crate::tact::manifest::InstallEntry) -> Option<bool> {
    is_right(&resolve_windows_path(dest, &entry.relative_path()?), entry).ok()
}

/// Hashed as it is read: some are 800 MB.
fn is_right(path: &std::path::Path, entry: &crate::tact::manifest::InstallEntry) -> std::io::Result<bool> {
    let mut file = std::fs::File::open(path)?;
    if file.metadata()?.len() != u64::from(entry.size) {
        return Ok(false);
    }
    let mut content = md5::Context::new();
    std::io::copy(&mut file, &mut content)?;
    Ok(content.finalize().0 == entry.ckey)
}

/// Write the install manifest's files (`Wow.exe`, `wow_loader.dll`, CEF) as
/// plain files into `dest`, the flavor directory (`<install>/_retail_`) or a
/// standalone game's own, each verified against its content key. One already
/// right is left alone.
pub async fn extract_install(
    source: Source<'_>,
    files: &[InstallFile],
    dest: &std::path::Path,
    options: &Options,
    cancel: &Cancel,
    mut progress: impl FnMut(Arrived<'_>),
) -> Result<InstallReport, DownloadError> {
    let mut report = InstallReport::default();
    let mut to_fetch = Vec::new();

    for InstallFile { entry, from } in files {
        if cancel.is_cancelled() {
            report.cancelled = true;
            return Ok(report);
        }
        let Some(relative) = entry.relative_path() else {
            report.failed.push((entry.path.clone(), "the install manifest names a path outside the install".into()));
            continue;
        };
        let path = resolve_windows_path(dest, &relative);
        // Otherwise every repair and update fetches them all again: 275
        // files, 340 MB for wowf (2026-11-10).
        if is_right(&path, entry).unwrap_or(false) {
            report.unchanged += 1;
            continue;
        }
        match from {
            Ok(from) => {
                // Now, so that the next file finds this spelling of the folder.
                if let Some(Err(e)) = path.parent().map(std::fs::create_dir_all) {
                    report.failed.push((entry.path.clone(), e.to_string()));
                    continue;
                }
                to_fetch.push((entry, from, path));
            }
            Err(reason) => report.failed.push((entry.path.clone(), reason.clone())),
        }
    }

    let total = to_fetch.iter().map(|(entry, ..)| u64::from(entry.size)).sum();

    let (large, whole): (Vec<_>, Vec<_>) = to_fetch
        .into_iter()
        .partition(|(entry, from, _)| entry.size >= large_file::LARGE && matches!(from, OnCdn::Loose(_)));

    // In order: where two entries share a path, the later one stays.
    let mut fetches = stream::iter(whole)
        .map(|(entry, from, path)| async move {
            options.limit.acquire(entry.size.into()).await;
            (entry, path, fetch_install_file(source, entry, from).await)
        })
        .buffered(options.concurrency.max(1));

    loop {
        // Raced against the pause, as the store's download is.
        let fetched = match future::select(fetches.next(), pin!(cancelled(cancel))).await {
            Either::Left((fetched, _)) => fetched,
            Either::Right(_) => {
                report.cancelled = true;
                return Ok(report);
            }
        };
        let Some((entry, path, content)) = fetched else { break };
        let written = content.and_then(|content| {
            crate::fsutil::write_atomic_with_mode(&path, &content, 0o644).map_err(|e| e.to_string())?;
            Ok(Extracted { path, bytes: content.len() as u64 })
        });
        match written {
            Ok(written) => {
                progress(Arrived { bytes: written.bytes, file: Some(&written), total });
                report.written.push(written);
            }
            Err(reason) => report.failed.push((entry.path.clone(), reason)),
        }
    }

    // One at a time: the parts of one already use every connection.
    for (entry, from, path) in large {
        let OnCdn::Loose(ekey) = from else { unreachable!("only loose files are fetched in parts") };
        let fetch = large_file::fetch(source, entry, ekey, &path, options, |bytes| {
            progress(Arrived { bytes, file: None, total });
        });
        let fetched = match future::select(pin!(fetch), pin!(cancelled(cancel))).await {
            Either::Left((fetched, _)) => fetched,
            Either::Right(_) => {
                report.cancelled = true;
                return Ok(report);
            }
        };
        match fetched {
            Ok(()) => {
                let written = Extracted { path, bytes: entry.size.into() };
                progress(Arrived { bytes: 0, file: Some(&written), total });
                report.written.push(written);
            }
            Err(reason) => report.failed.push((entry.path.clone(), reason)),
        }
    }
    Ok(report)
}

async fn fetch_install_file(
    Source { http, client }: Source<'_>,
    entry: &crate::tact::manifest::InstallEntry,
    from: &OnCdn,
) -> Result<Vec<u8>, String> {
    let encoded = match from {
        OnCdn::Archive { archive, range } => client.fetch_range(http, archive, range).await,
        OnCdn::Loose(ekey) => client.fetch(http, crate::tact::cdn::Kind::Data, &hex(ekey)).await,
    }
    .map_err(|e| e.to_string())?;
    let decoded = crate::tact::blte::decode(&encoded).map_err(|e| e.to_string())?;
    // Never written unverified: these are executables.
    let actual = *md5::compute(&decoded);
    match actual == entry.ckey {
        true => Ok(decoded),
        false => Err(format!("decoded to {} but the build says {}", hex(&actual), hex(&entry.ckey))),
    }
}

/// The `.flavor.info` line a client reads to know which product it is.
const FLAVOR_HEADER: &str = "Product Flavor!STRING:0";

/// Write `<flavor dir>/.flavor.info`. Agent writes it, the install manifest
/// does not list it, and the client finds its `.build.info` row by it. From
/// a real `_classic_beta_`:
///
/// ```text
/// Product Flavor!STRING:0
/// wow_classic_beta
/// ```
pub fn write_flavor_info(
    flavor_dir: &std::path::Path,
    product: &crate::ProductCode,
) -> std::io::Result<std::path::PathBuf> {
    let path = flavor_dir.join(".flavor.info");
    let text = format!("{FLAVOR_HEADER}\n{}\n", product.as_str());
    crate::fsutil::write_atomic_with_mode(&path, text.as_bytes(), 0o644)?;
    Ok(path)
}

/// Join `relative` onto `root`, reusing directories that differ only by case.
///
/// The manifest mixes `Utils\cef.pak` with `UTILS\LOCALES\EN-US.PAK`; on Linux
/// that makes two directories, and Wine missed `LIBCEF.DLL`. The first
/// spelling decides, as on Windows. File-name case is kept.
pub(super) fn resolve_windows_path(root: &std::path::Path, relative: &std::path::Path) -> std::path::PathBuf {
    let mut at = root.to_path_buf();

    for component in relative.components() {
        let name = component.as_os_str();
        let candidate = at.join(name);

        // An exact match needs no directory scan.
        if candidate.exists() {
            at = candidate;
            continue;
        }

        let existing = std::fs::read_dir(&at).ok().and_then(|entries| {
            entries.flatten().map(|e| e.file_name()).find(|existing| {
                existing.as_encoded_bytes().eq_ignore_ascii_case(name.as_encoded_bytes())
            })
        });

        at = match existing {
            Some(existing) => at.join(existing),
            None => candidate,
        };
    }

    at
}
