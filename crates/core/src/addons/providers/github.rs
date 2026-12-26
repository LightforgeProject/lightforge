//! GitHub releases. No key required, though unauthenticated calls are rate
//! limited to 60/hour per IP.
//!
//! Ids are `owner/repo`. Many authors release here first, RaiderIO's own
//! `.toc` declares `X-AddonProvider: github`. A repository that ships several
//! addons, each tagged `<component>/<version>`, has an id per addon:
//! `owner/repo@component`.
//!
//! **Flavor selection uses `release.json` when it is present.** The BigWigs
//! packager, which most serious addons use, publishes a `release.json` asset
//! mapping each zip to the flavors it is built for:
//!
//! ```json
//! { "releases": [ { "filename": "WeakAuras-5.22.0.zip",
//!                   "metadata": [ { "flavor": "mists", "interface": 50504 } ] } ] }
//! ```
//!
//! Without it, a single zip is taken as universal and a multi-zip release is
//! matched by file name, flagged as a guess in the note.

use serde::Deserialize;

use super::{blank, missing, ProviderResult};
use crate::addons::catalog::{Request, Resolved};
use crate::addons::Channel;
use crate::net::{Http, NetError};

#[derive(Debug, Clone, Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    assets: Vec<Asset>,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
}

#[derive(Debug, Clone, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

#[derive(Debug, Clone, Deserialize)]
struct ReleaseManifest {
    #[serde(default)]
    releases: Vec<ManifestEntry>,
}

#[derive(Debug, Clone, Deserialize)]
struct ManifestEntry {
    filename: String,
    #[serde(default)]
    nolib: bool,
    #[serde(default)]
    metadata: Vec<ManifestFlavor>,
}

#[derive(Debug, Clone, Deserialize)]
struct ManifestFlavor {
    flavor: String,
}

