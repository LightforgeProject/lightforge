use super::*;
use crate::addons::catalog::Request;
use crate::addons::install::Record;
use crate::addons::catalog::Catalog;
use crate::addons::Collection;
use crate::net::Http;

#[test]
fn a_pass_saving_keeps_choices_made_while_it_ran() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("addons.json");
    let record = |file: &str| Record {
        provider: "curse".into(),
        id: "1".into(),
        name: "BigWigs".into(),
        file_id: Some(file.into()),
        folders: vec!["BigWigs".into()],
        ..Default::default()
    };
    // The pass read this, then took minutes installing file 101.
    let mut before = Ledger::default();
    before.record(record("100"));
    before.save(&path).unwrap();

    // Meanwhile the user ignored it and pinned it to what is installed.
    let mut now = before.clone();
    let row = now.find_mut("curse", "1").unwrap();
    row.ignored = true;
    row.pinned = Some("101".into());
    now.save(&path).unwrap();

    save_merged(&path, vec![(record("101"), None)], false).unwrap();
    let saved = Ledger::load(&path).unwrap();
    let row = saved.find("curse", "1").unwrap();
    assert_eq!(row.file_id.as_deref(), Some("101"), "the install is recorded");
    assert!(row.ignored, "and the ignore set meanwhile survives");
    assert_eq!(row.pinned.as_deref(), Some("101"));
}

const TOKEN: &str = concat!(
    "eyJjb2xsZWN0aW9uX25hbWUiOiJXb3dVcF9leHBvcnRfMSIsImNsaWVudF90eXBlIjoiUmV0YWlsIiwi",
    "YWRkb25zIjpbeyJpZCI6IjIzODIiLCJuYW1lIjoiQmlnV2lncyIsInByb3ZpZGVyX25hbWUiOiJDdXJz",
    "ZSIsInZlcnNpb25faWQiOiI4ODY2NTA4In0seyJpZCI6IjEzMzQ0IiwibmFtZSI6IkJ1Z0dyYWJiZXIi",
    "LCJwcm92aWRlcl9uYW1lIjoiQ3Vyc2UiLCJ2ZXJzaW9uX2lkIjoiODkwNzU4NyJ9XX0"
);

fn options_with(channel: crate::addons::Channel, ledger: &Path) -> Options {
    Options {
        flavor: "retail".to_owned(),
        addons_dir: PathBuf::from("/nowhere"),
        ledger_path: ledger.to_path_buf(),
        pinned: false,
        reinstall: false,
        channel,
        backup: None,
    }
}

#[test]
fn an_addons_own_channel_beats_the_default_and_none_means_follow_it() {
    use crate::addons::Channel;

    let mut ledger = Ledger::default();
    ledger.record(Record {
        provider: "curse".into(),
        id: "2382".into(),
        name: "BigWigs".into(),
        file_id: None,
        folders: vec!["BigWigs".into()],
        channel: Some(Channel::Alpha),
        ..Default::default()
    });
    ledger.record(Record {
        provider: "curse".into(),
        id: "13344".into(),
        name: "BugGrabber".into(),
        file_id: None,
        folders: vec!["BugGrabber".into()],
        channel: None,
        ..Default::default()
    });

    let options = options_with(Channel::Beta, Path::new("/nowhere/ledger.json"));
    let ask = |id: &str| Request {
        provider: "curse".to_owned(),
        id: id.to_owned(),
        version_id: None,
        channel: None,
    };

    assert_eq!(effective_channel(&ledger, &ask("2382"), &options), Channel::Alpha);
    // No opinion of its own, so it moves with the default.
    assert_eq!(effective_channel(&ledger, &ask("13344"), &options), Channel::Beta);
    // And an addon the ledger has never seen takes the default too.
    assert_eq!(effective_channel(&ledger, &ask("999"), &options), Channel::Beta);
}

