//! Artwork from Blizzard's own catalogue, the one its client draws from.
//!
//! Published like a game build, as the product `catalogs`. The build config
//! names a root, which lists *fragments*, JSON, about one per game:
//!
//! ```text
//! products[].base.types.<type>   uid, logo, background   over the same in base
//!   installs[<uid>].tact_product                         the product code
//!   files.default[<game>#<NAME>].hash                    where a picture is
//!   strings.default[<game>#<NAME>]                       a text
//! ```
//!
//! Every file is named by its MD5, so one that is on disk is never asked for
//! again, and the catalogue is only read anew when its build changes.

use std::collections::BTreeMap;

use futures_util::stream::{self, StreamExt, TryStreamExt};
use serde::Deserialize;

use super::{AssetError, AssetRef, Manifest, Theme, SCHEMA_VERSION};
use crate::net::Http;
use crate::product::{self, Catalog, Kind, ProductCode};
use crate::tact::cdn::{Client, Endpoint, Kind as CdnKind};
use crate::tact::version::{self, Region, Version};

const PRODUCT: &str = "catalogs";
const ORIGINS: [&str; 2] = ["https://us.cdn.blizzard.com", "https://level3.ssl.blizzard.com"];

/// Goes up when more is read out of the same catalogue.
const READING: u32 = 2;

/// Blizzard's own games that Lightforge does not know and Game Pass does not
/// have. Nothing in the catalogue tells them from other publishers' games.
const ALSO_LISTED: [&str; 3] = ["W1", "W2", "gryphon"];

fn endpoints() -> Vec<Endpoint> {
    ORIGINS.map(|origin| Endpoint { origin: origin.to_owned(), path: format!("tpr/{PRODUCT}") }).into()
}

/// The file `md5` names.
pub(super) async fn fetch(http: &Http, md5: &str) -> Result<Vec<u8>, AssetError> {
    Ok(Client::new(endpoints())?.fetch_md5_verified(http, CdnKind::Data, md5).await?)
}

/// The art of every known product, or `None` if `known` is what a read would
/// give again.
pub(super) async fn manifest(http: &Http, known: Option<&str>) -> Result<Option<Manifest>, AssetError> {
    let versions = version::versions(http, Region::Us, PRODUCT).await?;
    let latest = latest(&versions).ok_or(version::VersionError::EmptyTable)?;
    // With our version: another one can know more products.
    let build = format!("{} {} {READING}", latest.build_config, env!("CARGO_PKG_VERSION"));
    if known == Some(build.as_str()) {
        return Ok(None);
    }

    let config = Client::new(endpoints())?.fetch_md5_verified(http, CdnKind::Config, &latest.build_config).await?;
    let root = root_of(&String::from_utf8_lossy(&config)).ok_or(AssetError::NoCatalogue)?;
    let root: Root = serde_json::from_slice(&fetch(http, &root).await?).map_err(AssetError::Parse)?;

    let hashes: Vec<String> = root.fragments.into_iter().filter(FragmentRef::is_public).map(|f| f.hash).collect();
    let fragments: Vec<Option<Fragment>> = stream::iter(hashes)
        .map(|hash| async move { fragment(http, &hash).await })
        .buffered(8)
        .try_collect()
        .await?;
    Ok(Some(Manifest { build: Some(build), ..themes(fragments.into_iter().flatten().collect()) }))
}

/// `None` for one that does not read: a game of another shape costs its own
/// art, not everyone's.
async fn fragment(http: &Http, hash: &str) -> Result<Option<Fragment>, AssetError> {
    let bytes = fetch(http, hash).await?;
    Ok(serde_json::from_slice(&bytes)
        .inspect_err(|e| tracing::warn!("artwork: catalogue fragment {hash} does not read: {e}"))
        .ok())
}

/// The table has a row per format of the catalogue (`PUB-30`), not per region.
fn latest(versions: &[Version]) -> Option<&Version> {
    versions.iter().max_by_key(|v| (v.versions_name.parse::<u64>().unwrap_or(0), v.build_id))
}

/// `root = <hash>`, with a second hash where the config names both keys.
fn root_of(config: &str) -> Option<String> {
    let value = config.lines().find_map(|line| line.strip_prefix("root = "))?;
    value.split_whitespace().last().map(str::to_owned)
}

#[derive(Debug, Deserialize)]
struct Root {
    fragments: Vec<FragmentRef>,
}

