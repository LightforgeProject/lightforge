use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{io, ProtonError, ProtonFlavor, ProtonRelease, ProtonSource, UpdateNotice};

/// A line of Proton builds Lightforge can download. Not Valve's (Steam only)
/// nor TKG's (no release builds).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProtonFamily {
    GloriousEggroll,
    CachyOs,
}

impl ProtonFamily {
    pub const ALL: [Self; 2] = [Self::GloriousEggroll, Self::CachyOs];

    /// The family a release tag belongs to, if one can be downloaded.
    pub fn of_tag(tag: &str) -> Option<Self> {
        match ProtonFlavor::classify(tag) {
            ProtonFlavor::GloriousEggroll => Some(Self::GloriousEggroll),
            ProtonFlavor::CachyOs => Some(Self::CachyOs),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::GloriousEggroll => "Proton-GE",
            Self::CachyOs => "Proton-CachyOS",
        }
    }

    fn releases_url(self) -> &'static str {
        match self {
            Self::GloriousEggroll => GE_RELEASES_URL,
            Self::CachyOs => CACHYOS_RELEASES_URL,
        }
    }

    /// The file the release list is cached in, beside the other asset caches.
    pub fn cache_file(self) -> &'static str {
        match self {
            Self::GloriousEggroll => "proton-releases.json",
            Self::CachyOs => "proton-cachyos-releases.json",
        }
    }
}

/// GitHub Releases endpoint for Proton-GE.
const GE_RELEASES_URL: &str =
    "https://api.github.com/repos/GloriousEggroll/proton-ge-custom/releases";

/// And for Proton-CachyOS, whose assets are `.tar.xz`.
const CACHYOS_RELEASES_URL: &str = "https://api.github.com/repos/CachyOS/proton-cachyos/releases";

/// One release as published upstream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpstreamRelease {
    /// Release tag, e.g. `GE-Proton11-6`, as an installed build's `version` file has it.
    pub tag_name: String,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

/// Architecture suffix used by GE's release assets.
const AARCH64: &str = "-aarch64";

/// Archive formats a release can use, GE's first.
const ARCHIVE_EXTENSIONS: [&str; 2] = [".tar.gz", ".tar.xz"];

impl UpstreamRelease {
    /// The `.tar.gz` build artifact for `arch`.
    ///
    /// GE's asset naming has three eras, all still present in the release list:
    ///
    /// | era | assets |
    /// |---|---|
    /// | ≤ `GE-Proton11-2` | `GE-ProtonX-Y.tar.gz`: unsuffixed, x86_64 |
    /// | `GE-Proton11-1`, `11-3` | unsuffixed x86_64 **plus** `-aarch64` |
    /// | ≥ `GE-Proton11-4` | explicit `-x86_64` **and** `-aarch64` |
    ///
    /// So x86_64 takes an explicit `-x86_64`, else any non-`-aarch64` tarball;
    /// the first `.tar.gz` is the ARM build.
    pub(crate) fn tarball_for(&self, arch: &str) -> Option<&ReleaseAsset> {
        // CachyOS calls aarch64 `arm64`, and compresses with xz.
        let names: &[&str] = match arch {
            "aarch64" => &["aarch64", "arm64"],
            "x86_64" => &["x86_64"],
            other => &[other],
        };
        for name in names {
            for ext in ARCHIVE_EXTENSIONS {
                let suffix = format!("-{name}{ext}");
                if let Some(exact) = self.assets.iter().find(|a| a.name.ends_with(&suffix)) {
                    return Some(exact);
                }
            }
        }
        // Only x86_64 has an unsuffixed spelling; ARM is always explicit.
        if arch != "x86_64" {
            return None;
        }
        self.assets
            .iter()
            .find(|a| a.name.ends_with(".tar.gz") && !a.name.contains(AARCH64))
    }

    /// The build artifact for the architecture Lightforge is running on.
    pub fn tarball(&self) -> Option<&ReleaseAsset> {
        self.tarball_for(std::env::consts::ARCH)
    }

    /// The checksum for one tarball, by its own name, so a dual-arch release
    /// cannot pair an x86_64 download with the ARM digest.
    pub fn checksum_for(&self, tarball: &ReleaseAsset) -> Option<&ReleaseAsset> {
        let stem = ARCHIVE_EXTENSIONS
            .iter()
            .find_map(|ext| tarball.name.strip_suffix(ext))?;
        let expected = format!("{stem}.sha512sum");
        self.assets.iter().find(|a| a.name == expected)
    }
}

