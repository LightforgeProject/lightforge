//! Running a prepared plan into the store, and `.build.info` after it.

use std::path::Path;
use std::pin::pin;

use futures_util::future::{self, Either};

use super::prepare::{prepare, Prepared};
use super::{io, Event, InstallError, Options, Summary};
use crate::buildinfo::BuildInfo;
use crate::net::Http;
use crate::product::ProductCode;
use crate::text::hex;
use crate::tact::download::{
    self, extract_install, locate_install, Cancel, Catalog, Downloader, Options as DownloadOptions, Source,
};
use crate::tact::writer::StoreWriter;

/// Run a prepared plan: fetch, extract the install files, and finish the store.
pub async fn execute(
    http: &Http,
    dest: &Path,
    code: &ProductCode,
    options: &Options,
    prepared: Prepared,
    cancel: &Cancel,
    on_event: &mut impl FnMut(Event),
) -> Result<Summary, InstallError> {
    let Prepared {
        plan, remote, cdn, client, encoding, encoding_key, encoding_blte, install, locations, loose, tags,
        tag_column, flavor, executable, optional, download, wanted, probe,
    } = prepared;
    // Planning's, dropped here: the rest of `prepared` would otherwise live
    // until the run ends.
    drop((optional, download, wanted, probe));

    // A staged build is only data: its install files would replace the
    // executable of the build that is being played.
    let install_files = options.install_files && !options.stage;
    // Located now, so the encoding table and the indices go before the
    // download instead of after it.
    let to_extract = match install_files {
        true => locate_install(
            &install.select(&tags),
            Catalog { encoding: &encoding, locations: &locations, loose: &loose },
        ),
        false => Vec::new(),
    };
    drop((encoding, locations, loose, install));

    // Before a byte is fetched: the run ends by writing `.build.info` into
    // the install root, and a root that refuses it would fail hours in. Its
    // permissions can differ from `Data/data`'s (an install from another tool).
    match crate::paths::ensure_writable(dest) {
        Ok(crate::paths::Repaired::Yes) => on_event(Event::Repaired { dir: dest.to_path_buf() }),
        Ok(crate::paths::Repaired::No) => {}
        Err(source) => return Err(InstallError::Unwritable { dir: dest.to_path_buf(), source }),
    }

    let mut writer = StoreWriter::create(dest.join(crate::standalone::data_dir(code)).join("data"))?;
    // Before the first byte: a cancel later removes this build's data by it.
    if !options.stage {
        crate::tact::staged::begin_fetch(
            dest,
            crate::tact::staged::Staged {
                product: code.clone(),
                build_key: remote.build_config.clone(),
                version: remote.versions_name.clone(),
                cdn_path: cdn.path.clone(),
                cdn_hosts: cdn.hosts.clone(),
                cdn_servers: cdn.servers.clone(),
            },
        )?;
    }
    writer.write(&encoding_key, &encoding_blte)?;
    // 141 MB for wowf, not to be held through an hours-long download.
    drop(encoding_blte);
    let source = Source { http, client: &client };
    let download_options = DownloadOptions {
        concurrency: options.concurrency,
        limit: options.limit.clone(),
        checkpoint_bytes: options.checkpoint_bytes,
    };
    let downloader = Downloader::new(download_options.clone());

    let outcome = downloader
        .run(source, &plan, &mut writer, cancel, |p| on_event(Event::Progress(p)))
        .await?;

    let mut install_complete = true;
    let mut install_failed: Vec<(String, String)> = Vec::new();
    if install_files {
        let report = extract_install(
            source,
            &to_extract,
            &dest.join(&flavor),
            &download_options,
            cancel,
            |arrived| {
                if let Some(file) = arrived.file {
                    on_event(Event::InstallFile { path: file.path.clone(), bytes: file.bytes });
                }
            },
        )
        .await?;
        on_event(Event::Extracted { files: report.written.len(), bytes: report.bytes(), unchanged: report.unchanged });
        install_complete = report.is_complete();
        for (path, reason) in &report.failed {
            tracing::warn!("install file {path} failed: {reason}");
        }
        install_failed = report.failed.clone();

        // Only on a complete extraction: a `.flavor.info` beside no game
        // claims a product that is not installed. `.` is a game without
        // flavours.
        if install_complete && flavor != "." {
            let flavor_dir = dest.join(&flavor);
            download::write_flavor_info(&flavor_dir, code).map_err(io(&flavor_dir))?;
        }
    }

    log_failures(&outcome.failed);
    let mut reasons = Vec::new();
    if !outcome.failed.is_empty() {
        reasons.push(format!(
            "{} files failed (first: {})",
            outcome.failed.len(),
            outcome.failed[0].reason
        ));
    }
    if !plan.missing.is_empty() {
        reasons.push(format!("{} keys unlocatable", plan.missing.len()));
    }
    if outcome.cancelled {
        reasons.push("cancelled".to_owned());
    }
    if options.limited() {
        reasons.push("limit options truncated the plan".to_owned());
    }
    if install_files && !install_complete {
        reasons.push(match install_failed.first() {
            Some((path, reason)) => format!(
                "{} install files failed (first: {path}: {reason})",
                install_failed.len()
            ),
            None => "install files incomplete".to_owned(),
        });
    }
    let complete = reasons.is_empty();
    let incomplete_because = reasons.clone();

    let version = if complete && options.stage {
        crate::tact::staged::record(
            dest,
            crate::tact::staged::Staged {
                product: code.clone(),
                build_key: remote.build_config.clone(),
                version: remote.versions_name.clone(),
                cdn_path: cdn.path.clone(),
                cdn_hosts: cdn.hosts.clone(),
                cdn_servers: cdn.servers.clone(),
            },
        )?;
        on_event(Event::Staged { version: remote.versions_name.clone() });
        None
    } else if complete {
        let info_path = dest.join(".build.info");
        // Only a missing file starts fresh: one that will not parse still
        // holds other products' rows.
        let mut info = match BuildInfo::load(&info_path) {
            Ok(info) => info,
            Err(_) if !info_path.exists() => BuildInfo::with_default_schema(),
            Err(source) => return Err(InstallError::Metadata { what: ".build.info", source }),
        };
        info.set_product(
            code,
            &[
                ("Branch", options.region.as_str()),
                ("Active", "1"),
                ("Build Key", &remote.build_config),
                ("CDN Key", &remote.cdn_config),
                ("CDN Path", &cdn.path),
                ("CDN Hosts", &cdn.hosts.join(" ")),
                ("CDN Servers", &cdn.servers.join(" ")),
                ("Tags", &tag_column),
                ("Version", &remote.versions_name),
            ],
        )?;
        if let Some(key_ring) = crate::standalone::key_ring(code, &remote) {
            info.set(code, "KeyRing", key_ring)?;
        }
        info.save(&info_path)
            .map_err(|source| InstallError::Metadata { what: ".build.info", source })?;
        on_event(Event::BuildInfo {
            path: info_path,
            version: remote.versions_name.clone(),
        });
        // Released and now installed: nothing is staged or fetching any more.
        if let Err(e) = crate::tact::staged::clear(dest, code, Some(&remote.build_config)) {
            tracing::warn!("{e}");
        }
        if let Err(e) = crate::tact::staged::end_fetch(dest, code) {
            tracing::warn!("{e}");
        }
        match crate::tact::indices::prune_unnamed(dest) {
            Ok(0) => {}
            Ok(freed) => tracing::info!("removed archive indices no build names: {freed} B"),
            Err(e) => tracing::warn!("could not prune Data/indices: {}", crate::error::chain(&e)),
        }

        // Without `.product.db` Locate answers error 2800. From `.build.info`,
        // so the two agree.
        if let Some(windows_path) = &options.windows_path {
            let record = crate::tact::productdb::ProductInstall::from_build_info(
                &info,
                code,
                &flavor,
                windows_path,
            )?
            .with_countries(&options.account_country, &options.geo_country);
            let path = crate::tact::productdb::upsert(dest, std::slice::from_ref(&record))?;
            on_event(Event::ProductDb { path });

            // And into Agent's registry, or the tile reads Install until a
            // Locate. Skipped without a readable registry (`productdb::register`).
            if let Some(agent_dir) = &options.agent_dir {
                if crate::tact::productdb::register(agent_dir, std::slice::from_ref(&record))? {
                    on_event(Event::Registered { code: code.as_str().to_owned() });
                }
            }
        }
        Some(remote.versions_name.clone())
    } else {
        on_event(Event::Incomplete { reasons });
        None
    };

    let store = writer.finish()?;
    Ok(Summary {
        outcome,
        store,
        missing: plan.missing.len(),
        complete,
        reasons: incomplete_because,
        version,
        flavor,
        executable,
    })
}

