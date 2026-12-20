use std::collections::HashSet;
use std::io::{BufReader, Read, Seek};

use super::updates::{effective_channel, update_requests};
use super::{io, Change, Event, ManageError, Options, Report, Unavailable};
use crate::addons;
use crate::addons::catalog::{Catalog, Request, Resolved};
use crate::addons::install::{self, Ledger, Record};
use crate::addons::providers;
use crate::backup::Reason;
use crate::net::Http;

/// Install or update a set of addons.
///
/// `requests` is what to fetch; the ledger decides what can be skipped.
pub async fn install_all(
    http: &Http,
    catalog: Option<&Catalog>,
    requests: &[Request],
    options: &Options,
    mut on_event: impl FnMut(Event),
) -> Result<Report, ManageError> {
    // Read once to decide. The save reads it again: a pin set meanwhile survives.
    let mut ledger = Ledger::load(&options.ledger_path)?;
    ledger.forget_missing(&options.addons_dir);
    let mut written: Vec<(Record, Option<String>)> = Vec::new();
    let mut report = Report::default();

    // A named file only for a picked version; otherwise the newest on the
    // channel. The provider as the ledger keys it: `Curse` typed on the CLI
    // must find the `curse` row.
    let mut asking: Vec<Request> = requests
        .iter()
        .map(|r| {
            let r = Request { provider: addons::Provider::parse(&r.provider).as_str().to_owned(), ..r.clone() };
            Request {
                version_id: options.pinned.then(|| r.version_id.clone()).flatten(),
                channel: Some(effective_channel(&ledger, &r, options)),
                ..r
            }
        })
        .collect();
    let mut seen: HashSet<(String, String)> =
        asking.iter().map(|r| (r.provider.clone(), r.id.clone())).collect();

    let mut backup = options.backup.clone();
    let mut failed = None;
    // One pass for what was asked for, then one for each level of dependencies.
    'passes: while !asking.is_empty() {
        on_event(Event::Resolving { count: asking.len() });
        tracing::info!(
            "addons: resolving {} for {} (reinstall {}, pinned {})",
            asking.len(),
            options.flavor,
            options.reinstall,
            options.pinned
        );
        let resolved = resolve_everywhere(http, catalog, &asking, &options.flavor).await;
        let unavailable = resolved.iter().filter(|(_, r)| r.downloadable().is_none()).count();
        on_event(Event::Resolved {
            ok: resolved.len() - unavailable,
            unavailable,
        });

        let mut required: Vec<Request> = Vec::new();
        for (provider, entry) in &resolved {
            let asked = asking.iter().find(|r| r.provider == *provider && r.id == entry.id);
            let provider = provider.clone();
            // A request naming a file reproduces an exact setup: it becomes a pin.
            let pin = asked.and_then(|r| r.version_id.clone());
            let name = entry.name.clone().unwrap_or_else(|| entry.id.clone());

            if let Some(reason) = entry.unavailable_reason() {
                tracing::warn!("addons: {name} ({provider}/{}) is unavailable: {reason}", entry.id);
                on_event(Event::Unavailable { name: name.clone(), reason: reason.clone() });
                report.unavailable.push(Unavailable {
                    name,
                    reason,
                    website_url: entry.website_url.clone(),
                    github: entry.github_repo(),
                });
                continue;
            }
            // A repair reinstalls even the right file.
            if !options.reinstall && !ledger.needs_update(entry, &provider) {
                on_event(Event::UpToDate { name: name.clone() });
                report.up_to_date.push(name);
                continue;
            }

            // Once per run, before something installed changes. No backup, no change.
            if ledger.find(&provider, &entry.id).is_some() {
                if let Some(plan) = backup.take() {
                    let made = tokio::task::spawn_blocking(move || plan.create(Reason::AddonUpdate))
                        .await
                        .map_err(|e| ManageError::Join(e.to_string()))
                        .and_then(|made| made.map_err(ManageError::from));
                    // Stop here, still saving what was installed so far.
                    if let Err(e) = made {
                        tracing::error!("addons: the settings backup before updating failed, stopping: {}", crate::error::chain(&e));
                        failed = Some(e);
                        break 'passes;
                    }
                }
            }

            // Read before the install overwrites the `.toc` it comes from.
            let before = ledger.find(&provider, &entry.id).map(|record| {
                let version = record.folders.first().and_then(|f| addons::folder_version(&options.addons_dir.join(f)));
                (record.file_id.clone(), version)
            });

            on_event(Event::Downloading { name: name.clone(), bytes: entry.file_length });
            match fetch_and_install(http, entry, &provider, &name, pin.clone(), options, &mut ledger).await {
                Ok(folders) => {
                    if let Some(record) = ledger.find(&provider, &entry.id) {
                        // A repair writes the same file again: nothing changed.
                        if let Some((_, from)) = before.filter(|(file_id, _)| *file_id != record.file_id) {
                            let to = record.folders.first().and_then(|f| addons::folder_version(&options.addons_dir.join(f)));
                            report.updated.push(Change {
                                name: name.clone(),
                                from,
                                to,
                                provider: provider.clone(),
                                id: entry.id.clone(),
                                file_id: record.file_id.clone(),
                            });
                        }
                        written.push((record.clone(), pin));
                    }
                    tracing::info!("addons: installed {name} ({provider}/{}): {folders:?}", entry.id);
                    on_event(Event::Installed { name: name.clone(), folders });
                    report.installed.push(name);
                    // Only what was just written: an addon sitting up to date
                    // does not bring back a dependency the user removed.
                    required.extend(entry.dependencies.iter().map(|id| Request {
                        provider: provider.clone(),
                        id: id.clone(),
                        version_id: None,
                        channel: None,
                    }));
                }
                Err(e) => {
                    let reason = e.to_string();
                    tracing::error!(
                        "addons: could not install {name} ({provider}/{}): {}",
                        entry.id,
                        crate::error::chain(&e)
                    );
                    on_event(Event::Unavailable { name: name.clone(), reason: reason.clone() });
                    report.unavailable.push(Unavailable {
                        name,
                        reason,
                        website_url: entry.website_url.clone(),
                        github: None,
                    });
                }
            }
        }

        asking = required
            .into_iter()
            .filter(|r| ledger.find(&r.provider, &r.id).is_none())
            .filter(|r| seen.insert((r.provider.clone(), r.id.clone())))
            .map(|r| Request { channel: Some(effective_channel(&ledger, &r, options)), ..r })
            .collect();
    }

    tracing::info!(
        "addons: {} installed, {} up to date, {} unavailable",
        report.installed.len(),
        report.up_to_date.len(),
        report.unavailable.len()
    );
    save_merged(&options.ledger_path, written, options.pinned)?;
    match failed {
        Some(e) => Err(e),
        None => Ok(report),
    }
}

