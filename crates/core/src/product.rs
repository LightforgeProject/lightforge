//! WoW product identity and per-product profile.
//!
//! A product is one independently managed install: Retail, Classic, a PTR, or
//! a custom entry, each with its own pin and overrides.

use std::borrow::Cow;
use std::collections::HashSet;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Blizzard's TACT product code (the `--productcode=` argument, and the value
/// in a `.build.info` `Product!` column).
///
/// Official codes are variants; anything else round-trips through
/// [`ProductCode::Custom`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum ProductCode {
    /// Retail, `wow`
    Retail,
    /// Classic progression, `wow_classic`
    Classic,
    /// Classic Era, `wow_classic_era`
    ClassicEra,
    /// Retail PTR, `wowt`
    Ptr,
    /// The second retail PTR realm, `wowxptr`. Blizzard runs two at once
    /// during a patch cycle, and they carry different builds.
    Ptr2,
    /// Classic PTR, `wow_classic_ptr`
    ClassicPtr,
    /// Classic Era PTR, `wow_classic_era_ptr`
    EraPtr,
    /// Retail beta, `wow_beta`
    Beta,
    /// Classic-line beta, `wow_classic_beta`. Currently the "World of
    /// Warcraft: Forever" beta, which ships on the 1.x line.
    ClassicBeta,
    /// World of Warcraft: Forever, `wowf`. First published for the
    /// October 2026 stress test; Battle.net lists it in the Forever tile's
    /// version dropdown beside the beta.
    Forever,
    /// Any code Lightforge doesn't model explicitly, including custom entries.
    Custom(String),
}

impl ProductCode {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Retail => "wow",
            Self::Classic => "wow_classic",
            Self::ClassicEra => "wow_classic_era",
            Self::Ptr => "wowt",
            Self::Ptr2 => "wowxptr",
            Self::ClassicPtr => "wow_classic_ptr",
            Self::EraPtr => "wow_classic_era_ptr",
            Self::Beta => "wow_beta",
            Self::ClassicBeta => "wow_classic_beta",
            Self::Forever => "wowf",
            Self::Custom(code) => code,
        }
    }

    /// Which game this product is a build of.
    pub fn line(&self) -> ProductLine {
        match self {
            Self::Retail | Self::Ptr | Self::Ptr2 | Self::Beta => ProductLine::Retail,
            Self::Classic | Self::ClassicPtr => ProductLine::Classic,
            Self::ClassicEra | Self::EraPtr => ProductLine::ClassicEra,
            Self::ClassicBeta | Self::Forever => ProductLine::Forever,
            Self::Custom(code) => ProductLine::Custom(code.clone()),
        }
    }

    /// Which build of its line this product is.
    pub fn branch(&self) -> Branch {
        match self {
            Self::Retail | Self::Classic | Self::ClassicEra | Self::Forever | Self::Custom(_) => {
                Branch::Live
            }
            Self::Ptr | Self::ClassicPtr | Self::EraPtr => Branch::Ptr,
            Self::Ptr2 => Branch::Ptr2,
            Self::Beta | Self::ClassicBeta => Branch::Beta,
        }
    }

    /// A few characters for the product bar before a product has art: the
    /// word that tells them apart, so the two betas differ.
    pub fn short_name(&self) -> &str {
        match self {
            Self::Retail => "Retail",
            Self::Classic => "Classic",
            Self::ClassicEra => "Era",
            Self::Ptr => "PTR",
            Self::Ptr2 => "PTR 2",
            Self::ClassicPtr => "C-PTR",
            Self::EraPtr => "Era PTR",
            Self::Beta => "Beta",
            Self::ClassicBeta => "C-Beta",
            Self::Forever => "Forever",
            Self::Custom(code) => code,
        }
    }

    /// The game binary this product is expected to ship, by name only.
    ///
    /// A hint; [`crate::paths::game_executable`] prefers what is on disk.
    pub fn executable(&self) -> &str {
        match self {
            // `wowf`'s product config names `Wow.exe`, not a Classic name.
            Self::Retail | Self::Ptr | Self::Ptr2 | Self::Forever => "Wow.exe",
            Self::Classic | Self::ClassicEra | Self::ClassicPtr | Self::EraPtr => {
                "WowClassic.exe"
            }
            Self::Beta | Self::ClassicBeta => "WowB.exe",
            Self::Custom(_) => "Wow.exe",
        }
    }

    /// The install subdirectory derived from the code, e.g. `_retail_`: what
    /// is used when neither the product config nor the install itself says
    /// ([`crate::paths::Layout::flavor`]).
    ///
    /// Owned only for derived `wow_*` codes.
    pub fn install_dir(&self) -> Cow<'_, str> {
        Cow::Borrowed(match self {
            Self::Retail => "_retail_",
            Self::Classic => "_classic_",
            Self::ClassicEra => "_classic_era_",
            Self::Ptr => "_ptr_",
            Self::Ptr2 => "_xptr_",
            Self::ClassicPtr => "_classic_ptr_",
            Self::EraPtr => "_classic_era_ptr_",
            Self::Beta => "_beta_",
            // A real install carries `_classic_beta_/WowB.exe`.
            Self::ClassicBeta => "_classic_beta_",
            // No rule derives it: its product config names `_forever_`, and
            // that is what an install reads ([`crate::tact::product_config`]).
            Self::Forever => self.as_str(),
            // An unknown `wow_<flavor>` installs to `_<flavor>_`, as all known ones do.
            Self::Custom(code) => match code.strip_prefix("wow_") {
                Some(flavor) if !flavor.is_empty() => return Cow::Owned(format!("_{flavor}_")),
                _ => code,
            },
        })
    }
}

