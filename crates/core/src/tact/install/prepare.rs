//! Everything before the first byte: the version service, the configs and
//! manifests, what the store already holds, and the plan.

use std::collections::HashSet;
use std::path::Path;

use super::locale::shipped_locale;
use super::{Cpu, Event, InstallError, Options};
use crate::net::Http;
use crate::product::ProductCode;
use crate::tact::archive::FileIndex;
use crate::tact::cdn::Client;
use crate::tact::config::{BuildConfig, CdnConfig, KeyPair};
use crate::tact::encoding::Encoding;
use crate::tact::indices::{IndexCache, Locations};
use crate::tact::manifest::{DownloadEntry, DownloadManifest, InstallManifest, Tag, TagSet};
use crate::tact::plan::{reverse_encoding, Loose, Options as PlanOptions, Plan};
use crate::tact::storage::{EKey, Storage, StorageError};
use crate::tact::version;
use crate::text::hex;

/// Everything resolved before a byte is fetched: what the build is, what is
/// wanted, and where each key lives. Enough for a dry run or a size.
pub struct Prepared {
    pub plan: Plan,
    /// Optional content this build offers, opted in or not.
    pub optional: Vec<String>,
    /// The build's download manifest, for attributing the selection to tags.
    pub download: DownloadManifest,
    /// Every file wanted for the selected tags, before the store is consulted.
    pub wanted: Vec<DownloadEntry>,
    /// The probe that decided what the store already holds.
    pub probe: StoreProbe,
    pub remote: version::Version,
    pub cdn: version::Cdn,
    pub client: Client,
    pub encoding: Encoding,
    /// The encoding manifest as the CDN served it, for the store: the client
    /// needs it at start and no manifest lists it.
    pub encoding_key: EKey,
    pub encoding_blte: Vec<u8>,
    pub install: InstallManifest,
    pub locations: Locations,
    pub loose: FileIndex,
    pub tags: TagSet,
    pub tag_column: String,
    /// The folder the install files go into, see [`Options::flavor`].
    pub flavor: String,
    /// The game binary's name, when the product config says.
    pub executable: Option<String>,
}

/// The planner's "does the store already hold this?" test, on 9-byte index
/// keys loaded once. A type, not a closure, so [`crate::tact::explain`] can
/// cross-examine it: a wrong `false` only shows as a re-fetch.
pub struct StoreProbe {
    present: HashSet<EKey>,
    /// False when the store could not be opened: a fresh install.
    opened: bool,
}

impl StoreProbe {
    pub fn open(dest: &Path) -> Self {
        Self::of(Storage::open(dest).ok().as_ref())
    }

    fn of(store: Option<&Storage>) -> Self {
        match store {
            Some(store) => Self {
                present: store
                    .files()
                    .map(|e| {
                        let mut k = [0u8; 16];
                        k[..9].copy_from_slice(&e.key);
                        k
                    })
                    .collect(),
                opened: true,
            },
            None => Self { present: HashSet::new(), opened: false },
        }
    }

    pub fn has(&self, ekey: &EKey) -> bool {
        let mut probe = [0u8; 16];
        probe[..9].copy_from_slice(&ekey[..9]);
        self.present.contains(&probe)
    }

    /// Whether the store opened, as opposed to being empty.
    pub fn opened(&self) -> bool {
        self.opened
    }

    pub fn len(&self) -> usize {
        self.present.len()
    }

    pub fn is_empty(&self) -> bool {
        self.present.is_empty()
    }
}

/// What a build is, and what it offers, without planning anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offerings {
    pub remote: version::Version,
    /// Optional content this build offers, by tag name.
    pub optional: Vec<String>,
    /// Files and encoded bytes the current tag selection wants.
    pub wanted_files: usize,
    pub wanted_bytes: u64,
    /// Encoded bytes to fetch for the game with no optional content at all:
    /// all of it without a store, only what the store lacks with one.
    pub base_bytes: u64,
    /// Encoded bytes of each option's own files the store already holds, in
    /// the order of [`Offerings::optional`]. Zero without a store.
    pub optional_present: Vec<(String, u64)>,
}