/// Write what a pass installed into the ledger as it is now. The user's
/// choices (channel, ignore, auto-update, pin) come from the current row.
pub(super) fn save_merged(path: &std::path::Path, written: Vec<(Record, Option<String>)>, holding: bool) -> Result<(), ManageError> {
    if written.is_empty() {
        return Ok(());
    }
    let mut ledger = Ledger::load(path)?;
    for (mut record, asked) in written {
        if let Some(current) = ledger.find(&record.provider, &record.id) {
            record.channel = current.channel;
            record.ignored = current.ignored;
            record.auto_update = current.auto_update;
            record.pinned =
                pin_after_install(asked, holding, current.pinned.clone(), record.file_id.as_deref());
        }
        ledger.record(record);
    }
    ledger.save(path)?;
    Ok(())
}

/// Update everything the ledger tracks.
pub async fn update_all(
    http: &Http,
    catalog: Option<&Catalog>,
    options: &Options,
    on_event: impl FnMut(Event),
) -> Result<Report, ManageError> {
    let mut ledger = Ledger::load(&options.ledger_path)?;
    ledger.forget_missing(&options.addons_dir);
    let requests = update_requests(&ledger, options.channel);

    let options = Options { pinned: false, reinstall: false, ..options.clone() };
    install_all(http, catalog, &requests, &options, on_event).await
}

/// Resolve a mixed batch: CurseForge through the proxy (it needs a key), the
/// rest client-side, so they work without one. Each result carries its
/// request's provider: ids are only unique per provider.
pub async fn resolve_everywhere(
    http: &Http,
    catalog: Option<&Catalog>,
    requests: &[Request],
    flavor: &str,
) -> Vec<(String, Resolved)> {
    use std::collections::BTreeMap;

    let mut grouped: BTreeMap<crate::addons::Provider, Vec<Request>> = BTreeMap::new();
    for request in requests {
        grouped
            .entry(crate::addons::Provider::parse(&request.provider))
            .or_default()
            .push(request.clone());
    }

    let mut resolved = Vec::with_capacity(requests.len());
    for (provider, batch) in grouped {
        let answers = match (&provider, catalog) {
            // The proxy being down is CurseForge's problem, not GitHub's.
            (crate::addons::Provider::Curse, Some(catalog)) => match catalog.resolve(http, flavor, &batch).await {
                Ok(answers) => answers,
                Err(e) => {
                    tracing::warn!("addons: the CurseForge catalogue did not answer: {}", crate::error::chain(&e));
                    providers::unsupported(&batch, &format!("CurseForge could not be reached: {e}"))
                }
            },
            (crate::addons::Provider::Curse, None) => providers::unsupported(
                &batch,
                "no addon catalog is configured, so CurseForge addons cannot be resolved",
            ),
            _ => providers::resolve(http, &provider, &batch, flavor).await,
        };
        resolved.extend(answers.into_iter().map(|answer| (provider.as_str().to_owned(), answer)));
    }
    resolved
}