impl ProductCode {
    /// Whether a code can be a folder name ([`Self::install_dir`]): ASCII
    /// letters, digits and `_`, as all of Blizzard's are.
    pub fn is_well_formed(&self) -> bool {
        match self {
            Self::Custom(code) => is_well_formed(code),
            _ => true,
        }
    }
}

/// The rule behind [`ProductCode::is_well_formed`], for text not yet parsed.
pub fn is_well_formed(code: &str) -> bool {
    !code.is_empty() && code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

impl FromStr for ProductCode {
    type Err = std::convert::Infallible;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "wow" => Self::Retail,
            "wow_classic" => Self::Classic,
            "wow_classic_era" => Self::ClassicEra,
            "wowt" => Self::Ptr,
            "wowxptr" => Self::Ptr2,
            "wow_classic_ptr" => Self::ClassicPtr,
            "wow_classic_era_ptr" => Self::EraPtr,
            "wow_beta" => Self::Beta,
            "wow_classic_beta" => Self::ClassicBeta,
            "wowf" => Self::Forever,
            other => Self::Custom(other.to_owned()),
        })
    }
}

impl From<String> for ProductCode {
    fn from(s: String) -> Self {
        // Avoid re-allocating when the string is already a custom code.
        match s.parse::<Self>() {
            Ok(Self::Custom(_)) => Self::Custom(s),
            Ok(known) => known,
            Err(never) => match never {},
        }
    }
}

impl From<ProductCode> for String {
    fn from(code: ProductCode) -> Self {
        match code {
            ProductCode::Custom(s) => s,
            other => other.as_str().to_owned(),
        }
    }
}

impl fmt::Display for ProductCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Which game a product is, with the branch factored out.
///
/// PTR and beta are versions of a game: one tile per line, as Battle.net does.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProductLine {
    Retail,
    Classic,
    ClassicEra,
    /// "World of Warcraft: Forever": `wowf`, with the retired beta beside it.
    /// Its own line, as Battle.net's `WoWF` family and tile; its addons are Era's.
    Forever,
    /// A code Lightforge doesn't model: a line of one.
    Custom(String),
}

impl ProductLine {
    /// The stable key a manifest names this line by.
    pub fn as_str(&self) -> &str {
        match self {
            Self::Retail => "retail",
            Self::Classic => "classic",
            Self::ClassicEra => "classic_era",
            Self::Forever => "forever",
            Self::Custom(code) => code,
        }
    }

    /// The line's own name, no branch in it.
    pub fn label(&self) -> &str {
        match self {
            Self::Retail => "Retail",
            Self::Classic => "Classic",
            Self::ClassicEra => "Classic Era",
            Self::Forever => "Forever",
            Self::Custom(code) => code,
        }
    }

    /// The line's live product, also what a branch without art is themed from.
    pub fn head(&self) -> ProductCode {
        match self {
            Self::Retail => ProductCode::Retail,
            Self::Classic => ProductCode::Classic,
            Self::ClassicEra => ProductCode::ClassicEra,
            // Live `wowf`; the beta stays a branch.
            Self::Forever => ProductCode::Forever,
            Self::Custom(code) => ProductCode::Custom(code.clone()),
        }
    }