#[test]
fn an_ignored_addon_is_left_out_of_bulk_work_but_can_still_be_asked_for() {
    use crate::addons::Channel;

    let dir = std::env::temp_dir().join(format!("lf-ignore-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("ledger.json");

    let mut ledger = Ledger::default();
    ledger.record(Record {
        provider: "curse".into(),
        id: "2382".into(),
        name: "BigWigs".into(),
        file_id: Some("100".into()),
        folders: vec!["BigWigs".into()],
        ..Default::default()
    });
    ledger.record(Record {
        provider: "curse".into(),
        id: "13344".into(),
        name: "BugGrabber".into(),
        file_id: Some("200".into()),
        folders: vec!["BugGrabber".into()],
        ..Default::default()
    });
    ledger.save(&path).unwrap();

    let options = options_with(Channel::Stable, &path);
    set_ignored(&options, "curse", "13344", true).unwrap();

    let reloaded = Ledger::load(&path).unwrap();
    assert!(!reloaded.find("curse", "2382").unwrap().ignored);
    assert!(reloaded.find("curse", "13344").unwrap().ignored);

    // What "update everything" would ask for: the one addon still in.
    let requests = update_requests(&reloaded, Channel::Stable);
    let asked: Vec<&str> = requests.iter().map(|request| request.id.as_str()).collect();
    assert_eq!(asked, vec!["2382"], "an ignored addon is never asked about");

    // Ignoring is not a one-way door.
    set_ignored(&options, "curse", "13344", false).unwrap();
    assert!(!Ledger::load(&path).unwrap().find("curse", "13344").unwrap().ignored);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn auto_update_follows_the_default_until_an_addon_says_otherwise() {
    use crate::addons::Channel;

    let mut ledger = Ledger::default();
    let mut add = |id: &str, auto: Option<bool>, ignored: bool| {
        ledger.record(Record {
            provider: "curse".into(),
            id: id.into(),
            name: id.into(),
            folders: vec![id.into()],
            auto_update: auto,
            ignored,
            ..Default::default()
        });
    };
    add("follows", None, false);
    add("opted-in", Some(true), false);
    add("opted-out", Some(false), false);
    add("ignored-but-opted-in", Some(true), true);

    let asked = |default_auto: bool| {
        let mut ids: Vec<String> = auto_update_requests(&ledger, Channel::Stable, default_auto)
            .iter()
            .map(|request| request.id.clone())
            .collect();
        ids.sort();
        ids
    };

    // Ignoring beats auto-updating: "leave this alone" is the stronger
    // of the two statements, whichever way the default points.
    assert_eq!(asked(true), vec!["follows", "opted-in"]);
    assert_eq!(asked(false), vec!["opted-in"]);

    // And "Update all" is a different question: it asks for everything
    // not ignored, whatever each addon does on its own.
    let mut all: Vec<String> = update_requests(&ledger, Channel::Stable)
        .iter()
        .map(|request| request.id.clone())
        .collect();
    all.sort();
    assert_eq!(all, vec!["follows", "opted-in", "opted-out"]);
}

#[test]
fn setting_an_auto_update_choice_survives_a_reload_and_can_be_cleared() {
    use crate::addons::Channel;

    let dir = std::env::temp_dir().join(format!("lf-auto-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("ledger.json");

    let mut ledger = Ledger::default();
    ledger.record(Record {
        provider: "curse".into(),
        id: "2382".into(),
        name: "BigWigs".into(),
        folders: vec!["BigWigs".into()],
        ..Default::default()
    });
    ledger.save(&path).unwrap();

    let options = options_with(Channel::Stable, &path);
    set_auto_update(&options, "curse", "2382", Some(false)).unwrap();
    let record = Ledger::load(&path).unwrap().find("curse", "2382").unwrap().clone();
    assert_eq!(record.auto_update, Some(false));
    assert!(!record.updates_itself(true), "its own choice beats the default");

    set_auto_update(&options, "curse", "2382", None).unwrap();
    let record = Ledger::load(&path).unwrap().find("curse", "2382").unwrap().clone();
    assert_eq!(record.auto_update, None, "cleared means follow the default");
    assert!(record.updates_itself(true));
    assert!(!record.updates_itself(false));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_folder_of_a_package_matches_but_it_is_still_one_addon() {
    use crate::addons::catalog::Match;

    let bigwigs = Match {
        id: "2382".to_owned(),
        name: Some("BigWigs".to_owned()),
        file_id: Some("9017404".to_owned()),
        folders: vec!["BigWigs".to_owned(), "BigWigs_Core".to_owned()],
    };
    let other = Match {
        id: "1477613".to_owned(),
        name: Some("EllesmereUI".to_owned()),
        file_id: Some("9069177".to_owned()),
        folders: vec!["EllesmereUI".to_owned()],
    };

    // Three hashes, three answers, two addons, which is exactly the
    // shape that produced twelve BigWigs rows before this was grouped.
    let matches = std::collections::BTreeMap::from([
        ("10".to_owned(), bigwigs.clone()),
        ("20".to_owned(), bigwigs),
        ("30".to_owned(), other),
    ]);
    let by_print = std::collections::BTreeMap::from([
        (10, "BigWigs".to_owned()),
        (20, "BigWigs_Core".to_owned()),
        (30, "EllesmereUI".to_owned()),
        (40, "NotMatched".to_owned()),
    ]);

    let grouped = group_by_project(&matches, &by_print);
    assert_eq!(grouped.len(), 2, "one entry per project, not per folder");
    assert_eq!(grouped["2382"].1, ["BigWigs", "BigWigs_Core"]);
    assert_eq!(grouped["1477613"].1, ["EllesmereUI"]);

    // A hash nobody claimed contributes nothing, not an entry
    // with no project.
    assert!(grouped.values().all(|(_, folders)| !folders.contains(&"NotMatched".to_owned())));
}

#[test]
fn adoption_only_claims_folders_that_are_free_and_present() {
    // The decision adoption makes, without the network: given what the
    // catalog recognised, which folders may a new record claim?
    let claimed: std::collections::BTreeSet<String> =
        ["BigWigs".to_owned(), "BigWigs_Core".to_owned()].into_iter().collect();
    let on_disk: std::collections::BTreeSet<&str> =
        ["BigWigs", "BigWigs_Core", "Details", "Details_Streamer"].into_iter().collect();

    let claim = |matched: &str, package: &[&str]| -> Vec<String> {
        let mut folders: Vec<String> = package
            .iter()
            .filter(|f| on_disk.contains(*f) && !claimed.contains(**f))
            .map(|f| (*f).to_owned())
            .collect();
        if !folders.iter().any(|f| f == matched) {
            folders.push(matched.to_owned());
        }
        folders.sort();
        folders.dedup();
        folders
    };

    // The whole package, because a match on one folder identifies all of
    // it, adopting Details and leaving Details_Streamer unmanaged would
    // be worse than adopting neither.
    assert_eq!(claim("Details", &["Details", "Details_Streamer"]), ["Details", "Details_Streamer"]);

    // A folder the catalog lists but that is not installed is not
    // claimed: recording it would make Remove promise to delete it.
    assert_eq!(claim("Details", &["Details", "Details_Nope"]), ["Details"]);

    // And nothing is taken from a record that already owns it, which is
    // what stops adoption competing with the entry that installed it.
    assert_eq!(claim("Details", &["Details", "BigWigs_Core"]), ["Details"]);
}

#[test]
fn a_pinned_addon_is_asked_about_by_nothing() {
    use crate::addons::Channel;

    let dir = std::env::temp_dir().join(format!("lf-pin-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("ledger.json");

    let mut ledger = Ledger::default();
    ledger.record(Record {
        provider: "curse".into(),
        id: "2382".into(),
        name: "BigWigs".into(),
        file_id: Some("100".into()),
        folders: vec!["BigWigs".into()],
        ..Default::default()
    });
    ledger.save(&path).unwrap();

    let options = options_with(Channel::Stable, &path);
    set_pinned(&options, "curse", "2382", Some("100".to_owned())).unwrap();

    let reloaded = Ledger::load(&path).unwrap();
    let record = reloaded.find("curse", "2382").unwrap();
    assert_eq!(record.pinned.as_deref(), Some("100"));
    // Pinning and ignoring are different statements that reach the same
    // place: an addon held still is not worth asking a provider about.
    assert!(!record.tracks_updates());
    assert!(!record.updates_itself(true));
    assert!(update_requests(&reloaded, Channel::Stable).is_empty());
    assert!(auto_update_requests(&reloaded, Channel::Stable, true).is_empty());

    // Unpinning is not a one-way door either.
    set_pinned(&options, "curse", "2382", None).unwrap();
    let reloaded = Ledger::load(&path).unwrap();
    assert!(reloaded.find("curse", "2382").unwrap().tracks_updates());
    assert_eq!(update_requests(&reloaded, Channel::Stable).len(), 1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unpin_all_clears_every_pin_and_counts_them() {
    use crate::addons::Channel;

    let dir = std::env::temp_dir().join(format!("lf-unpin-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("ledger.json");
    let mut ledger = Ledger::default();
    for (id, pinned) in [("1", Some("10")), ("2", None), ("3", Some("30"))] {
        ledger.record(Record {
            provider: "curse".into(),
            id: id.into(),
            name: id.into(),
            file_id: pinned.map(str::to_owned),
            pinned: pinned.map(str::to_owned),
            folders: vec![id.into()],
            ..Default::default()
        });
    }
    ledger.save(&path).unwrap();

    let cleared = unpin_all(&options_with(Channel::Stable, &path)).unwrap();

    assert_eq!(cleared, 2);
    let reloaded = Ledger::load(&path).unwrap();
    assert!(reloaded.addons.iter().all(|record| record.pinned.is_none()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_pin_describes_a_file_and_is_dropped_once_it_no_longer_does() {
    let resolve = |asked: Option<&str>, holding: bool, held: Option<&str>, got: &str| {
        pin_after_install(
            asked.map(str::to_owned),
            holding,
            held.map(str::to_owned),
            Some(got),
        )
    };

    // A version picked from the list is held there.
    assert_eq!(resolve(Some("100"), true, None, "100").as_deref(), Some("100"));
    // A file named by anything else, an import token's say, pins nothing.
    assert_eq!(resolve(Some("100"), false, None, "100"), None);
    // An ordinary reinstall at the pinned file keeps the pin.
    assert_eq!(resolve(None, false, Some("100"), "100").as_deref(), Some("100"));
    // Installing a different file has moved the addon off the pin, and a
    // pin naming a file that is not there would be a lie.
    assert_eq!(resolve(None, false, Some("100"), "101"), None);
}

#[test]
fn setting_a_channel_survives_a_reload_and_clearing_it_returns_to_the_default() {
    use crate::addons::Channel;

    let dir = std::env::temp_dir().join(format!("lf-channel-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("ledger.json");

    let mut ledger = Ledger::default();
    ledger.record(Record {
        provider: "curse".into(),
        id: "2382".into(),
        name: "BigWigs".into(),
        file_id: None,
        folders: vec!["BigWigs".into()],
        channel: None,
        ..Default::default()
    });
    ledger.save(&path).unwrap();

    let options = options_with(Channel::Stable, &path);
    set_channel(&options, "curse", "2382", Some(Channel::Beta)).unwrap();
    assert_eq!(
        Ledger::load(&path).unwrap().find("curse", "2382").unwrap().channel,
        Some(Channel::Beta)
    );

    set_channel(&options, "curse", "2382", None).unwrap();
    assert_eq!(
        Ledger::load(&path).unwrap().find("curse", "2382").unwrap().channel,
        None,
        "cleared means follow the default, not stable"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_token_becomes_requests_that_keep_the_pin() {
    let collection = Collection::parse(TOKEN).unwrap();
    let requests = requests_from(&collection);

    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].provider, "curse");
    assert_eq!(requests[0].version_id.as_deref(), Some("8866508"));
    assert!(unsupported(&collection).is_empty());
}

#[test]
fn an_unsupported_provider_is_reported_rather_than_requested() {
    let json = br#"{"collection_name":"x","client_type":"Retail","addons":[
        {"id":"1","name":"Known","provider_name":"Curse"},
        {"id":"2","name":"Odd","provider_name":"SomethingElse"}]}"#;
    let collection: Collection = serde_json::from_slice(json).unwrap();

    assert_eq!(requests_from(&collection).len(), 1);
    let skipped = unsupported(&collection);
    assert_eq!(skipped.len(), 1);
    assert_eq!(skipped[0].name, "Odd");
}

#[test]
fn a_published_md5_is_enforced_in_both_directions() {
    let package: &[u8] = b"addon bytes";
    let digest = format!("{:x}", md5::compute(package));
    let path = Path::new("package.zip");

    assert!(verify_md5(package, path, Some(&digest), "BigWigs").is_ok());
    // Case differences are not corruption.
    assert!(verify_md5(package, path, Some(&digest.to_uppercase()), "BigWigs").is_ok());
    // A provider that publishes no digest is not an error.
    assert!(verify_md5(package, path, None, "ElvUI").is_ok());

    let err = verify_md5(&b"tampered"[..], path, Some(&digest), "BigWigs").unwrap_err();
    assert!(matches!(err, ManageError::Checksum { .. }), "{err}");
}

#[test]
fn a_channel_change_is_a_switch_rather_than_an_update() {
    use crate::addons::Channel;

    let status = |installed_build, available_build| UpdateStatus {
        provider: "curse".into(),
        id: "1682733".into(),
        name: "Naowh Smart Reminders".into(),
        // Different files, so `has_update` is true either way, which is
        // exactly why the label cannot be decided from that alone.
        installed: Some("8986554".into()),
        available: Some("8986546".into()),
        installed_build,
        available_build,
        available_name: Some("NaowhSmartReminders-1.4.26.zip".into()),
        available_date: None,
        problem: None,
    };

    // The real case: an alpha was installed, stable is now what is wanted,
    // and the stable file is *older*. Offering "Update" would be a lie.
    let back_to_stable = status(Some(Channel::Alpha), Some(Channel::Stable));
    assert!(back_to_stable.has_update());
    assert!(back_to_stable.is_channel_switch());

    // Opting into a pre-release is a switch too, not an update.
    assert!(status(Some(Channel::Stable), Some(Channel::Alpha)).is_channel_switch());

    // Moving forward on the same channel is an ordinary update.
    assert!(!status(Some(Channel::Stable), Some(Channel::Stable)).is_channel_switch());

    // Installed before builds were recorded: do not guess.
    assert!(!status(None, Some(Channel::Stable)).is_channel_switch());
    assert!(!status(Some(Channel::Beta), None).is_channel_switch());
}

#[test]
fn an_unknown_remote_version_is_not_an_update() {
    let status = |installed: Option<&str>, available: Option<&str>| UpdateStatus {
        provider: "curse".into(),
        id: "1".into(),
        name: "Thing".into(),
        installed: installed.map(str::to_owned),
        available: available.map(str::to_owned),
        installed_build: None,
        available_build: None,
        available_name: None,
        available_date: None,
        problem: None,
    };

    assert!(status(Some("100"), Some("101")).has_update());
    assert!(!status(Some("100"), Some("100")).has_update());
    // Provider down, or an addon with no recorded version: unknown, and
    // unknown must not render as "update available".
    assert!(!status(Some("100"), None).has_update());
    assert!(!status(None, Some("101")).has_update());
}

#[test]
fn a_report_is_complete_only_when_nothing_was_left_out() {
    let mut report = Report {
        installed: vec!["BigWigs".into()],
        ..Report::default()
    };
    assert!(report.is_complete());

    report.unavailable.push(Unavailable {
        name: "EXCore".into(),
        reason: "opted out".into(),
        website_url: Some("https://curseforge.com/x".into()),
        github: None,
    });
    assert!(!report.is_complete());
}

/// A package zip per URL path, from a local server, as the catalog's `download_url`s point at.
fn package_server(packages: Vec<(&'static str, Vec<u8>)>) -> String {
    use std::io::{Read, Write};

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = [0u8; 2048];
            let read = stream.read(&mut request).unwrap_or(0);
            let request = String::from_utf8_lossy(&request[..read]).into_owned();
            let path = request.split_whitespace().nth(1).unwrap_or("").to_owned();
            let body = packages.iter().find(|(name, _)| *name == path).map_or(&[][..], |(_, body)| body);
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(body);
        }
    });
    url
}

fn addon_zip(folder: &str) -> Vec<u8> {
    use std::io::Write;

    let mut buffer = Vec::new();
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buffer));
    zip.start_file(format!("{folder}/{folder}.toc"), zip::write::SimpleFileOptions::default()).unwrap();
    zip.write_all(b"## Interface: 16001\n## Version: v2\n").unwrap();
    zip.finish().unwrap();
    buffer
}

/// Questie's real shape since 12.6: its data is a project of its own.
fn questie_catalog(dir: &Path, url: &str) -> Catalog {
    let entry = |id: &str, name: &str, dependencies: &[&str]| {
        serde_json::json!({
            "id": id,
            "status": "ok",
            "name": name,
            "file_id": "1",
            "download_url": format!("{url}/{name}"),
            "dependencies": dependencies,
        })
    };
    let reply = serde_json::json!({ "results": [
        entry("334372", "Questie", &["1696795", "1695789"]),
        // Each leads back to the other, which must not loop.
        entry("1696795", "QuestieDB", &["334372"]),
        entry("1695789", "QuestieTrace", &[]),
    ]});
    std::fs::write(dir.join("resolve.json"), reply.to_string()).unwrap();
    Catalog::new(crate::addons::catalog::Origin::Dir(dir.to_path_buf()))
}

/// Options for an installed Forever client in `dir`.
fn questie_options(dir: &Path) -> Options {
    std::fs::create_dir_all(dir.join("_forever_")).unwrap();
    Options {
        flavor: "forever".to_owned(),
        addons_dir: dir.join("_forever_/Interface/AddOns"),
        ledger_path: dir.join("addons.json"),
        pinned: false,
        reinstall: false,
        channel: crate::addons::Channel::Stable,
        backup: None,
    }
}

fn questie_request() -> Request {
    Request { provider: "curse".to_owned(), id: "334372".to_owned(), version_id: None, channel: None }
}

fn questie_packages() -> String {
    package_server(vec![
        ("/Questie", addon_zip("Questie")),
        ("/QuestieDB", addon_zip("QuestieDB")),
        ("/QuestieTrace", addon_zip("QuestieTrace")),
    ])
}

#[tokio::test]
async fn installing_an_addon_brings_its_required_dependencies() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = questie_catalog(dir.path(), &questie_packages());
    let options = questie_options(dir.path());

    let http = Http::new().unwrap();
    let report = install_all(&http, Some(&catalog), &[questie_request()], &options, |_| {}).await.unwrap();

    assert_eq!(report.installed, ["Questie", "QuestieDB", "QuestieTrace"]);
    assert!(options.addons_dir.join("QuestieDB/QuestieDB.toc").is_file());
    let ledger = Ledger::load(&options.ledger_path).unwrap();
    assert!(ledger.find("curse", "1696795").is_some(), "a dependency updates and removes like any addon");
    let leftovers: Vec<_> = std::fs::read_dir(dir.path().join("_forever_/Interface"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(leftovers, ["AddOns"], "no package or staging folder stays behind");
}

#[tokio::test]
async fn a_provider_typed_in_capitals_lands_on_the_ledgers_row() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = questie_catalog(dir.path(), &questie_packages());
    let options = questie_options(dir.path());
    let request = Request { provider: "Curse".to_owned(), ..questie_request() };

    let http = Http::new().unwrap();
    install_all(&http, Some(&catalog), &[request], &options, |_| {}).await.unwrap();

    let ledger = Ledger::load(&options.ledger_path).unwrap();
    assert!(ledger.find("curse", "334372").is_some());
}

#[tokio::test]
async fn a_game_that_is_not_installed_gets_no_addons_folder() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = questie_catalog(dir.path(), &questie_packages());
    let options = questie_options(dir.path());
    std::fs::remove_dir(dir.path().join("_forever_")).unwrap();

    let http = Http::new().unwrap();
    let report = install_all(&http, Some(&catalog), &[questie_request()], &options, |_| {}).await.unwrap();

    assert!(report.installed.is_empty());
    assert!(!dir.path().join("_forever_").exists());
}

#[tokio::test]
async fn a_catalogue_that_does_not_answer_fails_its_addons_not_the_run() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = Catalog::new(crate::addons::catalog::Origin::Dir(dir.path().join("missing")));
    let options = questie_options(dir.path());

    let http = Http::new().unwrap();
    let report = install_all(&http, Some(&catalog), &[questie_request()], &options, |_| {}).await.unwrap();

    assert!(report.unavailable[0].reason.contains("could not be reached"), "{}", report.unavailable[0].reason);
}

#[tokio::test]
async fn a_package_offered_over_plain_http_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = questie_catalog(dir.path(), "http://cdn.example.invalid");
    let options = questie_options(dir.path());

    let http = Http::new().unwrap();
    let report = install_all(&http, Some(&catalog), &[questie_request()], &options, |_| {}).await.unwrap();

    assert!(report.installed.is_empty());
    assert!(report.unavailable[0].reason.contains("not an https address"), "{}", report.unavailable[0].reason);
}

#[tokio::test]
async fn an_addon_whose_folders_were_deleted_installs_again() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = questie_catalog(dir.path(), &questie_packages());
    let options = questie_options(dir.path());
    let http = Http::new().unwrap();
    install_all(&http, Some(&catalog), &[questie_request()], &options, |_| {}).await.unwrap();
    std::fs::remove_dir_all(options.addons_dir.join("Questie")).unwrap();

    let report = install_all(&http, Some(&catalog), &[questie_request()], &options, |_| {}).await.unwrap();

    assert_eq!(report.installed, ["Questie"]);
    assert!(options.addons_dir.join("Questie/Questie.toc").is_file());
}

#[tokio::test]
async fn an_addon_already_up_to_date_does_not_bring_back_a_removed_dependency() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = questie_catalog(dir.path(), &questie_packages());
    let options = questie_options(dir.path());
    let http = Http::new().unwrap();
    install_all(&http, Some(&catalog), &[questie_request()], &options, |_| {}).await.unwrap();

    let mut ledger = Ledger::load(&options.ledger_path).unwrap();
    ledger.addons.retain(|record| record.id != "1695789");
    ledger.save(&options.ledger_path).unwrap();

    let report = install_all(&http, Some(&catalog), &[questie_request()], &options, |_| {}).await.unwrap();
    assert_eq!(report.up_to_date, ["Questie"]);
    assert!(report.installed.is_empty(), "{:?}", report.installed);
}

#[tokio::test]
async fn a_reinstall_restores_a_dependency_that_never_arrived() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = questie_catalog(dir.path(), &questie_packages());
    let options = questie_options(dir.path());
    let http = Http::new().unwrap();
    install_all(&http, Some(&catalog), &[questie_request()], &options, |_| {}).await.unwrap();

    // What every Questie install from before this fix looks like.
    let mut ledger = Ledger::load(&options.ledger_path).unwrap();
    ledger.addons.retain(|record| record.id == "334372");
    ledger.save(&options.ledger_path).unwrap();

    let repair = Options { reinstall: true, ..questie_options(dir.path()) };
    let report = install_all(&http, Some(&catalog), &[questie_request()], &repair, |_| {}).await.unwrap();
    assert_eq!(report.installed, ["Questie", "QuestieDB", "QuestieTrace"]);
}

#[tokio::test]
async fn an_update_reports_the_versions_it_went_between() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = questie_catalog(dir.path(), &questie_packages());
    let options = questie_options(dir.path());
    let http = Http::new().unwrap();
    install_all(&http, Some(&catalog), &[questie_request()], &options, |_| {}).await.unwrap();

    let mut ledger = Ledger::load(&options.ledger_path).unwrap();
    ledger.find_mut("curse", "334372").unwrap().file_id = Some("0".into());
    ledger.save(&options.ledger_path).unwrap();
    std::fs::write(options.addons_dir.join("Questie/Questie.toc"), "## Version: v1\n").unwrap();

    let report = install_all(&http, Some(&catalog), &[questie_request()], &options, |_| {}).await.unwrap();
    let installed = Ledger::load(&options.ledger_path).unwrap().find("curse", "334372").unwrap().file_id.clone();
    assert_eq!(
        report.updated,
        [Change {
            name: "Questie".into(),
            from: Some("v1".into()),
            to: Some("v2".into()),
            provider: "curse".into(),
            id: "334372".into(),
            file_id: installed,
        }]
    );
}

#[tokio::test]
async fn a_first_install_or_a_repair_is_not_an_update() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = questie_catalog(dir.path(), &questie_packages());
    let options = questie_options(dir.path());
    let http = Http::new().unwrap();

    let first = install_all(&http, Some(&catalog), &[questie_request()], &options, |_| {}).await.unwrap();
    let repair = Options { reinstall: true, ..questie_options(dir.path()) };
    let again = install_all(&http, Some(&catalog), &[questie_request()], &repair, |_| {}).await.unwrap();

    assert!(first.updated.is_empty(), "{:?}", first.updated);
    assert!(again.updated.is_empty(), "{:?}", again.updated);
}

#[test]
fn a_moved_game_s_update_history_goes_with_its_ledger() {
    let data = tempfile::tempdir().unwrap();
    let code = crate::product::ProductCode::ClassicEra;
    let (from, to) = (Path::new("/mnt/a/AddOns"), Path::new("/mnt/b/AddOns"));
    Ledger::default().save(&ledger_path(data.path(), from, &code)).unwrap();
    let history = |addons| crate::addons::history::History::path_for(&ledger_path(data.path(), addons, &code));
    std::fs::write(history(from), "{}").unwrap();

    carry_ledger(data.path(), &code, from, to).unwrap();

    assert!(history(to).is_file());
    assert!(!history(from).exists());
}

#[test]
fn a_moved_game_s_ledger_follows_its_addons_folder() {
    let data = tempfile::tempdir().unwrap();
    let code = crate::product::ProductCode::ClassicEra;
    let from = Path::new("/mnt/a/World of Warcraft/_classic_era_/Interface/AddOns");
    let to = Path::new("/mnt/b/World of Warcraft/_classic_era_/Interface/AddOns");
    let mut ledger = Ledger::default();
    ledger.addons.push(Record { folders: vec!["BigWigs".into()], ..Default::default() });
    ledger.save(&ledger_path(data.path(), from, &code)).unwrap();
    Ledger::default().save(&ledger_path(data.path(), to, &code)).unwrap();

    carry_ledger(data.path(), &code, from, to).unwrap();

    assert_eq!(Ledger::load(&ledger_path(data.path(), to, &code)).unwrap(), ledger, "it replaces the stale one there");
    assert!(!ledger_path(data.path(), from, &code).exists());
}

#[test]
fn a_game_without_a_ledger_carries_nothing() {
    let data = tempfile::tempdir().unwrap();
    let code = crate::product::ProductCode::ClassicEra;
    carry_ledger(data.path(), &code, Path::new("/mnt/a/AddOns"), Path::new("/mnt/b/AddOns")).unwrap();
    assert!(!ledger_path(data.path(), Path::new("/mnt/b/AddOns"), &code).exists());
}

#[test]
fn an_uninstalled_game_s_ledger_is_forgotten() {
    let data = tempfile::tempdir().unwrap();
    let code = crate::product::ProductCode::ClassicEra;
    let addons = Path::new("/games/World of Warcraft/_classic_era_/Interface/AddOns");
    let mut ledger = Ledger::default();
    ledger.addons.push(Record { folders: vec!["QuestieDB".into()], ..Default::default() });
    ledger.save(&ledger_path(data.path(), addons, &code)).unwrap();

    forget_ledger(data.path(), &code, addons).unwrap();

    assert!(!ledger_path(data.path(), addons, &code).exists());
}

#[tokio::test]
async fn an_adopted_addon_does_not_update_itself() {
    let dir = tempfile::tempdir().unwrap();
    let options = questie_options(dir.path());
    std::fs::create_dir_all(options.addons_dir.join("Details")).unwrap();
    std::fs::write(options.addons_dir.join("Details/Details.toc"), "## Interface: 11508\n## Title: Details\n").unwrap();
    let print = crate::addons::fingerprint::of_folder(&options.addons_dir.join("Details")).unwrap();
    let reply = serde_json::json!({ "matches": { print.to_string(): {
        "id": "61284", "name": "Details! Damage Meter", "file_id": "7011234", "folders": ["Details"],
    }}});
    std::fs::write(dir.path().join("fingerprints.json"), reply.to_string()).unwrap();
    let catalog = Catalog::new(crate::addons::catalog::Origin::Dir(dir.path().to_path_buf()));

    let adopted = adopt::adopt(&Http::new().unwrap(), Some(&catalog), &options).await.unwrap();

    assert_eq!(adopted.len(), 1);
    let ledger = Ledger::load(&options.ledger_path).unwrap();
    let record = ledger.find("curse", "61284").unwrap();
    assert!(!record.updates_itself(true), "the global default is on, the adopted row still stays off");
}
