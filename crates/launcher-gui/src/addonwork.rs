//! Driving [`lightforge_core::addons`] from the GUI.
//!
//! Scanning is a disk read and goes off-thread; importing and updating are
//! network work that publishes into a `watch` channel the dashboard samples on
//! its timer, the same way downloads and provisioning do.

use std::collections::HashMap;
use std::path::PathBuf;

use lightforge_core::error::chain;

use crate::tasks::Problem;
use lightforge_core::addons::catalog::{Catalog, Request};
use lightforge_core::addons::history::{self, History, Trigger};
use lightforge_core::addons::manage::{self, Event, Options, Report};
use lightforge_core::addons::richtext;
use lightforge_core::addons::{self, Channel, Collection, Installed, Ledger, Record};
use lightforge_core::net::Http;
use lightforge_core::paths::{AppDirs, Layout};
use lightforge_core::product::ProductCode;

/// One row of the addon list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub folder: String,
    pub title: String,
    pub version: String,
    /// Set when Lightforge installed it, only these can be updated or removed.
    pub managed: Option<Managed>,
    /// Folders belonging to a managed addon other than its first are shown as
    /// children, not as separate addons.
    pub child_of: Option<String>,
    /// The game client would call it out of date; see `addons::Client`.
    pub out_of_date: bool,
    /// Required addons that are not installed, by folder name; on a
    /// package's first folder, its other folders' too.
    pub missing: Vec<String>,
    /// The package's other folders, listed under this row.
    pub children: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Managed {
    pub provider: String,
    pub id: String,
    /// This addon's own channel, or `None` when it follows the default.
    pub channel: Option<Channel>,
    /// Left out of everything that updates in bulk.
    pub ignored: bool,
    /// This addon's own auto-update choice, or `None` when it follows the
    /// app-wide default.
    pub auto_update: Option<bool>,
    /// The catalog file id installed, which is what a pin would hold.
    pub file_id: Option<String>,
    /// The file id this addon is held at, when it is pinned.
    pub pinned: Option<String>,
    /// The day this build was installed, `YYYY-MM-DD`. `None` for anything
    /// installed before Lightforge started recording it.
    pub installed_at: Option<String>,
    /// Links the ledger recorded at install time, each optional.
    pub website_url: Option<String>,
    pub author_url: Option<String>,
    pub source_url: Option<String>,
}

impl Managed {
    /// Where "Support the author" goes: the repository (a Sponsor button,
    /// usually) before the author's page. No catalogue has a donation field.
    pub fn support_url(&self) -> Option<&str> {
        self.source_url.as_deref().or(self.author_url.as_deref())
    }
}

/// What the addon screen shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listing {
    pub rows: Vec<Row>,
    /// Ledger entries whose folders are actually on disk.
    pub managed: usize,
    /// Ledger entries whose folders are gone: non-zero only for a library
    /// that cannot be read.
    pub stale: usize,
    pub dir: PathBuf,
    /// Why the ledger could not be read, when it could not.
    pub problem: Option<String>,
    /// Folders two providers' records both claim, with the providers.
    pub shared: Vec<(String, Vec<String>)>,
    /// What update passes did here, newest first.
    pub history: Vec<history::Run>,
}