    /// Every branch of this line Lightforge knows, live first: the menu, not
    /// the inventory.
    pub fn branches(&self) -> Vec<ProductCode> {
        match self {
            Self::Retail => vec![ProductCode::Retail, ProductCode::Ptr, ProductCode::Ptr2, ProductCode::Beta],
            Self::Classic => vec![ProductCode::Classic, ProductCode::ClassicPtr],
            Self::ClassicEra => vec![ProductCode::ClassicEra, ProductCode::EraPtr],
            Self::Forever => vec![ProductCode::Forever, ProductCode::ClassicBeta],
            // Nothing is known about a custom code beyond itself.
            Self::Custom(code) => vec![ProductCode::Custom(code.clone())],
        }
    }
}

impl FromStr for ProductLine {
    type Err = std::convert::Infallible;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "retail" => Self::Retail,
            "classic" => Self::Classic,
            "classic_era" => Self::ClassicEra,
            "forever" => Self::Forever,
            other => Self::Custom(other.to_owned()),
        })
    }
}

/// Which build of a line a product is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Branch {
    Live,
    Ptr,
    /// The second PTR realm, which only the retail line runs.
    Ptr2,
    Beta,
}

impl Branch {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Live => "Live",
            Self::Ptr => "PTR",
            Self::Ptr2 => "PTR 2",
            Self::Beta => "Beta",
        }
    }
}

impl Branch {
    /// The stable key a manifest names this branch by.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::Ptr => "ptr",
            Self::Ptr2 => "ptr2",
            Self::Beta => "beta",
        }
    }
}

impl FromStr for Branch {
    type Err = UnknownBranch;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "live" => Ok(Self::Live),
            "ptr" => Ok(Self::Ptr),
            "ptr2" => Ok(Self::Ptr2),
            "beta" => Ok(Self::Beta),
            other => Err(UnknownBranch(other.to_owned())),
        }
    }
}

/// A manifest named a branch this build does not know.
///
/// The set is closed; callers fall back as if no branch were stated.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown branch `{0}`")]
pub struct UnknownBranch(pub String);

impl fmt::Display for Branch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Every product code this build knows by name, live builds first.
///
/// The built-in half of the catalog; [`Catalog`] layers the manifest on top.
pub const KNOWN_CODES: &[ProductCode] = &[
    ProductCode::Retail,
    ProductCode::Ptr,
    ProductCode::Ptr2,
    ProductCode::Beta,
    ProductCode::Classic,
    ProductCode::ClassicPtr,
    ProductCode::ClassicEra,
    ProductCode::EraPtr,
    ProductCode::Forever,
    ProductCode::ClassicBeta,
];

/// Whether Lightforge installs a product itself, or hands it to Battle.net.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The WoW family: Lightforge plans, downloads and launches it.
    Managed,
    /// Everything else: listed and started, never downloaded here (`SPEC.md`).
    HandOff,
    /// A game in a folder of its own ([`crate::standalone`]), Lightforge's
    /// while it signs in itself. Only [`crate::config::Config::kind_of`] says so.
    Standalone,
}

impl Kind {
    /// Which side a product code falls on, by its shape, so new codes work.
    /// A code without `wow` is a hand-off: the safe way to be wrong.
    pub fn of(code: &ProductCode) -> Self {
        match matches!(code, ProductCode::Custom(_)) && !code.as_str().starts_with("wow") {
            true => Self::HandOff,
            false => Self::Managed,
        }
    }
}

/// Blizzard's other games: product code, the program code an account's licences
/// name it by, and whether it can be played without buying anything.
/// After openbnet's catalog.
const OTHER_GAMES: &[(&str, &str, bool)] = &[
    ("osi", "OSI", false),
    ("d3", "D3", false),
    ("fenris", "Fen", false),
    ("anbs", "ANBS", true),
    ("hsb", "WTCG", true),
    ("hs_beta", "WTCG", true),
    ("w1r", "W1R", false),
    ("w2r", "W2R", false),
    ("w3", "W3", false),
    ("s1", "S1", true),
    ("s2", "S2", true),
    ("pro", "Pro", true),
    ("hero", "Hero", true),
];