/// The build a run targets, the live one or with [`Options::stage`] the one
/// `/bgdl` lists ahead of its release, and where the CDN serves it.
async fn resolve(
    http: &Http,
    code: &ProductCode,
    options: &Options,
) -> Result<(version::Version, version::Cdn, Client), InstallError> {
    let (rows, empty) = match options.stage {
        true => (version::bgdl(http, options.region, code.as_str()).await?, InstallError::NothingStaged),
        false => (
            version::versions(http, options.region, code.as_str()).await?,
            InstallError::EmptyTable("versions"),
        ),
    };
    let remote = version::for_region(&rows, options.region, |v| &v.region).cloned().ok_or(empty)?;
    let cdns = version::cdns(http, options.region, code.as_str()).await?;
    let cdn = version::for_region(&cdns, options.region, |c| &c.name)
        .cloned()
        .ok_or(InstallError::EmptyTable("cdns"))?;
    let client = Client::from_cdn(&cdn)?;
    Ok((remote, cdn, client))
}

/// Resolve a build and read its download manifest, nothing else: much cheaper
/// than [`prepare`]. With a `store`, sizes leave out what it holds.
pub async fn offerings(
    http: &Http,
    code: &ProductCode,
    options: &Options,
    store: Option<&StoreProbe>,
) -> Result<Offerings, InstallError> {
    let (remote, _, client) = resolve(http, code, options).await?;

    let build = BuildConfig::parse(&client.fetch_config(http, &remote.build_config).await?)?;
    let pair = build.download.ok_or(InstallError::MissingManifest("download"))?;
    let ekey = pair.ekey.ok_or(InstallError::MissingManifest("download"))?;
    let manifest =
        DownloadManifest::parse(&client.fetch_loose(http, &ekey, &pair.ckey).await?)?;
    require_cpu(options.cpu, code, manifest.tags())?;

    let locale = shipped_locale(&options.locale, manifest.tags());
    let base_tags = TagSet::parse(&options.tag_column_for(code, &locale));
    let tags = base_tags.clone().with_optional(options.optional_tags.clone());

    let present = |ekey: &EKey| store.is_some_and(|probe| probe.has(ekey));
    let present_bytes = |tags: &TagSet| manifest.selecting(tags).filter(|e| present(&e.ekey)).map(|e| e.size).sum::<u64>();
    let (wanted_files, wanted_bytes) = manifest.selecting(&tags).fold((0, 0), |(n, b), e| (n + 1, b + e.size));
    let (base_bytes, base_present) = manifest.selecting(&base_tags).fold((0, 0), |(missing, held), e| match present(&e.ekey) {
        true => (missing, held + e.size),
        false => (missing + e.size, held),
    });
    let optional = manifest.optional_names(&tags);
    let optional_present = optional
        .iter()
        .map(|name| {
            let with = present_bytes(&base_tags.clone().with_optional([name.clone()]));
            (name.clone(), with.saturating_sub(base_present))
        })
        .collect();
    Ok(Offerings {
        remote,
        optional,
        wanted_files,
        wanted_bytes,
        base_bytes,
        optional_present,
    })
}