/// Prepare and execute in one call, the ordinary path.
pub async fn run(
    http: &Http,
    dest: &Path,
    code: &ProductCode,
    options: &Options,
    cancel: &Cancel,
    mut on_event: impl FnMut(Event),
) -> Result<Summary, InstallError> {
    tracing::info!(
        "install starting: {} region={} locale={} optional={:?} into {} (limit {} B/s)",
        code.as_str(),
        options.region.as_str(),
        options.locale,
        options.optional_tags,
        dest.display(),
        options.limit.bytes_per_second(),
    );
    let started = std::time::Instant::now();
    let mut heartbeat = Heartbeat::new();
    let mut on_event = move |event: Event| {
        log_event(&event, &mut heartbeat);
        on_event(event);
    };
    let result = async {
        // Planning fetches the manifests, two minutes on a slow link (wowf,
        // 2026-11-10), and a pause must not wait on it. Its writes are atomic.
        let prepared = {
            let planning = pin!(prepare(http, dest, code, options, &mut on_event));
            match future::select(planning, pin!(download::cancelled(cancel))).await {
                Either::Left((prepared, _)) => prepared?,
                Either::Right(_) => return Ok(Summary::cancelled(dest.to_path_buf())),
            }
        };
        execute(http, dest, code, options, prepared, cancel, &mut on_event).await
    }
    .await;
    match &result {
        Ok(s) => tracing::info!(
            "install ended after {:.0}s: complete={} stored={} files / {} B, failed={}, cancelled={}, unlocatable={}",
            started.elapsed().as_secs_f64(),
            s.complete,
            s.outcome.files_stored,
            s.outcome.bytes_stored,
            s.outcome.failed.len(),
            s.outcome.cancelled,
            s.missing,
        ),
        Err(e) => tracing::error!(
            "install failed after {:.0}s: {}",
            started.elapsed().as_secs_f64(),
            crate::error::chain(e)
        ),
    }
    result
}

