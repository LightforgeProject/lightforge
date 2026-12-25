//! Games: everything Blizzard publishes and what Game Pass adds, by icon.

use crate::*;
use iced::widget::{column, grid};
use lightforge_core::product::{self, Ownership};

/// The mark on a card.
const MARK: f32 = 56.0;
const CARD_HEIGHT: f32 = 88.0;
/// The widest a card gets before the grid adds a column.
const CARD_WIDTH: f32 = 420.0;

/// One game on the page.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Listed {
    pub(crate) code: ProductCode,
    pub(crate) label: String,
    /// `None` without a signed-in account, and for World of Warcraft.
    ownership: Option<Ownership>,
    pub(crate) game_pass: bool,
    /// Why it cannot be added, if it cannot.
    pub(crate) blocked: Option<&'static str>,
}

/// The page's groups, in order, after its filter.
#[derive(Debug, Default)]
pub(crate) struct Games {
    pub(crate) warcraft: Vec<Listed>,
    pub(crate) others: Vec<Listed>,
    pub(crate) blocked: Vec<Listed>,
}

impl Lightforge {
    /// The programs on the account, while Lightforge signs in itself.
    fn account_games(&self) -> Option<&[String]> {
        self.config.owned_games.as_deref().filter(|_| self.config.own_login)
    }

    fn listed(&self, entry: &CatalogEntry) -> Listed {
        let blocked = match self.kind_of(&entry.code) {
            Kind::HandOff if self.config.own_login => Some("not supported yet"),
            Kind::HandOff if !self.config.uses_battle_net() => Some("needs Battle.net"),
            _ => None,
        };
        Listed {
            code: entry.code.clone(),
            label: entry.label.clone(),
            ownership: self.account_games().and_then(|owned| Ownership::of(&entry.code, owned)),
            game_pass: self
                .manifest
                .as_ref()
                .and_then(|manifest| manifest.own_theme(&entry.code))
                .is_some_and(|theme| theme.game_pass),
            blocked,
        }
    }

    fn passes_filter(&self, game: &Listed) -> bool {
        match self.games_filter {
            GamesFilter::All => true,
            GamesFilter::Mine => {
                self.account_games().is_none_or(|owned| product::is_listed(&game.code, owned))
            }
            GamesFilter::Installed => self.installed_versions.contains_key(game.code.as_str()),
            GamesFilter::GamePass => game.game_pass,
        }
    }

    pub(crate) fn games(&self) -> Games {
        // Line heads only (Forever's head is its beta).
        let warcraft = self.catalog.managed().filter(|e| e.code == e.line.head()).map(|e| self.listed(e));
        let (others, mut blocked): (Vec<Listed>, Vec<Listed>) =
            self.other_games().into_iter().map(|e| self.listed(e)).partition(|game| game.blocked.is_none());
        let unsupported = self.manifest.iter().flat_map(|manifest| &manifest.unsupported);
        blocked.extend(unsupported.map(|(code, theme)| Listed {
            code: ProductCode::from(code.clone()),
            label: theme.label.clone(),
            ownership: None,
            game_pass: theme.game_pass,
            blocked: Some("not supported yet"),
        }));

        let mut games = Games { warcraft: warcraft.collect(), others, blocked };
        for group in [&mut games.warcraft, &mut games.others, &mut games.blocked] {
            group.retain(|game| self.passes_filter(game));
        }
        games.others.sort_by_key(|game| game.ownership.unwrap_or(Ownership::NotOwned));
        games.blocked.sort_by(|a, b| a.label.cmp(&b.label));
        games
    }