/// Resolve the build and build the fetch plan, fetching nothing else.
pub async fn prepare(
    http: &Http,
    dest: &Path,
    code: &ProductCode,
    options: &Options,
    on_event: &mut impl FnMut(Event),
) -> Result<Prepared, InstallError> {
    // A damaged index prices the whole game as missing and stops the writer
    // only after minutes of manifests; a Deep Scan repairs it, so say it now.
    // Nothing of ours writes the store until the plan is built: what is here
    // now is what resume skips.
    let probe = match Storage::open(dest) {
        Err(e @ StorageError::DamagedIndex { .. }) => return Err(e.into()),
        opened => StoreProbe::of(opened.ok().as_ref()),
    };
    let (remote, cdn, client) = resolve(http, code, options).await?;
    let product = match remote.product_config.is_empty() {
        true => None,
        false => crate::tact::product_config::fetch(http, &cdn, &remote.product_config)
            .await
            .inspect_err(|e| tracing::warn!("product config {}: {e}", remote.product_config))
            .ok(),
    };
    let executable = product.as_ref().and_then(|p| match options.cpu {
        Cpu::X86_64 => p.executable.clone(),
        Cpu::Arm64 => p.executable_arm64.clone(),
    });
    // The fallback name is the x86 binary, which an ARM install leaves out.
    if options.cpu == Cpu::Arm64 && executable.is_none() {
        return Err(no_client(options.cpu, code));
    }
    let flavor = match (options.flavor.is_empty(), product.and_then(|p| p.install_dir)) {
        (false, _) => options.flavor.clone(),
        (true, Some(dir)) => dir,
        (true, None) => {
            let derived = match crate::standalone::of(code) {
                Some(game) => game.subfolder.to_owned(),
                None => code.install_dir().into_owned(),
            };
            tracing::info!("no product config for {}: installing into {derived}, derived from the code", code.as_str());
            derived
        }
    };

    let build_text = client.fetch_config(http, &remote.build_config).await?;
    let cdn_text = client.fetch_config(http, &remote.cdn_config).await?;
    // Into the store on the way past: otherwise the client fetches them on
    // first launch (about 1.7 s). Not fatal; that fetch is the fallback.
    let data_dir = dest.join(crate::standalone::data_dir(code));
    for (hash, text) in
        [(&remote.build_config, &build_text), (&remote.cdn_config, &cdn_text)]
    {
        if let Err(e) = crate::tact::config::store(&data_dir, hash, text.as_bytes()) {
            tracing::warn!("could not seed {hash} into the store: {e}");
        }
    }
    // Part of Overwatch is encrypted, with keys the game reads from this.
    if let Some(key_ring) = crate::standalone::key_ring(code, &remote) {
        let keys = client.fetch_config(http, key_ring).await?;
        crate::tact::config::store(&data_dir, key_ring, keys.as_bytes())?;
    }
    let build = BuildConfig::parse(&build_text)?;
    let cdn_config = CdnConfig::parse(&cdn_text)?;
    on_event(Event::Build {
        versions_name: remote.versions_name.clone(),
        build_config: remote.build_config.clone(),
        archives: cdn_config.archives.len(),
    });

    // Manifests are loose: one GET, checked against their content key.
    let fetch_manifest = |pair: Option<KeyPair>, what: &'static str| {
        let client = &client;
        async move {
            let pair = pair.ok_or(InstallError::MissingManifest(what))?;
            let ekey = pair.ekey.ok_or(InstallError::MissingManifest(what))?;
            Ok::<_, InstallError>(client.fetch_loose(http, &ekey, &pair.ckey).await?)
        }
    };

    let encoding_key = build.encoding.ekey.ok_or(InstallError::MissingManifest("encoding"))?;
    let (encoding_blte, encoding) = {
        let (blte, decoded) = client.fetch_loose_blte(http, &encoding_key, &build.encoding.ckey).await?;
        (blte, Encoding::parse(&decoded)?)
    };
    on_event(Event::Encoding { entries: encoding.len() });

    let download_manifest =
        DownloadManifest::parse(&fetch_manifest(build.download, "download").await?)?;
    let install = InstallManifest::parse(&fetch_manifest(build.install, "install").await?)?;
    require_cpu(options.cpu, code, download_manifest.tags())?;
    let locale = shipped_locale(&options.locale, download_manifest.tags());
    let tag_column = options.tag_column_for(code, &locale);
    let tags = TagSet::parse(&tag_column).with_optional(options.optional_tags.clone());
    on_event(Event::Manifests {
        download: download_manifest.len(),
        install: install.len(),
        unknown_tags: tags
            .unknown_names(download_manifest.tags())
            .into_iter()
            .map(str::to_owned)
            .collect(),
    });

    let optional = download_manifest.optional_names(&tags);
    on_event(Event::Optional { names: optional.clone() });

    let wanted = download_manifest.select(&tags);
    on_event(Event::Wanted {
        files: wanted.len(),
        bytes: wanted.iter().map(|e| e.size).sum(),
    });

    // The archive indices. Without these nothing can be located.
    let cache = IndexCache::new(data_dir.join("indices"));
    let mut archives = cdn_config.archive_indices();
    if let Some(limit) = options.limit_archives {
        archives.truncate(limit);
    }
    let wanted_keys: HashSet<EKey> = wanted.iter().map(|e| e.ekey).collect();
    let mut locations = Locations::default();
    let report = cache
        .ensure(
            http,
            &client,
            &archives,
            options.concurrency,
            |step| on_event(Event::Indices(step)),
            |index| {
                locations.absorb(&index, &wanted_keys);
            },
        )
        .await?;
    on_event(Event::IndicesDone {
        cached: report.cached,
        downloaded: report.downloaded,
        bytes: report.bytes,
    });

    let file_index_hash = cdn_config
        .file_index
        .clone()
        .ok_or(InstallError::MissingManifest("file index"))?;
    let size = cdn_config.file_index_size;
    let loose = match cache.cached(&file_index_hash, size, FileIndex::parse) {
        Some(loose) => loose,
        None => {
            let (bytes, loose) = client.fetch_index(http, &file_index_hash, size, FileIndex::parse).await?;
            cache.store(&file_index_hash, &bytes)?;
            loose
        }
    };
    on_event(Event::Loose { files: loose.len() });

    let ckeys = reverse_encoding(&encoding, &wanted_keys);
    on_event(Event::Located { located: locations.len(), wanted: wanted.len() });

    // Skip what the store holds: this is resume.
    let have = |ekey: &EKey| probe.has(ekey);

    let mut plan = Plan::build(
        &wanted,
        &locations,
        &loose,
        &ckeys,
        have,
        PlanOptions { max_gap: options.gap_bytes, ..PlanOptions::default() },
    );
    // No manifest lists the TVFS manifests, and the client reads them at
    // start: left out, its first launch fetches them itself (with the
    // encoding, 190 MiB for wowf 1.60.1.70707, measured 2026-11-03).
    // `vfs-root` repeats `vfs-1`.
    let mut queued = HashSet::new();
    for pair in &build.vfs {
        let Some(ekey) = pair.ekey else { continue };
        if probe.has(&ekey) || !queued.insert(ekey) {
            continue;
        }
        match loose.lookup(&ekey) {
            Some(entry) => plan.loose.push(Loose { ekey, ckey: Some(pair.ckey), size: entry.size }),
            None => tracing::warn!("TVFS manifest {} is not in the file index, left to the client", hex(&ekey)),
        }
    }
    if options.skip_loose {
        plan.loose.clear();
    }
    if let Some(limit) = options.limit_runs {
        plan.runs.truncate(limit);
    }
    on_event(Event::Planned {
        requests: plan.requests(),
        files: plan.files(),
        bytes: plan.bytes(),
        padding: plan.padding(),
        already_present: plan.already_present,
        missing: plan.missing.len(),
    });

    Ok(Prepared {
        plan,
        optional,
        download: download_manifest,
        wanted,
        probe,
        remote,
        cdn,
        client,
        encoding,
        encoding_key,
        encoding_blte,
        install,
        locations,
        loose,
        tags,
        tag_column,
        flavor,
        executable,
    })
}