/// Fetch one package and write it, updating the ledger entry.
async fn fetch_and_install(
    http: &Http,
    entry: &Resolved,
    provider: &str,
    name: &str,
    pin: Option<String>,
    options: &Options,
    ledger: &mut Ledger,
) -> Result<Vec<String>, ManageError> {
    let url = entry.downloadable().ok_or(ManageError::NoDownload)?;
    // Plain http only to this machine, where the tests' servers are.
    let secure = reqwest::Url::parse(url).is_ok_and(|parsed| {
        parsed.scheme() == "https"
            || (parsed.scheme() == "http"
                && parsed.host_str().and_then(|host| host.parse::<std::net::IpAddr>().ok()).is_some_and(|ip| ip.is_loopback()))
    });
    if !secure {
        return Err(ManageError::InsecureDownload(url.to_owned()));
    }
    // On the game's disk, not in memory: voice packs run to gigabytes.
    install::create_addons_dir(&options.addons_dir)?;
    let interface = options.addons_dir.parent().unwrap_or(&options.addons_dir);
    let mut package = http.download_temp(url, interface, install::MAX_PACKAGE_BYTES).await?;

    // Folders an older build shipped and this one does not go too (unless
    // another record claims them), inside the extract's swap.
    let retire: Vec<String> = ledger
        .find(provider, &entry.id)
        .map(|r| r.folders.clone())
        .unwrap_or_default()
        .into_iter()
        .filter(|folder| {
            !ledger
                .addons
                .iter()
                .any(|r| !(r.provider == provider && r.id == entry.id) && r.folders.contains(folder))
        })
        .collect();

    // The package's folders, not the catalog's: removal deletes these.
    let extracted = {
        let (md5, label, addons_dir) = (entry.md5.clone(), name.to_owned(), options.addons_dir.clone());
        tokio::task::spawn_blocking(move || -> Result<install::Extracted, ManageError> {
            let path = package.path().to_owned();
            // The download shares this handle's position, left at the end.
            package.rewind().map_err(io(&path))?;
            verify_md5(BufReader::new(&mut package), &path, md5.as_deref(), &label)?;
            package.rewind().map_err(io(&path))?;
            Ok(install::extract(BufReader::new(&mut package), &addons_dir, &retire)?)
        })
        .await
        .map_err(|e| ManageError::Join(e.to_string()))??
    };
    // The user's choices carry over from the old record.
    let chosen = ledger.find(provider, &entry.id).cloned().unwrap_or_default();
    ledger.record(Record {
        provider: provider.to_owned(),
        id: entry.id.clone(),
        name: name.to_owned(),
        file_id: entry.file_id.clone(),
        folders: extracted.folders.clone(),
        channel: chosen.channel,
        build: entry.channel,
        ignored: chosen.ignored,
        auto_update: chosen.auto_update,
        pinned: pin_after_install(pin, options.pinned, chosen.pinned, entry.file_id.as_deref()),
        // When this build arrived.
        installed_at: Some(install::today()),
        // From this reply: a project can move. An older proxy sends none.
        website_url: entry.website_url.clone(),
        author_url: entry.author_url.clone(),
        source_url: entry.source_url.clone(),
    });
    Ok(extracted.folders)
}

/// What an addon is pinned to once a file has been installed over it.
///
/// `asked` pins only when `holding` (a picked version); otherwise the old pin
/// carries over. Either way only while it names the file now on disk.
pub(super) fn pin_after_install(
    asked: Option<String>,
    holding: bool,
    held: Option<String>,
    installed: Option<&str>,
) -> Option<String> {
    asked
        .filter(|_| holding)
        .or(held)
        .filter(|pin| Some(pin.as_str()) == installed)
}

/// Check a package against a published MD5, when there is one.
///
/// CurseForge and WoWInterface publish one. A mismatch fails before anything is written.
pub(super) fn verify_md5(
    mut package: impl Read,
    path: &std::path::Path,
    expected: Option<&str>,
    name: &str,
) -> Result<(), ManageError> {
    let Some(expected) = expected else {
        return Ok(());
    };
    let mut context = md5::Context::new();
    std::io::copy(&mut package, &mut context).map_err(io(path))?;
    let actual = format!("{:x}", context.finalize());
    if !actual.eq_ignore_ascii_case(expected) {
        return Err(ManageError::Checksum {
            name: name.to_owned(),
            expected: expected.to_owned(),
            actual,
        });
    }
    Ok(())
}