/// Scan a product's addons and fold in what the ledger knows.
pub async fn list(layout: Layout, code: ProductCode) -> Listing {
    tokio::task::spawn_blocking(move || {
        let dir = layout.addons_dir(&code);
        let version = lightforge_core::buildinfo::BuildInfo::load(layout.build_info(&code))
            .ok()
            .and_then(|info| info.get(&code, lightforge_core::buildinfo::COL_VERSION).ok().map(str::to_owned));
        let installed = addons::scan(&dir, &addons::Client::of(&code, version.as_deref())).unwrap_or_default();
        let path = AppDirs::discover()
            .ok()
            .map(|dirs| manage::ledger_path(dirs.data_dir(), &dir, &code));
        // An unreadable ledger is said, not shown as "nothing managed".
        let (mut ledger, problem) = match path.as_ref().map(|path| Ledger::load(path)) {
            Some(Ok(ledger)) => (ledger, None),
            Some(Err(e)) => (Ledger::default(), Some(chain(&e))),
            None => (Ledger::default(), None),
        };

        // Reconciled only against a readable directory and a loaded ledger.
        if dir.is_dir() && problem.is_none() {
            let dropped = ledger.prune_missing(&dir);
            if !dropped.is_empty() {
                if let Some(path) = &path {
                    // Unsaved, the dropped entries come back next time.
                    if let Err(e) = ledger.save(path) {
                        tracing::warn!("could not save the addon ledger {}: {}", path.display(), chain(&e));
                    }
                }
                crate::trace::mark(format_args!(
                    "dropped from the addon ledger, folders gone: {}",
                    dropped.join(", ")
                ));
            }
        }

        let present: std::collections::BTreeSet<&str> =
            installed.iter().map(|a| a.folder.as_str()).collect();
        let managed = ledger
            .addons
            .iter()
            .filter(|record| record.folders.iter().any(|f| present.contains(f.as_str())))
            .count();

        Listing {
            managed,
            stale: ledger.addons.len() - managed,
            rows: rows_from(&installed, &ledger),
            dir,
            problem,
            shared: ledger.shared_folders(),
            history: path.map(|path| History::load(&History::path_for(&path)).runs).unwrap_or_default(),
        }
    })
    .await
    .unwrap_or_default()
}