/// The program code Blizzard's login server and the account's licences know
/// `code` by. `None` for a game that is not modelled.
pub fn program(code: &ProductCode) -> Option<&'static str> {
    match Kind::of(code) {
        Kind::Managed => Some("WoW"),
        Kind::HandOff | Kind::Standalone => other_game(code).map(|(_, program, _)| *program),
    }
}

/// The program codes of the games that have to be bought, or be in a
/// subscription.
pub fn paid_programs() -> impl Iterator<Item = &'static str> {
    OTHER_GAMES.iter().filter(|(.., free)| !free).map(|(_, program, _)| *program)
}

/// Whether an account with licences for `owned` lists `code`.
pub fn is_listed(code: &ProductCode, owned: &[String]) -> bool {
    program(code).is_some_and(|program| owned.iter().any(|have| have == program))
}

fn other_game(code: &ProductCode) -> Option<&'static (&'static str, &'static str, bool)> {
    OTHER_GAMES.iter().find(|(known, ..)| *known == code.as_str())
}

/// Whether an account can play a game, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Ownership {
    Owned,
    /// Missing from the account until first played, so its absence says little.
    FreeToPlay,
    NotOwned,
}

impl Ownership {
    /// What an account with licences for `owned` has of `code`. `None` for a
    /// game whose program code is not known.
    pub fn of(code: &ProductCode, owned: &[String]) -> Option<Self> {
        let (_, program, free) = other_game(code)?;
        Some(match (owned.iter().any(|have| have == program), free) {
            (true, _) => Self::Owned,
            (false, true) => Self::FreeToPlay,
            (false, false) => Self::NotOwned,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Owned => "owned",
            Self::FreeToPlay => "free to play",
            Self::NotOwned => "not on this account",
        }
    }
}

/// One product in the catalog: what it is, and where it sits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogEntry {
    pub code: ProductCode,
    /// Stable display name. Never an expansion name; see [`ProductLine`].
    pub label: String,
    pub line: ProductLine,
    pub branch: Branch,
    pub kind: Kind,
}

/// Which products exist, what they are called, and how they group.
///
/// Built in, then overridden by the hosted manifest: Blizzard publishes no
/// product listing. Only identity comes from the manifest; paths stay derived
/// from the code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalog {
    entries: Vec<CatalogEntry>,
}

impl Default for Catalog {
    fn default() -> Self {
        Self::builtin()
    }
}

impl Catalog {
    /// What this binary knows on its own, with no manifest in hand.
    pub fn builtin() -> Self {
        let wow = KNOWN_CODES.iter().map(|code| CatalogEntry {
            // "Forever", not "Forever Live".
            label: match code.branch() {
                Branch::Live => code.line().label().to_owned(),
                branch => format!("{} {}", code.line().label(), branch.label()),
            },
            line: code.line(),
            branch: code.branch(),
            kind: Kind::of(code),
            code: code.clone(),
        });

        // Everything else, from the version service's probe table. Filtered by
        // what is covered, not by kind: `wow_anniversary` is no variant.
        let rest = crate::tact::version::KNOWN_PRODUCTS
            .iter()
            .map(|(code, label)| (ProductCode::from((*code).to_owned()), *label))
            .filter(|(code, _)| !KNOWN_CODES.contains(code))
            .map(|(code, label)| CatalogEntry {
                label: label.to_owned(),
                line: code.line(),
                branch: code.branch(),
                kind: Kind::of(&code),
                code,
            });

        Self { entries: wow.chain(rest).collect() }
    }

    /// Layer stated entries over the built-in ones.
    ///
    /// A stated code replaces its built-in entry, an unknown one is appended,
    /// in the manifest's order.
    pub fn with(stated: impl IntoIterator<Item = CatalogEntry>) -> Self {
        let mut entries: Vec<CatalogEntry> = stated.into_iter().collect();
        for builtin in Self::builtin().entries {
            if !entries.iter().any(|e| e.code == builtin.code) {
                entries.push(builtin);
            }
        }
        Self { entries }
    }

    pub fn entries(&self) -> &[CatalogEntry] {
        &self.entries
    }

    pub fn get(&self, code: &ProductCode) -> Option<&CatalogEntry> {
        self.entries.iter().find(|e| &e.code == code)
    }

    /// Which line a code belongs to according to the catalog, falling back to
    /// what the code itself says.
    pub fn line_of(&self, code: &ProductCode) -> ProductLine {
        self.get(code).map(|e| e.line.clone()).unwrap_or_else(|| code.line())
    }