#[derive(Debug, Deserialize)]
struct FragmentRef {
    hash: String,
    requires: Option<serde_json::Value>,
    decryption_key_id: Option<String>,
}

impl FragmentRef {
    /// Conditional ones adjust a game for some accounts and countries, and
    /// encrypted ones are not on the CDN at all.
    fn is_public(&self) -> bool {
        self.requires.is_none() && self.decryption_key_id.is_none()
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Fragment {
    products: Vec<Product>,
    installs: BTreeMap<String, Install>,
    /// By locale, `default` among them.
    files: BTreeMap<String, BTreeMap<String, File>>,
    strings: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Product {
    base: Base,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Base {
    name: Option<String>,
    #[serde(flatten)]
    look: Look,
    types: BTreeMap<String, Look>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Look {
    uid: Option<String>,
    logo: Option<String>,
    background: Option<String>,
    icon_svg: Option<String>,
    /// World of Warcraft's versions have a mark each, and it is here.
    play_selector_icon: Option<String>,
    badges: Vec<Badge>,
}

impl Look {
    /// The badge is `hidden` until a conditional fragment shows it, for the
    /// countries that have Game Pass.
    fn game_pass(&self) -> bool {
        self.badges.iter().any(|badge| badge.id == "game_pass")
    }
}

#[derive(Debug, Deserialize)]
struct Badge {
    id: String,
}

#[derive(Debug, Deserialize)]
struct Install {
    #[serde(default)]
    tact_product: Option<String>,
}

#[derive(Debug, Deserialize)]
struct File {
    hash: String,
}

fn themes(fragments: Vec<Fragment>) -> Manifest {
    let builtin = Catalog::builtin();
    let label = |code: &str| builtin.get(&ProductCode::from(code.to_owned())).map(|entry| entry.label.clone());
    let mut files: BTreeMap<&str, &str> = BTreeMap::new();
    let mut tact: BTreeMap<&str, &str> = BTreeMap::new();
    let mut strings: BTreeMap<&str, &str> = BTreeMap::new();
    for fragment in &fragments {
        let pictures = fragment.files.get("default").into_iter().flatten();
        files.extend(pictures.map(|(name, file)| (name.as_str(), file.hash.as_str())));
        let installs = fragment.installs.iter();
        tact.extend(installs.filter_map(|(uid, install)| Some((uid.as_str(), install.tact_product.as_deref()?))));
        let texts = fragment.strings.get("default").into_iter().flatten();
        strings.extend(texts.map(|(name, text)| (name.as_str(), text.as_str())));
    }

    let mut products = BTreeMap::new();
    let mut unsupported = BTreeMap::new();
    for base in fragments.iter().flat_map(|fragment| &fragment.products).map(|product| &product.base) {
        for (kind, look) in &base.types {
            let Some(uid) = look.uid.as_deref().or(base.look.uid.as_deref()) else { continue };
            let code = tact.get(uid).copied().unwrap_or(uid);
            let game_pass = look.game_pass() || base.look.game_pass();
            let picture = |pick: fn(&Look) -> Option<&String>| {
                let name = pick(look).or_else(|| pick(&base.look))?;
                asset(files.get(name.as_str())?)
            };
            let icon = picture(|look| look.play_selector_icon.as_ref()).or_else(|| picture(|look| look.icon_svg.as_ref()));
            let Some(label) = label(code) else {
                let name = base.name.as_deref().and_then(|name| strings.get(name));
                if let Some(name) = name.filter(|_| kind == "retail" && (game_pass || ALSO_LISTED.contains(&code))) {
                    let label = (*name).to_owned();
                    let theme = Theme { label, line: None, branch: None, logo: None, background: None, icon, game_pass };
                    unsupported.insert(code.to_owned(), theme);
                }
                continue;
            };
            let theme = Theme {
                label,
                line: None,
                branch: None,
                logo: picture(|look| look.logo.as_ref()),
                background: picture(|look| look.background.as_ref()),
                icon,
                game_pass,
            };
            // Battle.net's own name for a game can be the one we go by:
            // Hearthstone's `hs_beta`, where the CDN has `hsb`.
            let alias = ProductCode::from(uid.to_owned());
            if uid != code && Kind::of(&alias) == Kind::HandOff && product::program(&alias).is_some() {
                products.insert(uid.to_owned(), theme.clone());
            }
            products.insert(code.to_owned(), theme);
        }
    }
    let default = Some(ProductCode::Retail.as_str().to_owned());
    Manifest { schema: SCHEMA_VERSION, default, products, unsupported, build: None }
}

fn asset(md5: &str) -> Option<AssetRef> {
    let url = endpoints().first()?.url(CdnKind::Data, md5).ok()?;
    Some(AssetRef { url, sha256: None, md5: Some(md5.to_owned()), height: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Six games' fragments of 2026-12-24, cut to what is read here.
    fn catalogue() -> Manifest {
        themes(serde_json::from_str(include_str!("../../tests/fixtures/catalogue/fragments.json")).unwrap())
    }

    fn icon<'a>(manifest: &'a Manifest, code: &str) -> &'a str {
        manifest.products[code].icon.as_ref().unwrap().md5.as_deref().unwrap()
    }

    #[test]
    fn every_known_version_of_a_game_has_its_own_art() {
        let manifest = catalogue();
        let codes: Vec<&str> = manifest.products.keys().map(String::as_str).collect();
        assert_eq!(
            codes,
            [
                "hs_beta", "hsb", "osi", "wow", "wow_anniversary", "wow_beta", "wow_classic", "wow_classic_beta",
                "wow_classic_era", "wow_classic_era_ptr", "wow_classic_ptr", "wowf", "wowt", "wowxptr",
            ]
        );
        for (code, theme) in &manifest.products {
            assert!(theme.logo.is_some() && theme.background.is_some() && theme.icon.is_some(), "{code}");
        }
        assert_ne!(manifest.products["wow"].logo, manifest.products["wow_classic_era"].logo);
        assert_ne!(icon(&manifest, "wow"), icon(&manifest, "wow_classic_era"));
        assert_eq!(icon(&manifest, "wow"), icon(&manifest, "wowt"));
    }

    #[test]
    fn games_lightforge_cannot_install_are_listed_apart_from_the_products() {
        let manifest = catalogue();
        let listed: Vec<(&str, &str, bool)> =
            manifest.unsupported.iter().map(|(code, t)| (code.as_str(), t.label.as_str(), t.game_pass)).collect();
        assert_eq!(listed, [("aqua", "Avowed", true), ("gryphon", "Warcraft Rumble", false)]);
        assert!(manifest.unsupported.values().all(|theme| theme.icon.is_some()));
        assert!(manifest.catalog().get(&ProductCode::from("aqua".to_owned())).is_none());
    }

    #[test]
    fn a_game_in_game_pass_is_marked() {
        let manifest = catalogue();
        assert!(manifest.products["osi"].game_pass);
        assert!(!manifest.products["wow"].game_pass && !manifest.products["hsb"].game_pass);
    }

    #[test]
    fn conditional_and_encrypted_fragments_are_left_out() {
        let root: Root = serde_json::from_str(
            r#"{"fragments": [
                {"hash": "8d1c", "name": "osi"},
                {"hash": "51aa", "name": "osi_cn", "requires": {"region": ["CN"]}},
                {"hash": "f85e", "name": "moon", "decryption_key_id": "catalog-decryption-key-moon2", "encrypted_hash": "a7d9"}
            ]}"#,
        )
        .unwrap();
        let public: Vec<&str> = root.fragments.iter().filter(|f| f.is_public()).map(|f| f.hash.as_str()).collect();
        assert_eq!(public, ["8d1c"]);
    }

    #[test]
    fn a_picture_is_where_its_hash_says() {
        let logo = catalogue().products["osi"].logo.clone().unwrap();
        let md5 = logo.md5.unwrap();
        assert_eq!(logo.url, format!("https://us.cdn.blizzard.com/tpr/catalogs/data/{}/{}/{md5}", &md5[..2], &md5[2..4]));
    }

    #[test]
    fn the_newest_format_of_the_catalogue_is_read() {
        let row = |region: &str, versions_name: &str, build_id| Version {
            region: region.into(),
            build_config: String::new(),
            cdn_config: String::new(),
            key_ring: None,
            build_id,
            versions_name: versions_name.into(),
            product_config: String::new(),
        };
        let rows = [row("PUB-29", "2547", 422), row("PUB-30", "5329", 431), row("PUB-23", "928", 28)];
        assert_eq!(latest(&rows).unwrap().region, "PUB-30");
    }
}