/// An ARM build has to be on offer: without its tag the selection drops
/// every architecture's binaries and the install could never start. x86_64
/// is not checked, so a build that predates the tag still installs.
fn require_cpu(cpu: Cpu, code: &ProductCode, tags: &[Tag]) -> Result<(), InstallError> {
    match cpu == Cpu::X86_64 || tags.iter().any(|tag| tag.name == cpu.tag()) {
        true => Ok(()),
        false => Err(no_client(cpu, code)),
    }
}

fn no_client(cpu: Cpu, code: &ProductCode) -> InstallError {
    InstallError::NoClientFor { code: code.as_str().to_owned(), cpu: cpu.tag() }
}

#[cfg(test)]
mod cpu_tests {
    use super::*;

    const ARCH: u16 = 2;

    #[test]
    fn an_arm_install_needs_a_build_that_offers_arm() {
        let retail = ProductCode::Retail;
        let x86_only = [Tag::named("Windows", 1), Tag::named("x86_64", ARCH)];
        let both = [Tag::named("Windows", 1), Tag::named("x86_64", ARCH), Tag::named("arm64", ARCH)];

        assert!(matches!(require_cpu(Cpu::Arm64, &retail, &x86_only), Err(InstallError::NoClientFor { .. })));
        assert!(require_cpu(Cpu::Arm64, &retail, &both).is_ok());
    }

    #[test]
    fn an_x86_install_is_never_refused_for_a_missing_tag() {
        assert!(require_cpu(Cpu::X86_64, &ProductCode::Retail, &[Tag::named("Windows", 1)]).is_ok());
    }
}