/// `owner/name` as GitHub allows them, which is all that may go into the
/// API's path.
fn is_repo(repo: &str) -> bool {
    let part = |p: &str| {
        !p.is_empty() && p != "." && p != ".." && p.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    repo.split_once('/').is_some_and(|(owner, name)| part(owner) && part(name))
}

pub async fn resolve(http: &Http, requests: &[Request], flavor: &str) -> ProviderResult {
    let mut resolved = Vec::with_capacity(requests.len());

    for request in requests {
        let (repo, component) = match request.id.trim_matches('/').split_once('@') {
            Some((repo, component)) => (repo, Some(component)),
            None => (request.id.trim_matches('/'), None),
        };
        if !is_repo(repo) {
            resolved.push(missing(&request.id, "not a GitHub owner/repository"));
            continue;
        }
        let wants_prerelease = request.channel.is_some_and(|c| c > Channel::Stable);

        // `releases/latest` is exactly the stable channel of a repository that
        // ships one addon; anything else pages the list.
        let release = match wants_prerelease || component.is_some() {
            false => {
                let url = format!("https://api.github.com/repos/{repo}/releases/latest");
                match http.get_json::<Release>(&url).await {
                    Ok(release) => Some(release),
                    Err(e) => {
                        resolved.push(missing(&request.id, no_release(repo, &e)));
                        continue;
                    }
                }
            }
            true => {
                let url = format!("https://api.github.com/repos/{repo}/releases?per_page=100");
                match http.get_json::<Vec<Release>>(&url).await {
                    // Newest first, as GitHub returns them.
                    Ok(releases) => releases.into_iter().find(|r| offered(r, component, wants_prerelease)),
                    Err(e) => {
                        resolved.push(missing(&request.id, no_release(repo, &e)));
                        continue;
                    }
                }
            }
        };
        let Some(release) = release else {
            resolved.push(missing(&request.id, match component {
                Some(component) => format!("github.com/{repo} has no recent {component} release"),
                None => "this repo publishes no releases".to_owned(),
            }));
            continue;
        };

        // A manifest that is there but did not arrive is no reason to guess:
        // the guess can be another flavor's zip.
        let manifest = match fetch_manifest(http, &release).await {
            Ok(manifest) => manifest,
            Err(e) => {
                resolved.push(missing(
                    &request.id,
                    format!("the release.json of {} could not be read: {e}", release.tag_name),
                ));
                continue;
            }
        };
        let picked = pick_asset(&release, manifest.as_ref(), flavor);

        resolved.push(match picked {
            Pick::Exact(asset) | Pick::Guess(asset) => {
                let guessed = matches!(picked, Pick::Guess(_));
                Resolved {
                    name: Some(request.id.clone()),
                    channel: Some(channel_of(&release)),
                    file_id: Some(release.tag_name.clone()),
                    file_name: Some(asset.name.clone()),
                    file_length: Some(asset.size),
                    download_url: Some(asset.browser_download_url.clone()),
                    website_url: release.html_url.clone(),
                    note: guessed.then(|| {
                        "flavor inferred from the file name: this release publishes no release.json"
                            .to_owned()
                    }),
                    ..blank(&request.id)
                }
            }
            Pick::WrongFlavor(mut flavors) => {
                flavors.sort_unstable();
                flavors.dedup();
                missing(
                    &request.id,
                    format!(
                        "release {} has no {flavor} build (it publishes: {})",
                        release.tag_name,
                        flavors.join(", ")
                    ),
                )
            }
            Pick::None => missing(
                &request.id,
                format!("release {} contains no installable zip", release.tag_name),
            ),
        });
    }
    Ok(resolved)
}

/// Whether a release from the list can be installed for this request. A draft
/// is not published at all, so it is never a candidate.
fn offered(release: &Release, component: Option<&str>, prerelease: bool) -> bool {
    !release.draft
        && (prerelease || !release.prerelease)
        && component.is_none_or(|component| {
            release.tag_name.strip_prefix(component).is_some_and(|version| version.starts_with('/'))
        })
}

/// Why asking GitHub for `repo`'s release got nothing, in words for the user.
///
/// A 404 is a repository that is gone or has never published a release. Both
/// are common for a link taken from a CurseForge page: of 14 opted-out projects
/// checked on 2026-11-04, 2 repositories were gone and 4 had no releases.
fn no_release(repo: &str, error: &NetError) -> String {
    match error {
        NetError::Status { status: 404, .. } => format!(
            "no release at github.com/{repo}: the author's link may be out of date, so \
             download it from the addon's page"
        ),
        // Unauthenticated: 60 requests an hour, per address.
        NetError::Status { status: 403 | 429, .. } => {
            "GitHub's hourly limit is used up: try again in a while".to_owned()
        }
        other => format!("could not ask GitHub about {repo} ({other})"),
    }
}

/// What kind of build a GitHub release is.
///
/// GitHub has one pre-release flag, reported as beta.
fn channel_of(release: &Release) -> Channel {
    match release.prerelease {
        true => Channel::Beta,
        false => Channel::Stable,
    }
}

/// Fetch the packager's `release.json`, `None` when the release publishes none.
async fn fetch_manifest(http: &Http, release: &Release) -> Result<Option<ReleaseManifest>, crate::net::NetError> {
    let Some(asset) = release.assets.iter().find(|a| a.name == "release.json") else {
        return Ok(None);
    };
    http.get_json(&asset.browser_download_url).await.map(Some)
}

/// What choosing an asset produced.
enum Pick<'a> {
    /// Chosen from `release.json`: certain.
    Exact(&'a Asset),
    /// Chosen from the file name because the release publishes no manifest.
    Guess(&'a Asset),
    /// The release declares its flavors and ours is not among them.
    WrongFlavor(Vec<String>),
    /// Nothing installable at all.
    None,
}

/// Choose the asset for `flavor`.
///
/// A `release.json` is authoritative: no build listed for our flavor means
/// none. WeakAuras 5.22.0 ships one zip for `mists, titan, cata, classic, bcc`.
fn pick_asset<'a>(
    release: &'a Release,
    manifest: Option<&ReleaseManifest>,
    flavor: &str,
) -> Pick<'a> {
    let zips: Vec<&Asset> = release
        .assets
        .iter()
        .filter(|a| a.name.to_lowercase().ends_with(".zip"))
        .collect();
    if zips.is_empty() {
        return Pick::None;
    }
    let wanted = packager_flavors(flavor);

    if let Some(manifest) = manifest {
        let entry = manifest
            .releases
            .iter()
            // A `nolib` build omits embedded libraries and only works next to
            // a separate library addon; never pick one automatically.
            .filter(|e| !e.nolib)
            .find(|e| e.metadata.iter().any(|m| wanted.contains(&m.flavor.as_str())));

        return match entry.and_then(|e| zips.iter().find(|a| a.name == e.filename)) {
            Some(asset) => Pick::Exact(asset),
            None => Pick::WrongFlavor(
                manifest
                    .releases
                    .iter()
                    .flat_map(|e| e.metadata.iter().map(|m| m.flavor.clone()))
                    .collect(),
            ),
        };
    }

    // No manifest: everything from here is inference.
    if zips.len() == 1 {
        return Pick::Guess(zips[0]);
    }
    zips.iter()
        .find(|a| {
            let name = a.name.to_lowercase();
            wanted.iter().any(|f| name.contains(f))
        })
        .or_else(|| {
            // Nothing matched by name: the plain zip is usually the mainline one.
            zips.iter().find(|a| {
                !["classic", "vanilla", "bcc", "wrath", "cata", "mists"]
                    .iter()
                    .any(|f| a.name.to_lowercase().contains(f))
            })
        })
        .map(|a| Pick::Guess(a))
        .unwrap_or(Pick::None)
}