/// Turn a scan plus a ledger into display rows.
///
/// The ledger groups: a package's first folder is the addon, the rest its
/// children, not eleven BigWigs rows.
pub fn rows_from(installed: &[Installed], ledger: &Ledger) -> Vec<Row> {
    // The record, and the folder heading its package (empty for the head).
    type Owner<'a> = (&'a Record, &'a str);
    let mut owner: std::collections::BTreeMap<&str, Owner<'_>> = Default::default();
    for record in &ledger.addons {
        for (position, folder) in record.folders.iter().enumerate() {
            let head = match position {
                0 => "",
                _ => record.folders[0].as_str(),
            };
            owner.insert(folder, (record, head));
        }
    }

    let missing = addons::missing_dependencies(installed);
    let mut rows: Vec<Row> = installed
        .iter()
        .map(|addon: &Installed| {
            let known = owner.get(addon.folder.as_str());
            Row {
                out_of_date: addon.out_of_date,
                missing: missing.iter().filter(|(folder, _)| *folder == addon.folder).map(|(_, dep)| dep.clone()).collect(),
                folder: addon.folder.clone(),
                title: addon.title.clone().unwrap_or_else(|| addon.folder.clone()),
                version: addon.version.clone().unwrap_or_else(|| "—".to_owned()),
                managed: known.map(|(record, _)| Managed {
                    provider: record.provider.clone(),
                    id: record.id.clone(),
                    channel: record.channel,
                    ignored: record.ignored,
                    auto_update: record.auto_update,
                    file_id: record.file_id.clone(),
                    pinned: record.pinned.clone(),
                    website_url: record.website_url.clone(),
                    author_url: record.author_url.clone(),
                    source_url: record.source_url.clone(),
                    installed_at: record.installed_at.clone(),
                }),
                child_of: known
                    .map(|(_, head)| *head)
                    .filter(|head| !head.is_empty())
                    .map(str::to_owned),
                children: 0,
            }
        })
        .collect();

    // Gathered here once, not by every row on every frame.
    let mut packages: HashMap<String, (usize, Vec<String>)> = HashMap::new();
    for row in &rows {
        if let Some(head) = &row.child_of {
            let (children, needs) = packages.entry(head.clone()).or_default();
            *children += 1;
            needs.extend(row.missing.iter().cloned());
        }
    }
    for row in &mut rows {
        if let Some((children, needs)) = packages.remove(&row.folder) {
            row.children = children;
            row.missing.extend(needs);
        }
        row.missing.sort();
        row.missing.dedup();
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_dependency_lands_on_the_row_that_needs_it() {
        let core = Installed { dependencies: vec!["BigWigs".to_owned()], ..installed("BigWigs_Core", "v427.8") };
        let rows = rows_from(&[core, installed("Details", "1.0")], &Ledger::default());
        assert_eq!(rows[0].missing, ["BigWigs"]);
        assert!(rows[1].missing.is_empty());
    }

    #[test]
    fn a_package_row_carries_its_other_folders_and_their_needs() {
        let head = installed("BigWigs", "v427.8");
        let core = Installed { dependencies: vec!["LibDBIcon".to_owned()], ..installed("BigWigs_Core", "v427.8") };
        let mut ledger = Ledger::default();
        ledger.record(Record {
            provider: "curse".into(),
            id: "2382".into(),
            name: "BigWigs".into(),
            folders: vec!["BigWigs".into(), "BigWigs_Core".into()],
            ..Default::default()
        });

        let rows = rows_from(&[head, core], &ledger);
        assert_eq!((rows[0].children, rows[0].missing.as_slice()), (1, ["LibDBIcon".to_owned()].as_slice()));
    }

    fn installed(folder: &str, version: &str) -> Installed {
        Installed {
            folder: folder.to_owned(),
            path: PathBuf::from(folder),
            title: Some(folder.to_owned()),
            version: Some(version.to_owned()),
            author: None,
            ids: Default::default(),
            interfaces: Vec::new(),
            dependencies: Vec::new(),
            out_of_date: false,
        }
    }

    #[test]
    fn support_goes_to_the_repository_first_and_to_nowhere_when_there_is_none() {
        let with = |source: Option<&str>, author: Option<&str>| Managed {
            provider: "curse".into(),
            id: "65387".into(),
            source_url: source.map(str::to_owned),
            author_url: author.map(str::to_owned),
            ..Managed::default()
        };

        // A repository is where a Sponsor button lives, so it wins.
        assert_eq!(
            with(Some("https://github.com/WeakAuras/WeakAuras2"), Some("https://x/author"))
                .support_url(),
            Some("https://github.com/WeakAuras/WeakAuras2"),
        );
        // With no repository the author's provider page is better than nothing.
        assert_eq!(with(None, Some("https://x/author")).support_url(), Some("https://x/author"));
        // And an addon installed before the ledger kept these offers neither,
        // which is the menu one line shorter, not a link to nowhere.
        assert_eq!(with(None, None).support_url(), None);
    }

    #[test]
    fn the_links_an_install_recorded_reach_the_row() {
        let scan = vec![installed("WeakAuras", "5.21.1")];
        let mut ledger = Ledger::default();
        ledger.record(Record {
            provider: "curse".into(),
            id: "65387".into(),
            name: "WeakAuras".into(),
            folders: vec!["WeakAuras".into()],
            website_url: Some("https://www.curseforge.com/wow/addons/weakauras-2".into()),
            source_url: Some("https://github.com/WeakAuras/WeakAuras2".into()),
            ..Default::default()
        });

        let rows = rows_from(&scan, &ledger);
        let managed = rows[0].managed.as_ref().expect("the ledger knows this folder");
        assert_eq!(
            managed.website_url.as_deref(),
            Some("https://www.curseforge.com/wow/addons/weakauras-2"),
        );
        assert_eq!(managed.support_url(), Some("https://github.com/WeakAuras/WeakAuras2"));
    }

    #[test]
    fn a_multi_folder_package_is_one_addon_with_children() {
        let scan = vec![
            installed("BigWigs", "v424.8"),
            installed("BigWigs_Core", "v424.8"),
            installed("BigWigs_Options", "v424.8"),
        ];
        let mut ledger = Ledger::default();
        ledger.record(Record {
            provider: "wowinterface".into(),
            id: "5086".into(),
            name: "BigWigs".into(),
            file_id: Some("v424.8".into()),
            folders: vec!["BigWigs".into(), "BigWigs_Core".into(), "BigWigs_Options".into()],
            channel: None,
            ..Default::default()
        });

        let rows = rows_from(&scan, &ledger);
        let heads: Vec<&Row> = rows.iter().filter(|r| r.child_of.is_none()).collect();

        // One addon on screen, not three.
        assert_eq!(heads.len(), 1);
        assert_eq!(heads[0].folder, "BigWigs");
        assert!(heads[0].managed.is_some());
        // The other two are children of it, so they get no Remove button.
        assert_eq!(rows[1].child_of.as_deref(), Some("BigWigs"));
        assert_eq!(rows[2].child_of.as_deref(), Some("BigWigs"));
    }

    #[test]
    fn a_hand_installed_addon_is_listed_but_not_managed() {
        let scan = vec![installed("HandInstalled", "1.0")];
        let rows = rows_from(&scan, &Ledger::default());

        assert_eq!(rows.len(), 1);
        // No managed marker means the UI offers no Remove: Lightforge did not
        // put it there and must not delete it.
        assert!(rows[0].managed.is_none());
        assert!(rows[0].child_of.is_none());
    }

    #[test]
    fn a_rows_channel_comes_from_the_ledger_and_children_do_not_lose_it() {
        let mut ledger = Ledger::default();
        ledger.record(Record {
            provider: "curse".into(),
            id: "2382".into(),
            name: "BigWigs".into(),
            file_id: None,
            folders: vec!["BigWigs".into(), "BigWigs_Options".into()],
            channel: Some(Channel::Beta),
            ..Default::default()
        });

        let scan = vec![installed("BigWigs", "1.0"), installed("BigWigs_Options", "1.0")];
        let rows = rows_from(&scan, &ledger);

        let head = rows.iter().find(|r| r.folder == "BigWigs").unwrap();
        assert_eq!(head.managed.as_ref().unwrap().channel, Some(Channel::Beta));
        // The picker is only drawn on the head row, but a child carrying the
        // wrong channel would be a lie waiting to be shown.
        let child = rows.iter().find(|r| r.folder == "BigWigs_Options").unwrap();
        assert_eq!(child.managed.as_ref().unwrap().channel, Some(Channel::Beta));
        assert_eq!(child.child_of.as_deref(), Some("BigWigs"));
    }

    #[test]
    fn an_ignored_addon_reaches_the_row_and_leaves_the_update_set() {
        let mut ledger = Ledger::default();
        ledger.record(Record {
            provider: "curse".into(),
            id: "2382".into(),
            name: "BigWigs".into(),
            folders: vec!["BigWigs".into(), "BigWigs_Core".into()],
            ignored: true,
            ..Default::default()
        });

        let rows = rows_from(&[installed("BigWigs", "1.0"), installed("BigWigs_Core", "1.0")], &ledger);
        // Both folders carry it: the child row is the same addon, so it must
        // not read as managed-and-updating while its parent is ignored.
        assert!(rows.iter().all(|row| row.managed.as_ref().unwrap().ignored));
        assert!(manage::update_requests(&ledger, Channel::Stable).is_empty());
    }

    #[test]
    fn an_addons_own_auto_update_choice_reaches_the_row() {
        let mut ledger = Ledger::default();
        ledger.record(Record {
            provider: "curse".into(),
            id: "2382".into(),
            name: "BigWigs".into(),
            folders: vec!["BigWigs".into()],
            auto_update: Some(false),
            ..Default::default()
        });

        let rows = rows_from(&[installed("BigWigs", "1.0")], &ledger);
        // `None` and `Some(false)` mean different things to the row, one
        // follows the app's default, the other overrides it, so the row has
        // to carry the choice itself, not a resolved boolean.
        assert_eq!(rows[0].managed.as_ref().unwrap().auto_update, Some(false));
        assert!(manage::auto_update_requests(&ledger, Channel::Stable, true).is_empty());
    }

    #[test]
    fn a_pinned_addon_reaches_the_row_with_the_file_it_is_held_at() {
        let mut ledger = Ledger::default();
        ledger.record(Record {
            provider: "curse".into(),
            id: "2382".into(),
            name: "BigWigs".into(),
            file_id: Some("100".into()),
            folders: vec!["BigWigs".into()],
            pinned: Some("100".into()),
            ..Default::default()
        });

        let rows = rows_from(&[installed("BigWigs", "1.0")], &ledger);
        let managed = rows[0].managed.as_ref().unwrap();
        // The row needs both: the pin to know it is held, and the installed
        // file so the menu can offer to pin an addon that is not.
        assert_eq!(managed.pinned.as_deref(), Some("100"));
        assert_eq!(managed.file_id.as_deref(), Some("100"));
        assert!(manage::update_requests(&ledger, Channel::Stable).is_empty());
    }

    #[test]
    fn a_stale_ledger_entry_is_not_counted_as_managed() {
        // Seen for real: the game folder was deleted by hand and the screen
        // then read "0 installed · 1 managed", which is a contradiction.
        let mut ledger = Ledger::default();
        ledger.record(Record {
            provider: "wowinterface".into(),
            id: "5086".into(),
            name: "BigWigs".into(),
            file_id: None,
            folders: vec!["BigWigs".into()],
            channel: None,
            ..Default::default()
        });

        let present: std::collections::BTreeSet<&str> = Default::default();
        let managed = ledger
            .addons
            .iter()
            .filter(|r| r.folders.iter().any(|f| present.contains(f.as_str())))
            .count();
        assert_eq!(managed, 0);
        assert_eq!(ledger.addons.len() - managed, 1, "it is stale, not managed");
    }

    #[test]
    fn a_ledger_entry_whose_folders_are_gone_does_not_invent_rows() {
        let mut ledger = Ledger::default();
        ledger.record(Record {
            provider: "curse".into(),
            id: "1".into(),
            name: "Deleted".into(),
            file_id: None,
            folders: vec!["Deleted".into()],
            channel: None,
            ..Default::default()
        });

        // The scan is the truth about what exists on disk.
        assert!(rows_from(&[], &ledger).is_empty());
    }
}

/// Live progress of an import or update.
#[derive(Debug, Clone, Default)]
pub struct Progress {
    pub line: String,
    pub done: usize,
    pub total: usize,
}

/// The same options the work functions build, for a caller that only needs to
/// read or write the ledger, setting one addon's channel, say.
pub fn manage_options(layout: &Layout, code: &ProductCode, channel: Channel) -> Option<Options> {
    options(layout, code, false, channel)
}

fn options(
    layout: &Layout,
    code: &ProductCode,
    pinned: bool,
    channel: Channel,
) -> Option<Options> {
    let dirs = AppDirs::discover().ok()?;
    Some(Options {
        flavor: addons::flavor_of(code).to_owned(),
        addons_dir: layout.addons_dir(code),
        ledger_path: manage::ledger_path(dirs.data_dir(), &layout.addons_dir(code), code),
        pinned,
        reinstall: false,
        channel,
        backup: Some(crate::tasks::settings_backup(layout, &dirs, code)),
    })
}

/// What reaches the addon providers: the client, and the catalogue the
/// config in memory names, so no call reads `config.toml` again.
#[derive(Debug, Clone)]
pub struct Remote {
    pub http: Option<Http>,
    pub catalog: Catalog,
}

/// Install everything a pasted token names.
pub async fn import(
    remote: Remote,
    layout: Layout,
    code: ProductCode,
    token: String,
    channel: Channel,
    tx: tokio::sync::watch::Sender<Progress>,
) -> Result<Report, Problem> {
    let collection = Collection::parse(&token).map_err(|e| Problem::of(&e))?;
    let requests = manage::requests_from(&collection);
    if requests.is_empty() {
        return Err("that token names no addons Lightforge can install".into());
    }
    // The newest of each on its channel, never the token's own files: an
    // import pinned to them never updated, with nothing on screen saying why.
    run(remote, layout, code, requests, Mode::default(), channel, tx).await
}

/// Update everything the ledger tracks.
pub async fn update(
    remote: Remote,
    layout: Layout,
    code: ProductCode,
    channel: Channel,
    tx: tokio::sync::watch::Sender<Progress>,
) -> Result<Report, Problem> {
    let dirs = AppDirs::discover().map_err(|e| Problem::of(&e))?;
    let ledger = installed_ledger(&dirs, &layout, &code)?;
    let requests = manage::update_requests(&ledger, channel);

    if requests.is_empty() {
        return Ok(Report::default());
    }
    run(remote, layout, code, requests, Mode::default(), channel, tx).await
}

/// The ledger as far as it still describes what is on disk.
///
/// Records whose folders are gone are left out, in memory only, or an update
/// fetches them again.
fn installed_ledger(dirs: &AppDirs, layout: &Layout, code: &ProductCode) -> Result<Ledger, Problem> {
    let dir = layout.addons_dir(code);
    let mut ledger = Ledger::load(&manage::ledger_path(dirs.data_dir(), &dir, code))
        .map_err(|e| Problem::of(&e))?;
    ledger.prune_missing(&dir);
    Ok(ledger)
}

/// Update the addons that update themselves, with nobody watching.
///
/// `None` when there is nothing to do.
pub async fn auto_update(
    remote: Remote,
    layout: Layout,
    code: ProductCode,
    channel: Channel,
    default_auto: bool,
    tx: tokio::sync::watch::Sender<Progress>,
) -> Result<AutoPass, Problem> {
    let dirs = AppDirs::discover().map_err(|e| Problem::of(&e))?;
    let ledger = installed_ledger(&dirs, &layout, &code)?;
    let requests = manage::auto_update_requests(&ledger, channel, default_auto);

    if requests.is_empty() {
        return Ok(AutoPass::Nothing);
    }
    // A game already running in the prefix, one this run of Lightforge did
    // not start, has the addons loaded and writes beside them on exit.
    let in_game = {
        let layout = layout.clone();
        tokio::task::spawn_blocking(move || !lightforge_core::preflight::games_running(&layout).is_empty())
            .await
            .unwrap_or(true)
    };
    if in_game {
        let skipped = history::Run::problem(Trigger::Automatic, "skipped: a game was running".to_owned());
        History::record(&manage::ledger_path(dirs.data_dir(), &layout.addons_dir(&code), &code), skipped);
        return Ok(AutoPass::Skipped);
    }
    let mode = Mode { trigger: Trigger::Automatic, ..Mode::default() };
    run(remote, layout, code, requests, mode, channel, tx).await.map(|report| AutoPass::Ran(Box::new(report)))
}

/// How an unattended pass ended.
#[derive(Debug, Clone)]
pub enum AutoPass {
    /// No addon of this game updates itself.
    Nothing,
    /// A game started outside Lightforge had the addons loaded.
    Skipped,
    Ran(Box<Report>),
}

/// How one run differs from an ordinary install.
///
#[derive(Debug, Clone, Copy, Default)]
struct Mode {
    /// Honour the version ids the requests name, instead of taking the newest.
    pinned: bool,
    /// Install over what is there even when the ledger says it is current.
    reinstall: bool,
    /// What the update history calls it.
    trigger: Trigger,
}

async fn run(
    remote: Remote,
    layout: Layout,
    code: ProductCode,
    requests: Vec<Request>,
    mode: Mode,
    channel: Channel,
    tx: tokio::sync::watch::Sender<Progress>,
) -> Result<Report, Problem> {
    let options = Options {
        reinstall: mode.reinstall,
        ..options(&layout, &code, mode.pinned, channel)
            .ok_or("no data directory available")?
    };
    let http = remote.http.ok_or(crate::tasks::NO_HTTP)?;

    let total = requests.len();
    let mut progress = Progress { total, ..Progress::default() };
    let on_event = move |event: Event| {
        match event {
            Event::Resolving { count } => {
                // Dependencies add to the count once their addons are written.
                progress.total = progress.done + count;
                progress.line = format!("resolving {count} addons…");
            }
            Event::Resolved { ok, unavailable } => {
                progress.line = format!("{ok} available, {unavailable} not")
            }
            Event::Downloading { name, bytes } => {
                progress.line = match bytes {
                    Some(bytes) => format!("fetching {name}, {}…", crate::format::size_of(bytes)),
                    None => format!("fetching {name}…"),
                };
            }
            Event::Installed { name, .. } => {
                progress.done += 1;
                progress.line = format!("installed {name}");
            }
            Event::UpToDate { name } => {
                progress.done += 1;
                progress.line = format!("{name} is up to date");
            }
            Event::Unavailable { name, .. } => {
                progress.done += 1;
                progress.line = format!("{name} unavailable");
            }
        }
        let _ = tx.send(progress.clone());
    };

    let result = manage::install_all(&http, Some(&remote.catalog), &requests, &options, on_event).await;
    let entry = match &result {
        Ok(report) => history::Run::of(report, mode.trigger),
        Err(e) if mode.trigger == Trigger::Automatic => {
            Some(history::Run::problem(Trigger::Automatic, format!("check failed: {}", chain(e))))
        }
        Err(_) => None,
    };
    if let Some(entry) = entry {
        History::record(&options.ledger_path, entry);
    }
    result.map_err(|e| Problem::of(&e))
}

/// Search every provider that can answer.
///
/// An empty query asks for the most-downloaded addons instead.
pub async fn search(remote: Remote, code: ProductCode, query: String) -> SearchOutcome {
    use lightforge_core::addons::browse;

    // Still answered with its query, or the reply would look stale and be asked again.
    let (Ok(dirs), Some(http)) = (AppDirs::discover(), remote.http) else {
        return SearchOutcome { query, ..SearchOutcome::default() };
    };

    let flavor = addons::flavor_of(&code);
    let results = match query.is_empty() {
        true => browse::popular(&http, Some(&remote.catalog), dirs.cache_dir(), flavor, 30).await,
        false => {
            browse::search(&http, Some(&remote.catalog), dirs.cache_dir(), &query, flavor, 30).await
        }
    };

    SearchOutcome {
        query,
        listings: results.listings,
        problems: results.problems,
    }
}

/// A completed search, kept with its query so a late reply cannot overwrite
/// the results of a newer one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchOutcome {
    pub query: String,
    pub listings: Vec<lightforge_core::addons::browse::Listing>,
    pub problems: Vec<String>,
}

