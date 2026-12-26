//! Which game and branch are on screen, and the catalog they are picked from.

use crate::*;

impl Lightforge {
    /// Rebuild the catalog from whatever manifest is in hand.
    pub(crate) fn refresh_catalog(&mut self) {
        let mut catalog = match &self.manifest {
            Some(manifest) => manifest.catalog(),
            None => Catalog::builtin(),
        };
        match self.config.own_login {
            true => catalog.reconcile(&lightforge_core::standalone::codes()),
            false => catalog.reconcile(&self.known_codes),
        }
        self.catalog = catalog;
    }

    /// Blizzard's games besides World of Warcraft, each once. The manifest has
    /// Hearthstone under two codes, and only a Battle.net install says which
    /// is right ([`Catalog::reconcile`]).
    pub(crate) fn other_games(&self) -> Vec<&CatalogEntry> {
        let tracked = |entry: &CatalogEntry| self.choices.iter().any(|c| c.code == entry.code);
        let mut games: Vec<&CatalogEntry> = Vec::new();
        for entry in self.catalog.hand_offs() {
            match games.iter_mut().find(|known| known.label == entry.label) {
                Some(known) if tracked(entry) => *known = entry,
                Some(_) => {}
                None => games.push(entry),
            }
        }
        games
    }

    /// Every branch of the selected line, configured or not.
    ///
    /// `None` when the line has one branch.
    pub(crate) fn branch_choices(&self) -> Option<(Vec<BranchChoice>, BranchChoice)> {
        let line = self.catalog.line_of(&self.selected.code);
        let choices: Vec<BranchChoice> = self
            .catalog
            .branches(&line)
            .into_iter()
            // The retired beta is not offered. It is only listed while it is
            // the selected branch, so nobody is left on one the picker hides.
            .filter(|entry| {
                entry.code != ProductCode::ClassicBeta || entry.code == self.selected.code
            })
            .map(|entry| BranchChoice {
                configured: self.choices.iter().any(|c| c.code == entry.code),
                branch: entry.branch,
                name: self
                    .families
                    // The UI is English; the install locale is for the game's files.
                    .version_name(entry.code.as_str(), "default")
                    .map(str::to_owned),
                code: entry.code.clone(),
                label: entry.label.clone(),
            })
            .collect();

        if choices.len() < 2 {
            return None;
        }
        let current = choices.iter().find(|c| c.code == self.selected.code)?.clone();
        Some((choices, current))
    }

    /// Switch to `line`, keeping whichever of its branches was last in use.
    ///
    /// Falls back to the line's live build, then to whatever of it *is*
    /// configured: selecting a tile must always land somewhere.
    pub(crate) fn select_line(&mut self, line: &ProductLine) -> Task<Message> {
        let remembered = self.last_branch.get(line).cloned();
        let configured = |code: &ProductCode| self.choices.iter().find(|c| &c.code == code).cloned();

        let choice = remembered
            .as_ref()
            .and_then(configured)
            .or_else(|| configured(&line.head()))
            .or_else(|| {
                self.choices
                    .iter()
                    .find(|c| &self.catalog.line_of(&c.code) == line)
                    .cloned()
            });

        match choice {
            Some(choice) => self.select(choice),
            None => Task::none(),
        }
    }

    /// Switch to one product, remembering it as its line's current branch.
    pub(crate) fn select(&mut self, choice: Choice) -> Task<Message> {
        if choice.code == self.selected.code {
            return Task::none();
        }
        self.last_branch.insert(self.catalog.line_of(&choice.code), choice.code.clone());
        // The art on screen stays until the next game's has been read. Mid-way
        // through an earlier switch, that is still the one from before it.
        let waiting = self.art_fade.take().filter(|fade| fade.began.is_none());
        let from = waiting.map_or_else(|| self.drawn_art().cloned(), |fade| fade.from);
        self.art_fade = Some(ArtFade { from, began: None });
        self.branding = None;
        self.selected = choice.clone();
        match self.seen.get(&choice.code).cloned() {
            Some(seen) => self.show_refreshed(seen),
            None => {
                self.local = Local::default();
                self.remote = None;
                self.bgdl = None;
                self.status = "checking…".to_owned();
            }
        }
        // These are per-product, so they follow the selection instead of
        // carrying Retail's frame cap over to Classic's panel.
        self.load_tweak_inputs();
        self.reset_addon_screen();
        Task::batch([
            self.reload(choice.code),
            self.check_client(),
            // The popular list is per flavor, so it follows the selection for
            // the same reason the installed list does.
            match self.addon_tab == AddonTab::Browse {
                true => self.popular_if_unasked(),
                false => Task::none(),
            },
        ])
    }

    /// The selected game's art, if its page wears any.
    ///
    /// A hand-off does only when the manifest names it itself: the `default`
    /// fallback would dress Hearthstone in Retail's art.
    pub(crate) fn drawn_art(&self) -> Option<&Art> {
        let themed_itself = || {
            let theme = self.manifest.as_ref().and_then(|manifest| manifest.own_theme(&self.selected.code));
            theme.is_some_and(|theme| theme.logo.is_some())
        };
        let managed = self.kind_of(&self.selected.code) == Kind::Managed;
        self.branding.as_ref().filter(|_| managed || themed_itself())
    }

    /// Put `art` on the page, fading from what is there.
    pub(crate) fn show_art(&mut self, art: Option<Art>) {
        let waiting = self.art_fade.take().filter(|fade| fade.began.is_none());
        let from = waiting.map_or_else(|| self.drawn_art().cloned(), |fade| fade.from);
        self.branding = art;
        // Two versions of a game can share their art, and a mark fading into
        // itself dips.
        let same = match (&from, self.drawn_art()) {
            (Some(from), Some(art)) => from.shows(&art.branding),
            (from, art) => from.is_none() && art.is_none(),
        };
        self.art_fade = (!same).then(|| ArtFade { from, began: Some(Instant::now()) });
    }

    pub(crate) fn show_refreshed(&mut self, refreshed: tasks::Refreshed) {
        self.status = match (&refreshed.offline, &refreshed.remote) {
            // Rule 2 of the resolver: offline never blocks a launch, so it is
            // a note, not an error.
            (Some(_), _) => "version service unreachable: offline".to_owned(),
            (None, Some(remote)) => format!("latest {}", remote.versions_name),
            (None, None) => String::new(),
        };
        self.local = refreshed.local;
        self.remote = refreshed.remote;
        self.bgdl = refreshed.bgdl;
    }

    /// Load the popular list, unless a search is already in flight: its reply
    /// no longer matches, so it asks again when it lands.
    pub(crate) fn popular_if_unasked(&mut self) -> Task<Message> {
        match self.searching {
            true => Task::none(),
            false => Task::done(Message::RunSearch),
        }
    }
}