/// The packager's flavor names for one of our catalog flavors.
///
/// Our `classic` maps to several of the packager's Classic lines.
fn packager_flavors(flavor: &str) -> Vec<&'static str> {
    match flavor {
        "retail" => vec!["mainline", "retail"],
        "classic_era" => vec!["classic", "vanilla", "era"],
        // Forever runs Era addons; a package built for it by name is taken
        // too.
        "forever" => vec!["forever", "classic", "vanilla", "era"],
        "classic" => vec!["mists", "cata", "wrath", "bcc", "tbc"],
        _ => vec!["mainline"],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_owner_and_a_repository_reach_the_api_path() {
        assert!(is_repo("BigWigsMods/BigWigs"));
        assert!(is_repo("Nnoggie/MythicDungeonTools.git"));
        for bad in ["BigWigs", "a/../../users/x", "../x", "a/b/c", "a/", "/b", "a b/c", "a/b?per_page=1"] {
            assert!(!is_repo(bad), "{bad}");
        }
    }

    fn answered(status: u16) -> NetError {
        NetError::Status { url: "https://api.github.com/x".into(), status }
    }

    #[test]
    fn a_component_only_takes_its_own_tags() {
        let tagged = |tag: &str, prerelease: bool| Release {
            tag_name: tag.into(),
            html_url: None,
            assets: Vec::new(),
            prerelease,
            draft: false,
        };

        let pack = Some("quests-audio-deDE");
        assert!(offered(&tagged("quests-audio-deDE/v1.0.1", false), pack, false));
        assert!(!offered(&tagged("quests-audio-deDE-extra/v1.0.1", false), pack, false));
        assert!(!offered(&tagged("spoken/v3.8.3", false), pack, false));

        // Pre-releases stay behind the channel, with or without a component.
        assert!(!offered(&tagged("quests-audio-deDE/v2-alpha", true), pack, false));
        assert!(offered(&tagged("quests-audio-deDE/v2-alpha", true), pack, true));
        assert!(offered(&tagged("5.22.0", true), None, true));
    }

    #[test]
    fn a_dead_link_is_told_apart_from_a_used_up_limit() {
        let gone = no_release("Auctionator/Auctionator", &answered(404));
        assert!(gone.contains("github.com/Auctionator/Auctionator"), "{gone}");
        assert!(gone.contains("addon's page"), "{gone}");

        assert!(no_release("a/b", &answered(403)).contains("limit"));
        assert!(no_release("a/b", &answered(500)).contains("HTTP 500"));
    }

    fn release(assets: &[(&str, u64)]) -> Release {
        Release {
            tag_name: "5.22.0".into(),
            html_url: Some("https://github.com/WeakAuras/WeakAuras2".into()),
            assets: assets
                .iter()
                .map(|(name, size)| Asset {
                    name: (*name).to_owned(),
                    browser_download_url: format!("https://example/{name}"),
                    size: *size,
                })
                .collect(),
            prerelease: false,
            draft: false,
        }
    }

    #[test]
    fn a_prerelease_is_reported_as_beta_and_a_release_as_stable() {
        let mut r = release(&[("WeakAuras-5.22.0.zip", 10)]);
        assert_eq!(channel_of(&r), Channel::Stable);
        r.prerelease = true;
        assert_eq!(channel_of(&r), Channel::Beta, "never alpha: GitHub has no such flag");
    }

    /// Trimmed from WeakAuras 5.22.0's real release.json.
    const MANIFEST: &str = r#"{ "releases": [
        { "name": "WeakAuras", "version": "5.22.0", "filename": "WeakAuras-5.22.0.zip",
          "nolib": false,
          "metadata": [ { "flavor": "mainline", "interface": 120100 },
                        { "flavor": "mists", "interface": 50504 },
                        { "flavor": "classic", "interface": 11509 } ] },
        { "filename": "WeakAuras-5.22.0-nolib.zip", "nolib": true, "metadata": [] } ] }"#;

    fn name_of<'a>(pick: &'a Pick<'a>) -> Option<&'a str> {
        match pick {
            Pick::Exact(a) | Pick::Guess(a) => Some(&a.name),
            _ => None,
        }
    }

    #[test]
    fn release_json_makes_the_flavor_choice_exact() {
        let manifest: ReleaseManifest = serde_json::from_str(MANIFEST).unwrap();
        let release = release(&[("release.json", 300), ("WeakAuras-5.22.0.zip", 10_529_827)]);

        let pick = pick_asset(&release, Some(&manifest), "retail");
        assert!(matches!(pick, Pick::Exact(_)), "a release.json match is not a guess");
        assert_eq!(name_of(&pick), Some("WeakAuras-5.22.0.zip"));
    }

    #[test]
    fn a_manifest_without_our_flavor_installs_nothing() {
        // WeakAuras 5.22.0: no mainline build, so nothing for retail.
        let manifest: ReleaseManifest = serde_json::from_str(
            r#"{"releases":[{"filename":"WeakAuras-5.22.0.zip","nolib":false,
                 "metadata":[{"flavor":"mists"},{"flavor":"classic"}]}]}"#,
        )
        .unwrap();
        let release = release(&[("WeakAuras-5.22.0.zip", 10_529_827)]);

        match pick_asset(&release, Some(&manifest), "retail") {
            Pick::WrongFlavor(flavors) => assert!(flavors.contains(&"mists".to_owned())),
            other => panic!("expected WrongFlavor, got {:?}", name_of(&other)),
        }
        // The same release IS installable for the flavors it does declare.
        assert!(matches!(pick_asset(&release, Some(&manifest), "classic"), Pick::Exact(_)));
    }

    #[test]
    fn a_nolib_build_is_never_chosen_automatically() {
        // nolib packages omit embedded libraries and break on their own.
        let manifest: ReleaseManifest = serde_json::from_str(MANIFEST).unwrap();
        let release = release(&[("WeakAuras-5.22.0-nolib.zip", 100), ("WeakAuras-5.22.0.zip", 200)]);

        let pick = pick_asset(&release, Some(&manifest), "retail");
        assert_eq!(name_of(&pick), Some("WeakAuras-5.22.0.zip"));
    }

    #[test]
    fn without_a_manifest_a_lone_zip_is_a_guess_not_a_certainty() {
        let release = release(&[("Addon-1.0.zip", 500)]);
        let pick = pick_asset(&release, None, "retail");
        assert!(matches!(pick, Pick::Guess(_)));
        assert_eq!(name_of(&pick), Some("Addon-1.0.zip"));
    }

    #[test]
    fn without_a_manifest_several_zips_are_matched_by_name() {
        let release = release(&[("Addon-classic.zip", 1), ("Addon-mainline.zip", 2)]);
        assert_eq!(name_of(&pick_asset(&release, None, "retail")), Some("Addon-mainline.zip"));
        assert_eq!(
            name_of(&pick_asset(&release, None, "classic_era")),
            Some("Addon-classic.zip")
        );
    }

    #[test]
    fn a_release_with_no_zip_resolves_to_nothing() {
        let release = release(&[("release.json", 300), ("source.tar.gz", 900)]);
        assert!(matches!(pick_asset(&release, None, "retail"), Pick::None));
    }
}