/// Install one addon by provider and id.
pub async fn install_one(
    remote: Remote,
    layout: Layout,
    code: ProductCode,
    provider: String,
    id: String,
    channel: Channel,
    tx: tokio::sync::watch::Sender<Progress>,
) -> Result<Report, Problem> {
    run(
        remote,
        layout,
        code,
        // `install_all` fills the channel in from the ledger or the default.
        vec![Request { provider, id, version_id: None, channel: None }],
        Mode::default(),
        channel,
        tx,
    )
    .await
}

/// Recognise hand-installed addons and take them into the ledger.
pub async fn adopt(
    remote: Remote,
    layout: Layout,
    code: ProductCode,
    channel: Channel,
) -> Result<Vec<manage::Adopted>, String> {
    let options =
        options(&layout, &code, false, channel).ok_or("no data directory available")?;
    let http = remote.http.ok_or(crate::tasks::NO_HTTP)?;
    manage::adopt(&http, Some(&remote.catalog), &options)
        .await
        .map_err(|e| chain(&e))
}

/// Every build the catalogue offers for one addon, newest first.
///
/// Only CurseForge publishes a file list; others give an empty one.
pub async fn versions(
    remote: Remote,
    code: ProductCode,
    provider: String,
    id: String,
) -> Result<Vec<lightforge_core::addons::catalog::FileInfo>, String> {
    if addons::Provider::parse(&provider) != addons::Provider::Curse {
        return Ok(Vec::new());
    }
    let Remote { http, catalog } = remote;
    let http = http.ok_or(crate::tasks::NO_HTTP)?;
    catalog
        .files(&http, &id, addons::flavor_of(&code), VERSION_CHOICES)
        .await
        .map_err(|e| chain(&e))
}

