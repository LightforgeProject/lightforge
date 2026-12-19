//! The bug report card, its screenshot row, and what gets attached.

use crate::*;
use iced::widget::column;

impl Lightforge {
    /// What a bug report in this category carries beyond the base bundle,
    /// scrubbed: the addon list, the queue and drives, or the settings. The
    /// folder and drives are read off the UI thread.
    pub(crate) fn report_attachment(&self, category: report::Category) -> Task<Message> {
        use report::Category;

        let attached = move |text| Message::ReportAttached(category, text);
        match category {
            Category::Addons => {
                Task::perform(tasks::addon_attachment(self.layout.clone(), self.selected.code.clone()), attached)
            }
            Category::Downloader => Task::perform(
                tasks::drive_attachment(self.queue_attachment(), self.config.libraries.clone()),
                attached,
            ),
            Category::Settings => Task::done(attached(lightforge_core::debug::scrub(&self.settings_attachment()))),
            // The base bundle covers it. Battle.net's log names the account,
            // so it stays on the machine.
            Category::Game | Category::BattleNet | Category::Launcher | Category::General => {
                Task::done(attached(String::new()))
            }
        }
    }

    fn queue_attachment(&self) -> String {
        use std::fmt::Write as _;

        let mut out = String::new();
        let _ = writeln!(out, "\n--- downloads ---");
        if self.queue.is_empty() {
            let _ = writeln!(out, "nothing queued");
        }
        for download in &self.queue {
            let stage = match &download.stage {
                Stage::Queued => "queued".to_owned(),
                Stage::Running { .. } => "running".to_owned(),
                Stage::Paused(p) => {
                    format!("paused at {} of {}", size_of(p.downloaded_bytes), size_of(p.total_bytes))
                }
            };
            let planned = download.job.total.map_or("not planned yet".to_owned(), size_of);
            let _ = writeln!(out, "{} ({})  {stage}  job {planned}", download.label, download.code.as_str());
        }
        out
    }

    /// The config as sent: the contact is in the report already, where it
    /// belongs. Env values can be tokens: a flag like `1` or `+fps` helps with
    /// the bug, anything longer or with a path stays here.
    pub(crate) fn settings_attachment(&self) -> String {
        let mut config = self.config.clone();
        config.contact = None;
        let flag = |value: &str| {
            value.len() <= 16 && value.chars().all(|c| c.is_ascii_alphanumeric() || "_.,=:+-".contains(c))
        };
        let tweaks = std::iter::once(&mut config.battle_net_tweaks)
            .chain(config.products.iter_mut().map(|p| &mut p.profile.tweaks));
        for value in tweaks.flat_map(|t| t.env.values_mut()) {
            if !flag(value) {
                *value = "(hidden)".to_owned();
            }
        }
        match config.to_toml() {
            Ok(toml) => format!("\n--- config.toml ---\n{toml}"),
            Err(e) => format!("\n--- config.toml ---\ncould not be rendered: {}\n", chain(&e)),
        }
    }

    /// The bug report and the feedback dialog, one card: they differ in the
    /// prompt and in whether the bundle is shown and sent.
    pub(crate) fn report_card<'a>(&'a self, dialog: &'a ReportDialog) -> Element<'a, Message> {
        let (title, prompt) = match dialog.kind {
            ReportKind::Bug => ("Report a Bug", "What were you doing when this occurred?"),
            ReportKind::Feedback => {
                ("Send Feedback", "What would you like to see improved or changed?")
            }
        };
        // Editable right up until it is on its way: a report that failed, or
        // one the cooldown refused, is one somebody is about to change.
        let writing = !matches!(dialog.stage, ReportStage::Sending | ReportStage::Sent);

        let mut body = column![
            self.picker(
                "report category".to_owned(),
                report::Category::ALL.to_vec(),
                dialog.category,
                "What is it about?",
                Message::ReportCategory,
                Length::Fill,
                theme::BODY,
            ),
            // Five lines, and still fits a laptop. Escape leaves the field,
            // a second closes the card.
            clickable(
                "report note",
                text_editor(&dialog.note)
                    .placeholder(prompt)
                    .on_action(Message::ReportNote)
                    .height(Length::Fixed(theme::BODY * 1.4 * 5.0 + theme::SM * 2.0))
                    .style(theme::editor)
                    .size(theme::BODY)
                    .padding(theme::SM),
            ),
            // Required on a bug, said in the box; feedback can be anonymous.
            clickable(
                "report contact",
                text_input(
                    match dialog.kind {
                        ReportKind::Bug => "Email or Discord name, so I can reach you (required)",
                        ReportKind::Feedback => {
                            "Email or Discord name, so I can reach you (optional)"
                        }
                    },
                    &dialog.contact,
                )
                    .on_input_maybe(writing.then_some(Message::ReportContact))
                    .style(theme::field)
                    .size(theme::BODY)
                    .padding(theme::SM),
            ),
        ]
        .spacing(theme::MD);

        body = match dialog.kind {
            // Shown in full before sending, so the promise can be checked.
            ReportKind::Bug => body
                .push(muted(
                    "This exact diagnostic data will be sent to my private server securely."
                        .to_owned(),
                    theme::LABEL,
                ))
                .push(
                    container(
                        scrollable(mono(dialog.debug.clone()))
                            .direction(scrollable::Direction::Vertical(theme::scrollbar_shape()))
                            .height(Length::Fixed(200.0))
                            .width(Length::Fill),
                    )
                    .padding(theme::SM)
                    .style(theme::row),
                )
                .push(self.shot_row(dialog)),
            ReportKind::Feedback => body.push(muted(
                "This will be sent directly to me securely.".to_owned(),
                theme::LABEL,
            )),
        };

        if let Some((note, color)) = match dialog.stage {
            ReportStage::Sent => Some(("Sent — thank you.".to_owned(), theme::OK)),
            ReportStage::Failed => Some((
                "It could not be sent. Try again, or copy it and send it on Discord \
                 instead — closing this loses it."
                    .to_owned(),
                theme::ERROR,
            )),
            ReportStage::TooSoon => Some((
                "That exact report just went out. Add what changed, or close this.".to_owned(),
                theme::PLAY,
            )),
            _ => None,
        } {
            body = body.push(text(note).size(theme::LABEL).color(color));
        }

        let actions = report_actions(dialog, writing);

        container(column![section(title, body.into()), actions].spacing(theme::LG))
            .width(Length::Fixed(560.0))
            .padding(theme::LG)
            .style(theme::dialog)
            .into()
    }