    pub(crate) fn games_screen(&self) -> Element<'_, Message> {
        let games = self.games();
        let mut body = column![].spacing(theme::LG);
        if self.config.own_login && self.config.owned_games.is_none() {
            body = body.push(muted(
                "Sign in under Settings › Account to see which ones you own.".to_owned(),
                theme::LABEL,
            ));
        }
        if self.games_filter == GamesFilter::GamePass {
            body = body.push(muted(
                "Included with Xbox Game Pass. Playing them needs an active membership linked to your Battle.net account."
                    .to_owned(),
                theme::LABEL,
            ));
        }
        let groups = [
            ("World of Warcraft", games.warcraft),
            ("Other Blizzard games", games.others),
            ("Not available in Lightforge", games.blocked),
        ];
        if groups.iter().all(|(_, games)| games.is_empty()) {
            body = body.push(muted("No games here.".to_owned(), theme::BODY));
        }
        for (title, games) in groups {
            if games.is_empty() {
                continue;
            }
            let cards = grid(games.into_iter().map(|game| self.game_card(game)))
                .fluid(CARD_WIDTH)
                .height(Length::Shrink)
                .spacing(theme::SM);
            body = body.push(column![group_label(title, None), cards].spacing(theme::SM));
        }
        self.page("Games", None, Some(self.games_filters()), body.into())
    }

    fn games_filters(&self) -> Element<'_, Message> {
        let offered = |filter: &GamesFilter| *filter != GamesFilter::Mine || self.account_games().is_some();
        row(GamesFilter::ALL.into_iter().filter(offered).map(|filter| {
            tappable(
                format!("games {}", filter.label()),
                Some(Message::GamesFilter(filter)),
                button(text(filter.label()).size(theme::tap_text(theme::LABEL)))
                    .padding(theme::tap([theme::SM, theme::MD]))
                    .style(match self.games_filter == filter {
                        true => theme::selected,
                        false => theme::ghost,
                    }),
            )
        }))
        .spacing(theme::XS)
        .into()
    }

    fn game_card(&self, game: Listed) -> Element<'_, Message> {
        let tracked = self.choices.iter().any(|c| c.code == game.code);
        let key = format!("game {}", game.code.as_str());
        // One that is in the band can be opened and removed whatever it is.
        let action = match (tracked, game.blocked) {
            (true, _) => Some(
                secondary("Remove", Message::RemoveProduct(game.code.clone()))
                    .keyed(key, self.leaves_a_game(&game.code)),
            ),
            (false, None) => Some(secondary("Add", Message::AddProduct(game.code.clone())).keyed(key, true)),
            (false, Some(_)) => None,
        };
        let open = action.is_some().then(|| Message::OpenProduct(game.code.clone()));
        let dimmed = game.blocked.is_some();

        let mark = self.tile_art(&game.code.line()).map(|mark| {
            image(mark.handle.clone())
                .content_fit(ContentFit::Contain)
                .width(Length::Fixed(MARK))
                .height(Length::Fixed(MARK))
                .opacity(if dimmed { 0.45_f32 } else { 1.0_f32 })
        });
        let installed = self.installed_versions.contains_key(game.code.as_str()).then_some("installed");
        let facts: Vec<&str> =
            installed.into_iter().chain(game.ownership.map(Ownership::label)).chain(game.blocked).collect();
        let mut below = row![].spacing(theme::SM).align_y(Alignment::Center);
        if !facts.is_empty() {
            below = below.push(muted(facts.join(", "), theme::CAPTION));
        }
        if game.game_pass {
            below = below.push(
                container(text("Game Pass").size(theme::CAPTION))
                    .padding([1.0, theme::SM])
                    .style(theme::badge(theme::OK)),
            );
        }
        let label = text(game.label).size(theme::BODY).color(if dimmed { theme::MUTED } else { theme::TEXT });
        let face = row![container(mark).center(Length::Fixed(MARK))]
            .push(column![label, below].spacing(theme::XS).width(Length::Fill))
            .push(action)
            .spacing(theme::MD)
            .align_y(Alignment::Center)
            .height(Length::Fill);
        tappable(
            format!("open {}", game.code.as_str()),
            open,
            button(face)
                .width(Length::Fill)
                .height(Length::Fixed(CARD_HEIGHT))
                .padding(theme::MD)
                .style(theme::row_button),
        )
    }
}