/// Everything the detail view shows about one addon: the project, its
/// description and the changelog of one build, the newest by default.
///
/// One fetch, one spinner; a missing changelog is ordinary.
#[derive(Debug, Clone)]
pub struct Detail {
    pub project: lightforge_core::addons::catalog::Project,
    pub description: Option<richtext::Document>,
    pub changelog: Option<richtext::Document>,
    /// The build the changelog belongs to, for the heading above it.
    pub changelog_build: Option<String>,
}

/// Reads one addon's project, description, and the changelog of `build` (a
/// file id) or of the newest build.
///
/// CurseForge only: the other providers publish no description endpoint, and
/// the detail view falls back to the summary the search already returned.
pub async fn detail(
    remote: Remote,
    code: ProductCode,
    provider: String,
    id: String,
    build: Option<String>,
) -> Result<Detail, String> {
    if addons::Provider::parse(&provider) != addons::Provider::Curse {
        return Err("only CurseForge addons have a detail page".to_owned());
    }
    let Remote { http, catalog } = remote;
    let http = http.ok_or(crate::tasks::NO_HTTP)?;

    // The project is the only part that must succeed, it carries the name,
    // the author and the link out. The rest is enrichment.
    let project = catalog.project(&http, &id).await.map_err(|e| chain(&e))?;

    let description = catalog.description(&http, &id).await.ok();

    // The file list only names the build for the heading; a build older
    // than the list still gets its changelog, under a plain heading.
    let limit = if build.is_some() { VERSION_CHOICES } else { 1 };
    let files = catalog.files(&http, &id, addons::flavor_of(&code), limit).await.unwrap_or_default();
    let (file_id, changelog_build) = match build {
        Some(file_id) => {
            let named = files.into_iter().find(|f| f.file_id == file_id).and_then(|f| f.display_name);
            (Some(file_id), named)
        }
        None => match files.into_iter().next() {
            Some(newest) => (Some(newest.file_id), newest.display_name),
            None => (None, None),
        },
    };
    let changelog = match &file_id {
        Some(file_id) => catalog.changelog(&http, &id, file_id).await.ok(),
        None => None,
    };

    Ok(Detail { project, description, changelog, changelog_build })
}