/// Fetch a family's release list, revalidating with `cache`: unauthenticated
/// GitHub calls are capped at 60/hour per IP, and a `304` costs nothing.
pub async fn fetch_releases(
    http: &crate::net::Http,
    cache: &crate::net::ETagCache,
    family: ProtonFamily,
) -> Result<Vec<UpstreamRelease>, ProtonError> {
    match http.get_json_cached(family.releases_url(), cache).await? {
        Some(releases) => Ok(releases),
        None => Ok(cache.read_json()?),
    }
}

/// The newest stable release, or `None` if upstream published only prereleases.
pub fn latest_stable(releases: &[UpstreamRelease]) -> Option<&UpstreamRelease> {
    // GitHub returns newest first.
    releases.iter().find(|r| !r.prerelease)
}

/// Compare an installed version against upstream: a notice, never an update.
/// `None` when current.
pub fn check_for_update(installed: &str, releases: &[UpstreamRelease]) -> Option<UpdateNotice> {
    let latest = latest_stable(releases)?;
    (latest.tag_name != installed).then(|| UpdateNotice {
        current: installed.to_owned(),
        available: latest.tag_name.clone(),
        release_url: latest.html_url.clone(),
    })
}

/// Delete a Proton build Lightforge installed. Refuses builds outside
/// `proton_dir` and pinned builds, naming the pins: unpinning is the user's call.
pub fn remove_build(
    build: &ProtonRelease,
    proton_dir: &Path,
    pinned_by: &[String],
) -> Result<(), ProtonError> {
    if build.source != ProtonSource::Managed || !build.path.starts_with(proton_dir) {
        return Err(ProtonError::NotOurs(build.path.clone()));
    }
    if !pinned_by.is_empty() {
        return Err(ProtonError::StillPinned {
            version: build.version.clone(),
            users: pinned_by.join(", "),
        });
    }

    std::fs::remove_dir_all(&build.path).map_err(io(&build.path))
}

/// How much disk a build occupies, not following symlinks. Best effort.
pub fn size_on_disk(path: &Path) -> u64 {
    crate::fsutil::dir_size(path)
}

/// Download a release, check its published SHA-512, and unpack it to
/// `dest_root/<release dir>`.
pub async fn install_release(
    http: &crate::net::Http,
    release: &UpstreamRelease,
    dest_root: &Path,
    scratch: &Path,
    on_progress: impl FnMut(u64, Option<u64>),
) -> Result<ProtonRelease, ProtonError> {
    let tarball = release
        .tarball()
        .ok_or_else(|| ProtonError::NoTarball(release.tag_name.clone()))?;

    // Joined to a path: a name with a folder in it would write elsewhere.
    let name = Path::new(&tarball.name);
    let mut parts = name.components();
    if !matches!((parts.next(), parts.next()), (Some(std::path::Component::Normal(_)), None)) {
        return Err(crate::archive::ArchiveError::UnsafePath(name.to_path_buf()).into());
    }
    let archive = scratch.join(name);
    // Before the ~400 MB download: GE publishes one for every release, and a
    // missing or malformed one stops the install.
    let asset = release
        .checksum_for(tarball)
        .ok_or_else(|| ProtonError::NoChecksum(release.tag_name.clone()))?;
    let expected = parse_sha512sum(&http.get_text(&asset.browser_download_url).await?)
        .ok_or_else(|| ProtonError::MalformedChecksum(asset.name.clone()))?;
    tracing::info!(
        "installing {} from {} into {}",
        release.tag_name,
        tarball.browser_download_url,
        dest_root.display()
    );
    let digest = http
        // GitHub's own figure; a release without one gets the unpack cap.
        .download(&tarball.browser_download_url, &archive, Some(tarball.size).filter(|&s| s > 0).unwrap_or(MAX_UNPACKED), on_progress)
        .await?;

    // The ~400 MB tarball goes, whatever happens from here.
    let installed: Result<ProtonRelease, ProtonError> = async {
        if !digest.eq_ignore_ascii_case(&expected) {
            return Err(ProtonError::ChecksumMismatch {
                version: release.tag_name.clone(),
                expected,
                actual: digest,
            });
        }

        let dest_root = dest_root.to_path_buf();
        let archive_for_task = archive.clone();
        // Decompression is CPU-bound and blocking; keep it off the async runtime.
        let tag = release.tag_name.clone();
        let unpacked = tokio::task::spawn_blocking(move || unpack(&archive_for_task, &dest_root, &tag))
            .await
            .map_err(|e| ProtonError::Join(e.to_string()))??;

        ProtonRelease::read_from_dir(&unpacked, ProtonSource::Managed)
            .ok_or(ProtonError::NotAProtonBuild(unpacked))
    }
    .await;
    let _ = std::fs::remove_file(&archive);
    match &installed {
        Ok(build) => tracing::info!("installed {} at {}", build.version, build.path.display()),
        Err(e) => tracing::error!("installing {} failed: {}", release.tag_name, crate::error::chain(e)),
    }
    installed
}