    /// Adopt the product codes Battle.net itself uses (`hs_beta`, not `hsb`).
    /// Two codes are one game when they share a Battle.net game family.
    pub fn reconcile(&mut self, known: &[String]) {
        for entry in &mut self.entries {
            if entry.kind != Kind::HandOff {
                continue;
            }
            let Some(family) = crate::battlenet::game_uid(&entry.code) else {
                continue;
            };
            let theirs = known.iter().find(|code| {
                code.as_str() != entry.code.as_str()
                    && crate::battlenet::game_uid(&ProductCode::from((*code).clone()))
                        .as_deref()
                        == Some(family.as_str())
            });
            if let Some(code) = theirs {
                entry.code = ProductCode::from(code.clone());
                entry.line = entry.code.line();
            }
        }
        // The asset manifest names Hearthstone under both codes; keep the first.
        let mut seen: HashSet<ProductCode> = HashSet::new();
        self.entries.retain(|entry| seen.insert(entry.code.clone()));
    }

    /// Products Lightforge downloads itself.
    pub fn managed(&self) -> impl Iterator<Item = &CatalogEntry> {
        self.entries.iter().filter(|e| e.kind == Kind::Managed)
    }

    /// Products that are Battle.net's to install and start.
    pub fn hand_offs(&self) -> impl Iterator<Item = &CatalogEntry> {
        self.entries.iter().filter(|e| e.kind == Kind::HandOff)
    }

    /// Every branch of one line, live first, in catalog order.
    pub fn branches(&self, line: &ProductLine) -> Vec<&CatalogEntry> {
        let mut found: Vec<&CatalogEntry> =
            self.entries.iter().filter(|e| &e.line == line).collect();
        // The head first, which is the live branch everywhere but Forever.
        let head = line.head();
        found.sort_by_key(|e| {
            let rank = match e.branch {
                Branch::Live => 0,
                Branch::Ptr => 1,
                Branch::Ptr2 => 2,
                Branch::Beta => 3,
            };
            (e.code != head, rank)
        });
        found
    }
}

/// A product as Lightforge presents it: identity plus its user-facing label.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Product {
    pub code: ProductCode,
    /// Name shown in the UI, e.g. "World of Warcraft" or "Classic Era".
    pub display_name: String,
    pub profile: ProductProfile,
}

impl Product {
    pub fn new(code: ProductCode, display_name: impl Into<String>) -> Self {
        Self {
            code,
            display_name: display_name.into(),
            profile: ProductProfile::default(),
        }
    }
}

/// One of the World of Warcraft accounts a Battle.net account can hold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WowAccount {
    /// `WoW1`.
    pub name: String,
    /// As Blizzard's account site labels it: `US`, `EU`, `PTR`.
    pub region: String,
}

impl fmt::Display for WowAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.name, self.region)
    }
}

/// Everything the user can configure per product.
///
/// `None` on a field means the app-wide default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProductProfile {
    /// Which Proton-GE build this product launches under. `None` means the
    /// app-wide default applies.
    pub proton_ge_version: Option<String>,
    /// Id of the storage library this product is in; `None` until the install
    /// is queued, meaning the default.
    pub library: Option<String>,
    /// Launch settings for this product: wrappers and environment.
    pub tweaks: crate::tweaks::Tweaks,
    /// Steam-style launch options, `%command%` where the game goes; see
    /// [`crate::launch_options`]. Empty for none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub launch_options: String,
    /// Multi-box: how many clients PLAY starts, up to
    /// [`crate::multibox::MAX_CLIENTS`]. `None` is off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub multibox: Option<u8>,
    /// The language this product is installed in, e.g. `deDE`. `None` follows
    /// [`crate::config::Config::locale`], the one chosen at setup.
    pub locale: Option<String>,
    /// The folder the game was installed into and its binary, as its product
    /// config named them: a record of the install, not a setting.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub install_dir: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub executable: Option<String>,
    /// The World of Warcraft account Lightforge's own sign-in plays on.
    /// `None` until picked, which only several accounts need.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wow_account: Option<WowAccount>,
}