/// How many builds back a picker offers.
///
/// The proxy caps it at fifty.
const VERSION_CHOICES: usize = 20;

/// Install one exact build and hold the addon at it.
///
/// Pinned, or the next pass undoes the downgrade.
pub async fn install_version(
    remote: Remote,
    layout: Layout,
    code: ProductCode,
    provider: String,
    id: String,
    file_id: String,
    tx: tokio::sync::watch::Sender<Progress>,
) -> Result<Report, Problem> {
    run(
        remote,
        layout,
        code,
        vec![Request { provider, id, version_id: Some(file_id), channel: None }],
        Mode { pinned: true, ..Mode::default() },
        // No channel is consulted: naming the file *is* the choice, and the
        // channel only ever decides which file to pick when nobody has.
        Channel::default(),
        tx,
    )
    .await
}

/// Fetch one addon again and replace the folders it wrote.
///
/// A pinned addon gets its pinned version back, read from the ledger.
pub async fn reinstall_one(
    remote: Remote,
    layout: Layout,
    code: ProductCode,
    provider: String,
    id: String,
    channel: Channel,
    tx: tokio::sync::watch::Sender<Progress>,
) -> Result<Report, Problem> {
    let dirs = AppDirs::discover().map_err(|e| Problem::of(&e))?;
    let ledger = Ledger::load(&manage::ledger_path(dirs.data_dir(), &layout.addons_dir(&code), &code))
        .map_err(|e| Problem::of(&e))?;
    let pinned_file = ledger.find(&provider, &id).and_then(|record| record.pinned.clone());

    run(
        remote,
        layout,
        code,
        vec![Request {
            provider,
            id,
            version_id: pinned_file.clone(),
            channel: None,
        }],
        Mode { pinned: pinned_file.is_some(), reinstall: true, ..Mode::default() },
        channel,
        tx,
    )
    .await
}