/// How often a running transfer writes a progress line.
const HEARTBEAT: std::time::Duration = std::time::Duration::from_secs(30);

/// Rate-limits the progress line: a few hundred lines per download, not one per file.
struct Heartbeat {
    last: std::time::Instant,
    bytes: u64,
}

impl Heartbeat {
    fn new() -> Self {
        Self { last: std::time::Instant::now(), bytes: 0 }
    }
}

/// Write an event to the log. Per-file events are left out: a retail install
/// has a million of them.
fn log_event(event: &Event, heartbeat: &mut Heartbeat) {
    match event {
        Event::Progress(p) => {
            let since = heartbeat.last.elapsed();
            if since < HEARTBEAT {
                return;
            }
            let rate = p.bytes_stored.saturating_sub(heartbeat.bytes) as f64 / since.as_secs_f64();
            tracing::info!(
                "progress: {}/{} B, {}/{} files, {}/{} requests, {:.1} MiB/s",
                p.bytes_stored,
                p.bytes_total,
                p.files_stored,
                p.files_total,
                p.requests_done,
                p.requests_total,
                rate / (1024.0 * 1024.0),
            );
            *heartbeat = Heartbeat { last: std::time::Instant::now(), bytes: p.bytes_stored };
        }
        Event::InstallFile { .. } => {}
        Event::Incomplete { reasons } => tracing::warn!("install incomplete: {}", reasons.join(", ")),
        Event::Repaired { dir } => {
            tracing::warn!("{} would not take a file; added owner write", dir.display());
        }
        other => tracing::info!("{other:?}"),
    }
}

/// Write what a run could not fetch: the first few with their cause, the rest
/// counted (a dead mirror fails thousands for one reason).
fn log_failures(failed: &[download::Failure]) {
    const NAMED: usize = 20;
    for failure in failed.iter().take(NAMED) {
        tracing::warn!("failed {}: {}", hex(&failure.ekey), failure.reason);
    }
    if failed.len() > NAMED {
        tracing::warn!("... and {} more failed files", failed.len() - NAMED);
    }
}