/// The high-resolution texture pack's manifest tag. The launcher no longer
/// fetches it, only finds and deletes what earlier builds did: of the WoW
/// product configs only `wow_classic`'s `install_packages` offers it.
pub const HIGH_RES: &str = "HighRes";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_well_formed_only_as_a_plain_folder_name() {
        for good in ["wow", "wow_classic_era", "d4", "Pro", "hs_beta"] {
            assert!(is_well_formed(good), "{good}");
        }
        for bad in ["", "../wow", "a/b", "wow.ptr", "wow-ptr", "wöw", " wow"] {
            assert!(!is_well_formed(bad), "{bad:?}");
        }
        assert!(ProductCode::Retail.is_well_formed());
    }

    #[test]
    fn official_codes_round_trip() {
        for code in [
            "wow",
            "wow_classic",
            "wow_classic_era",
            "wowt",
            "wow_classic_ptr",
            "wow_beta",
        ] {
            let parsed: ProductCode = code.parse().unwrap();
            assert_eq!(parsed.as_str(), code);
        }
    }

    #[test]
    fn unknown_code_becomes_custom() {
        let parsed: ProductCode = "turtle_wow".parse().unwrap();
        assert_eq!(parsed, ProductCode::Custom("turtle_wow".into()));
        assert_eq!(parsed.install_dir(), "turtle_wow");
        // A code shaped like a WoW flavor gets a WoW flavor directory.
        let future: ProductCode = "wow_midnight_ptr".parse().unwrap();
        assert_eq!(future.install_dir(), "_midnight_ptr_");
    }

    #[test]
    fn the_catalog_is_one_list_rather_than_two_that_drift() {
        let catalog = Catalog::builtin();

        // The WoW family, which Lightforge downloads.
        for code in KNOWN_CODES {
            let entry = catalog.get(code).unwrap_or_else(|| panic!("{}", code.as_str()));
            assert_eq!(entry.kind, Kind::Managed, "{}", code.as_str());
        }

        // And everything the version service probes for, which it does not.
        for (code, label) in crate::tact::version::KNOWN_PRODUCTS {
            let code = ProductCode::from((*code).to_owned());
            let entry = catalog.get(&code).unwrap_or_else(|| panic!("{}", code.as_str()));
            if entry.kind == Kind::HandOff {
                assert_eq!(&entry.label, label, "{}", code.as_str());
            }
        }

        assert!(catalog.hand_offs().any(|e| e.label == "Hearthstone"));
        assert!(catalog.managed().any(|e| e.code == ProductCode::Retail));
    }

    #[test]
    fn the_clients_own_code_wins_over_our_table() {
        let mut catalog = Catalog::builtin();
        // What our table calls Hearthstone before anyone asks the client.
        assert!(catalog.get(&ProductCode::from("hsb".to_owned())).is_some());

        catalog.reconcile(&["battle_net".into(), "hs_beta".into(), "wow".into()]);

        // Now it is the code `product.db` and the browse panel will agree on.
        assert!(catalog.get(&ProductCode::from("hs_beta".to_owned())).is_some());
        assert!(catalog.get(&ProductCode::from("hsb".to_owned())).is_none());

        // And a managed product is never rewritten by what Battle.net thinks.
        assert!(catalog.get(&ProductCode::Retail).is_some());
    }

    #[test]
    fn one_game_under_two_manifest_keys_is_one_row() {
        // The asset manifest states Hearthstone twice, under both codes, so
        // that either one finds its artwork. That must not become two rows.
        let stated = ["hsb", "hs_beta"].map(|code| {
            let code = ProductCode::from(code.to_owned());
            CatalogEntry {
                label: "Hearthstone".to_owned(),
                line: code.line(),
                branch: code.branch(),
                kind: Kind::of(&code),
                code,
            }
        });
        let mut catalog = Catalog::with(stated);
        assert_eq!(catalog.hand_offs().filter(|e| e.label == "Hearthstone").count(), 2);

        catalog.reconcile(&["battle_net".into(), "hs_beta".into()]);

        let rows: Vec<&CatalogEntry> =
            catalog.hand_offs().filter(|e| e.label == "Hearthstone").collect();
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(rows[0].code, ProductCode::from("hs_beta".to_owned()));
    }

    #[test]
    fn ownership_tells_owned_free_and_unbought_games_apart() {
        let owned = ["WoW".to_owned(), "Fen".to_owned(), "WTCG".to_owned()];
        let of = |code: &str| Ownership::of(&ProductCode::from(code.to_owned()), &owned);
        assert_eq!(of("fenris"), Some(Ownership::Owned));
        assert_eq!(of("hs_beta"), Some(Ownership::Owned));
        assert_eq!(of("pro"), Some(Ownership::FreeToPlay));
        assert_eq!(of("d3"), Some(Ownership::NotOwned));
        assert_eq!(of("rtro"), None);
    }

    #[test]
    fn only_games_that_cost_something_are_paid_programs() {
        let paid: Vec<&str> = paid_programs().collect();
        assert!(paid.contains(&"Fen") && !paid.contains(&"WTCG"));
    }

    #[test]
    fn every_builtin_hand_off_has_a_known_ownership() {
        for entry in Catalog::builtin().hand_offs() {
            assert!(Ownership::of(&entry.code, &[]).is_some(), "{}", entry.code);
        }
    }

    #[test]
    fn reconciling_against_an_unknown_machine_changes_nothing() {
        let mut catalog = Catalog::builtin();
        let before = catalog.clone();
        // No Battle.net config, or a client that has never seen these games.
        catalog.reconcile(&[]);
        assert_eq!(catalog, before);
    }

    #[test]
    fn what_lightforge_will_not_install_is_decided_by_the_code_shape() {
        // Blizzard's other titles.
        for code in ["hsb", "d3", "fenris", "pro"] {
            assert_eq!(Kind::of(&ProductCode::from(code.to_owned())), Kind::HandOff, "{code}");
        }
        // The WoW family, known and not yet known alike.
        for code in ["wow", "wowt", "wow_classic_era", "wow_midnight_ptr", "wow_anniversary"] {
            assert_eq!(Kind::of(&ProductCode::from(code.to_owned())), Kind::Managed, "{code}");
        }
    }

    #[test]
    fn every_known_code_belongs_to_a_line_that_lists_it_back() {
        let codes = [
            ProductCode::Retail,
            ProductCode::Ptr,
            ProductCode::Ptr2,
            ProductCode::Beta,
            ProductCode::Classic,
            ProductCode::ClassicPtr,
            ProductCode::ClassicEra,
            ProductCode::EraPtr,
            ProductCode::ClassicBeta,
        ];
        for code in codes {
            let line = code.line();
            assert!(
                line.branches().contains(&code),
                "{} claims line {} but that line does not list it",
                code.as_str(),
                line.label()
            );
        }
    }

    #[test]
    fn a_lines_head_is_its_first_branch() {
        for line in [
            ProductLine::Retail,
            ProductLine::Classic,
            ProductLine::ClassicEra,
            ProductLine::Forever,
        ] {
            let head = line.head();
            assert_eq!(head.line(), line, "{} head is in another line", line.label());
            assert_eq!(
                head,
                line.branches()[0],
                "{} head is not its first branch",
                line.label()
            );
        }
    }

    #[test]
    fn a_custom_code_is_its_own_line_of_one() {
        let code = ProductCode::Custom("turtle_wow".into());
        let line = code.line();
        assert_eq!(line.branches(), vec![code.clone()]);
        assert_eq!(line.head(), code);
        assert_eq!(code.branch(), Branch::Live);
    }

    #[test]
    fn the_new_codes_round_trip_through_their_strings() {
        for code in [ProductCode::Ptr2, ProductCode::EraPtr] {
            assert_eq!(code.as_str().parse::<ProductCode>().unwrap(), code);
        }
        assert_eq!(ProductCode::Ptr2.install_dir(), "_xptr_");
        assert_eq!(ProductCode::EraPtr.install_dir(), "_classic_era_ptr_");
    }

    /// Its folder comes from its product config ([`crate::tact::product_config`]).
    #[test]
    fn forever_is_its_own_line() {
        let code: ProductCode = "wowf".parse().unwrap();
        assert_eq!(code, ProductCode::Forever);
        assert_eq!(code.executable(), "Wow.exe");
        assert_eq!(code.line(), ProductLine::Forever);
        assert_eq!(code.branch(), Branch::Live);
        assert_eq!(ProductLine::Forever.head(), ProductCode::Forever, "live leads, the beta is retired");
        assert_eq!(ProductLine::Forever.branches(), vec![ProductCode::Forever, ProductCode::ClassicBeta]);
    }

    /// Add a game lists only live branches, so this is what puts Forever in it.
    #[test]
    fn the_builtin_catalog_names_a_live_branch_after_its_line() {
        let catalog = Catalog::builtin();
        assert_eq!(catalog.get(&ProductCode::Forever).unwrap().label, "Forever");
        assert_eq!(catalog.get(&ProductCode::ClassicBeta).unwrap().label, "Forever Beta");
    }
}