    /// The screenshot line of the bug report card.
    ///
    /// A button for the desktop's file dialog, through the XDG portal.
    pub(crate) fn shot_row<'a>(&self, dialog: &'a ReportDialog) -> Element<'a, Message> {
        let choose = |label: &'static str| {
            tappable(
                "screenshot",
                Some(Message::ReportShotPick),
                button(text(label).size(theme::LABEL))
                    .padding(theme::tap([theme::XS, theme::SM]))
                    .style(theme::outlined),
            )
        };

        let Some(shot) = &dialog.shot else {
            return row![
                choose("Add a screenshot…"),
                muted("Optional, and it is sent with the report.".to_owned(), theme::LABEL),
            ]
            .spacing(theme::SM)
            .align_y(Alignment::Center)
            .into();
        };

        let (width, height) = shot.size;
        row![
            container(
                image(shot.preview.clone())
                    .height(Length::Fixed(72.0))
                    .content_fit(ContentFit::Contain),
            )
            .padding(theme::XS)
            .style(theme::row),
            column![
                text(shot.name.clone()).size(theme::LABEL),
                muted(format!("{width}×{height}, {}", size_of(shot.bytes.len() as u64)), theme::CAPTION),
            ]
            .spacing(theme::XS)
            .width(Length::Fill),
            choose("Replace…"),
            tappable(
                "remove screenshot",
                Some(Message::ReportShotCleared),
                button(text("Remove").size(theme::LABEL))
                    .padding(theme::tap([theme::XS, theme::SM]))
                    .style(theme::outlined),
            ),
        ]
        .spacing(theme::SM)
        .align_y(Alignment::Center)
        .into()
    }
}

/// Cancel, Send, and Copy once a send has failed; Close once it has arrived.
fn report_actions(dialog: &ReportDialog, writing: bool) -> Element<'_, Message> {
    let choice = |label: &'static str| {
        button(text(label).size(theme::LABEL).width(Length::Fill).center())
            .width(Length::Fixed(150.0))
            .padding(theme::tap([theme::SM, theme::MD]))
    };
    // Once it has arrived there is nothing left to cancel, so the card
    // offers one button that says what it does.
    match dialog.stage {
        ReportStage::Sent => row![
            Space::new().width(Length::Fill),
            tappable(
                "close",
                Some(Message::ReportCancel),
                choice("Close").style(theme::filled(theme::ACCENT)),
            ),
        ],
        _ => row![
            Space::new().width(Length::Fill),
            // Only once there is something to lose; text only.
            match dialog.stage {
                ReportStage::Failed => tappable(
                    "copy report",
                    Some(Message::ReportCopy),
                    choice("Copy report").style(theme::outlined),
                ),
                _ => Element::from(Space::new().width(Length::Shrink)),
            },
            tappable("cancel", Some(Message::ReportCancel), choice("Cancel").style(theme::outlined)),
            tappable(
                "send",
                // A description, a category, and for a bug a contact.
                (writing && dialog.stage != ReportStage::TooSoon && dialog.can_send())
                    .then_some(Message::ReportSend),
                choice(match dialog.stage {
                    ReportStage::Sending => "Sending…",
                    ReportStage::Failed => "Try again",
                    ReportStage::TooSoon => "Just sent",
                    _ => match dialog.kind {
                        ReportKind::Bug => "Send Bug Report",
                        ReportKind::Feedback => "Send Feedback",
                    },
                })
                .style(theme::filled(theme::ACCENT)),
            ),
        ],
    }
    .spacing(theme::SM)
    .align_y(Alignment::Center)
    .into()
}