/// A token naming everything Lightforge installed for this product.
///
/// From the ledger: an addon Lightforge did not install has no id to name.
pub fn export(layout: &Layout, code: &ProductCode) -> Result<String, String> {
    // Reads the ledger and resolves nothing, so the channel is never consulted.
    let options =
        options(layout, code, false, Channel::default()).ok_or("no data directory available")?;
    let ledger = Ledger::load(&options.ledger_path).map_err(|e| chain(&e))?;

    let collection = addons::Collection {
        collection_name: format!("Lightforge · {}", code.as_str()),
        client_type: addons::Collection::client_type_of(code).to_owned(),
        addons: ledger
            .addons
            .iter()
            .map(|record| addons::Entry {
                id: record.id.clone(),
                name: record.name.clone(),
                provider: record.provider.clone(),
                version_id: record.file_id.clone(),
            })
            .collect(),
    };

    collection.to_token().map_err(|e| chain(&e))
}

/// Ask what has updates, without installing anything.
pub async fn check_updates(
    remote: Remote,
    layout: Layout,
    code: ProductCode,
    channel: Channel,
) -> Result<Vec<manage::UpdateStatus>, String> {
    let options =
        options(&layout, &code, false, channel).ok_or("no data directory available")?;
    let http = remote.http.ok_or(crate::tasks::NO_HTTP)?;
    manage::check_updates(&http, Some(&remote.catalog), &options)
        .await
        .map_err(|e| chain(&e))
}

/// Remove an addon Lightforge installed.
pub async fn remove(
    layout: Layout,
    code: ProductCode,
    provider: String,
    id: String,
) -> Result<Vec<String>, String> {
    tokio::task::spawn_blocking(move || {
        // Deletes folders the ledger names; resolves nothing.
        let options = options(&layout, &code, false, Channel::default())
            .ok_or("no data directory available")?;
        manage::remove(&options, &provider, &id).map_err(|e| chain(&e))
    })
    .await
    .map_err(|e| chain(&e))?
}