/// A GE build unpacks to about 1.6 GB.
const MAX_UNPACKED: u64 = 8 << 30;

/// Extract a `.tar.gz` or `.tar.xz` of release `tag` into `dest_root`,
/// returning the build's directory. Unpacked into staging and renamed in only
/// once it reads as a Proton build, so a failed unpack leaves nothing for
/// discovery to list.
pub(super) fn unpack(archive: &Path, dest_root: &Path, tag: &str) -> Result<PathBuf, ProtonError> {
    let file = std::fs::File::open(archive).map_err(io(archive))?;
    std::fs::create_dir_all(dest_root).map_err(io(dest_root))?;

    let staging = crate::staging::create_in(dest_root).map_err(io(dest_root))?;
    let fresh = staging.path().join("new");
    let old = staging.path().join("old");
    std::fs::create_dir(&fresh).map_err(io(&fresh))?;

    let decoder: Box<dyn std::io::Read> = match archive.extension().and_then(|e| e.to_str()) {
        Some("xz") => Box::new(liblzma::read::XzDecoder::new(file)),
        _ => Box::new(flate2::read::GzDecoder::new(file)),
    };
    let mut tar = tar::Archive::new(decoder);
    let mut admission = crate::archive::Admission::with_links(MAX_UNPACKED);
    for entry in tar.entries().map_err(io(archive))? {
        let mut entry = entry.map_err(io(archive))?;
        admission.check(&entry)?;
        entry.unpack_in(&fresh).map_err(io(&fresh))?;
    }

    // A release is exactly one directory; anything else is not a Proton tarball.
    let mut tops = std::fs::read_dir(&fresh).map_err(io(&fresh))?
        .filter_map(Result::ok)
        .map(|e| e.path());
    let (Some(built), None) = (tops.next(), tops.next()) else {
        return Err(match std::fs::read_dir(&fresh).map(|mut d| d.next().is_none()) {
            Ok(true) => ProtonError::EmptyArchive(archive.to_path_buf()),
            _ => ProtonError::NotAProtonBuild(archive.to_path_buf()),
        });
    };
    if ProtonRelease::read_from_dir(&built, ProtonSource::Managed).is_none() {
        return Err(ProtonError::NotAProtonBuild(archive.to_path_buf()));
    }
    // `GE-Proton11-7-x86_64`, `proton-cachyos-…-slr-x86_64`: the folder names
    // the release. One naming another would replace that build below.
    let folder = built.file_name().unwrap_or_default().to_string_lossy().into_owned();
    if !folder.to_ascii_lowercase().contains(&tag.to_ascii_lowercase()) {
        return Err(ProtonError::WrongFolder { tag: tag.to_owned(), folder });
    }

    let target = dest_root.join(built.file_name().unwrap_or_default());
    // The same release again, a repair: the old copy goes only once the new
    // one is ready, and comes back if the swap fails.
    let replacing = target.exists();
    if replacing {
        std::fs::rename(&target, &old).map_err(io(&target))?;
    }
    if let Err(source) = std::fs::rename(&built, &target) {
        if replacing {
            let _ = std::fs::rename(&old, &target);
        }
        return Err(ProtonError::Io { path: target, source });
    }
    Ok(target)
}

/// Pull the digest out of a `sha512sum` line: `<hex>  <filename>`.
pub(super) fn parse_sha512sum(contents: &str) -> Option<String> {
    let digest = contents.split_whitespace().next()?;
    (digest.len() == 128 && digest.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| digest.to_ascii_lowercase())
}
