use super::servers_open;

#[test]
fn the_servers_caption_is_built_from_blizzards_date() {
    assert_eq!(servers_open("Available October 19, 2026"), "Servers will be available on October 19");
    // Anything else is Blizzard's words, untouched.
    assert_eq!(servers_open("Coming soon"), "Coming soon");
}

use super::*;

/// The app on a throwaway config, queue and Blizzard root, set up as a
/// user's would be. Never the real ones: `startup_tasks` saves the config
/// when it finds a drive, and the queue is written after every message.
/// Keep the folder alive as long as the app.
pub(crate) fn test_app() -> (Lightforge, tempfile::TempDir) {
    let scratch = tempfile::tempdir().unwrap();
    let dirs = AppDirs::with_dirs(
        scratch.path().join("config"),
        scratch.path().join("cache"),
        scratch.path().join("data"),
    );
    let config = Config {
        blizzard_root: Some(scratch.path().join("Blizzard")),
        setup_complete: true,
        ..Config::with_default_products()
    };
    config.save(&dirs.config_file()).unwrap();
    let mut app = Lightforge::load_state(Some(dirs));
    let _ = app.startup_tasks();
    (app, scratch)
}

fn chord(text: &str, modifiers: iced::keyboard::Modifiers) -> bool {
    hints_chord(&iced::keyboard::Key::Character(text.into()), modifiers)
}

#[test]
fn a_date_column_is_a_day_and_a_month_or_the_string_itself() {
    // What the proxy sends, straight from CurseForge.
    assert_eq!(short_day("2026-10-04T20:10:34.237Z"), "4 Oct");
    // What our own ledger stamps.
    assert_eq!(short_day("2026-01-09"), "9 Jan");
    assert_eq!(short_day("2026-12-31"), "31 Dec");
    // A shape we do not know shows as itself. A column that silently
    // blanks is a column that looks broken, and the raw value at least
    // says what the provider sent.
    assert_eq!(short_day("whenever"), "whenever");
    assert_eq!(short_day("2026-13-01"), "2026-13-01", "no such month");
}

#[test]
fn a_curseforge_file_name_shows_as_its_version() {
    // CurseForge file names for Forever, 2026-10-28.
    assert_eq!(release_version("BigWigs-v427.8.zip", "BigWigs"), "v427.8");
    assert_eq!(release_version("EllesmereUI-v9.6.9.zip", "EllesmereUI"), "v9.6.9");
    assert_eq!(release_version("NaowhForever-1.1.48.zip", "Naowh Forever"), "1.1.48");
    assert_eq!(release_version("2.4.1", "Details"), "2.4.1", "already a version");
}

#[test]
fn the_handoff_button_only_promises_what_is_known() {
    let (mut app, _scratch) = test_app();
    let hearthstone = ProductCode::Custom("hs_beta".into());
    app.selected = Choice { code: hearthstone.clone(), label: "Hearthstone".to_owned() };
    assert_eq!(app.handoff_act(), HandoffAct::Install);

    app.installed_versions.insert("hs_beta".to_owned(), "33.2.0".to_owned());
    assert_eq!(app.handoff_act(), HandoffAct::Play);

    app.latest_build = Some((hearthstone, "33.4.0".to_owned()));
    assert_eq!(app.handoff_act(), HandoffAct::Update, "Agent records an older build than the CDN's");

    // No family means no tile can be named, installed or not: the client
    // resolves an unknown one to Warcraft III, so neither Play nor
    // Install would be true.
    app.selected = Choice { code: ProductCode::Custom("zz_unknown".into()), label: "Unknown".to_owned() };
    assert_eq!(app.handoff_act(), HandoffAct::OpenClient);
    app.installed_versions.insert("zz_unknown".to_owned(), "1.0".to_owned());
    assert_eq!(app.handoff_act(), HandoffAct::OpenClient);
}

#[test]
fn a_handoff_act_draws_and_does_what_it_says() {
    // Label, colour and message agree, which is the reason for the type.
    assert_eq!(HandoffAct::Play.label(), "Play via Battle.net");
    assert_eq!(HandoffAct::Install.label(), "Install via Battle.net");
    assert_eq!(HandoffAct::OpenClient.label(), "Open Battle.net");
    assert_eq!(HandoffAct::Play.colour(), Some(theme::ACCENT));
    assert_eq!(
        HandoffAct::Install.colour(),
        Some(theme::PAUSE),
        "blue is reserved for a game that can actually be played"
    );
    assert_eq!(
        HandoffAct::OpenClient.colour(),
        None,
        "opening the client is not an act on this game, so it draws outlined"
    );
    assert!(matches!(HandoffAct::Install.message(), Message::InstallViaBattleNet));
}

#[test]
fn a_download_count_is_short_without_lying() {
    assert_eq!(downloads_of(0), "0");
    assert_eq!(downloads_of(847), "847", "small counts stay exact");
    assert_eq!(downloads_of(999), "999");
    assert_eq!(downloads_of(1_000), "1K", "a whole value drops the decimal");
    assert_eq!(downloads_of(24_138), "24.1K");
    assert_eq!(downloads_of(98_400_000), "98.4M");
    assert_eq!(downloads_of(142_000_000), "142M", "no decimal past a hundred");
    assert_eq!(downloads_of(300_000_000), "300M");
    assert_eq!(downloads_of(1_500_000_000), "1.5B");
    // Rounding up a magnitude must not leave a ".0" behind.
    assert_eq!(downloads_of(99_950_000), "100M");
    assert_eq!(downloads_of(999_999_999), "1B", "promoted, not four digits");
    assert_eq!(downloads_of(999_499_999), "999M", "and not promoted early");
    assert_eq!(downloads_of(999_499), "999K");
    assert_eq!(downloads_of(999_500), "1M");
}

#[test]
fn the_hints_need_all_three_modifiers() {
    use iced::keyboard::Modifiers;
    let all = Modifiers::CTRL | Modifiers::ALT | Modifiers::SHIFT;
    assert!(chord("h", all));
    assert!(!chord("h", Modifiers::CTRL | Modifiers::SHIFT), "Ctrl+Shift+H is a near miss");
    assert!(!chord("h", Modifiers::CTRL), "and plain Ctrl+H is someone else's shortcut");
    assert!(!chord("h", Modifiers::default()), "typing an h is just typing");
    assert!(!chord("g", all), "another letter is not the chord");
}

/// A band wide enough for `tiles` tiles 54pt wide and their gaps.
fn room_for(tiles: usize) -> f32 {
    54.0 * tiles as f32 + theme::SM * tiles.saturating_sub(1) as f32
}

#[test]
fn a_band_with_room_to_spare_hides_nothing() {
    let widths = [54.0; 3];
    let (shown, hidden) = divide_strip(&widths, 0, room_for(3));
    assert_eq!(shown, vec![0, 1, 2]);
    assert!(hidden.is_empty(), "nothing overflows when everything fits");
}

#[test]
fn the_overflow_button_is_paid_for_out_of_the_band() {
    // Room for four tiles exactly, five to place: the fifth does not fit,
    // and making space for the button costs a fourth tile as well.
    let widths = [54.0; 5];
    let (shown, hidden) = divide_strip(&widths, 0, room_for(4));
    assert_eq!(shown, vec![0, 1, 2]);
    assert_eq!(hidden, vec![3, 4]);
}

#[test]
fn the_selected_game_is_never_the_one_that_disappears() {
    let widths = [54.0; 5];
    let (shown, hidden) = divide_strip(&widths, 4, room_for(4));
    assert!(shown.contains(&4), "the game on screen stays in the band");
    assert_eq!(shown.last(), Some(&4), "it takes the place nearest the menu");
    assert!(!hidden.contains(&4));
    assert_eq!(hidden, vec![2, 3], "the tiles it displaced are the ones behind the menu");
}

#[test]
fn a_band_with_almost_no_room_still_shows_the_selected_game() {
    let widths = [54.0; 4];
    let (shown, hidden) = divide_strip(&widths, 2, 10.0);
    assert_eq!(shown, vec![2], "something is always lit");
    assert_eq!(hidden, vec![0, 1, 3]);
}

#[test]
fn a_tile_too_wide_for_the_room_left_hides_it_and_those_after_it() {
    let widths = [54.0, 200.0, 54.0];
    let (shown, hidden) = divide_strip(&widths, 0, room_for(4));
    assert_eq!(shown, vec![0], "the wide tile does not fit beside the first");
    assert_eq!(hidden, vec![1, 2]);
}

#[test]
fn a_tile_without_art_is_as_wide_as_its_name() {
    let (mut app, _scratch) = test_app();
    let line = ProductLine::ClassicEra;
    let named = app.tile_width(&line);
    app.icons.insert(ProductCode::ClassicEra, tasks::Mark { path: "era.png".into(), handle: gear_icon() });
    let icon = app.tile_width(&line);
    assert_eq!(icon, theme::tile() + theme::SM * 2.0);
    assert!(named > icon, "\"{}\" needs more than an icon's width", app.name_of(&line));
}

fn planned(remaining: u64, stored: u64) -> TransferState {
    TransferState {
        remaining: Some(remaining),
        progress: lightforge_core::tact::download::Progress {
            bytes_stored: stored,
            ..Default::default()
        },
        ..TransferState::default()
    }
}

#[test]
fn an_update_measures_what_it_fetches_not_the_install() {
    // The symptom this guards: a 10 GiB update to a 90 GiB install opened
    // at "80 of 90 GiB", counting the untouched install as progress.
    let gib = 1024u64 * 1024 * 1024;
    let job = Job { total: Some(10 * gib), reached: 0 };

    let start = job_progress(job, &planned(10 * gib, 0), 0);
    assert_eq!((start.downloaded_bytes, start.total_bytes), (0, 10 * gib));

    let later = job_progress(job, &planned(10 * gib, 4 * gib), 0);
    assert_eq!(later.downloaded_bytes, 4 * gib);
}

#[test]
fn a_resumed_run_continues_its_job_rather_than_restarting() {
    // Pause 3 GiB into a 10 GiB job: the next run plans only the 7 GiB
    // still missing, and the bar must carry on from 3, not from 0.
    let gib = 1024u64 * 1024 * 1024;
    let paused = Download {
        code: ProductCode::Retail,
        label: String::new(),
        stage: Stage::Paused(state::Progress {
            downloaded_bytes: 3 * gib,
            total_bytes: 10 * gib,
            bytes_per_second: 0,
        }),
        sample: TransferState::default(),
        rate: Rate::default(),
        job: Job { total: Some(10 * gib), reached: 0 },
        pre_download: false,
    };
    let job = paused.resumed();

    // Still planning: hold where the pause left it.
    let planning = job_progress(job, &TransferState::default(), 0);
    assert_eq!((planning.downloaded_bytes, planning.total_bytes), (3 * gib, 10 * gib));

    // Planned: a run byte moves the job readout by one byte.
    let running = job_progress(job, &planned(7 * gib, gib), 0);
    assert_eq!((running.downloaded_bytes, running.total_bytes), (4 * gib, 10 * gib));
}

#[test]
fn progress_stays_run_relative_until_the_plan_is_known() {
    let sample = TransferState {
        progress: lightforge_core::tact::download::Progress {
            bytes_stored: 500,
            bytes_total: 1000,
            ..Default::default()
        },
        ..TransferState::default()
    };
    let p = job_progress(Job::default(), &sample, 0);
    assert_eq!((p.downloaded_bytes, p.total_bytes), (500, 1000));
}

/// Scrolled to the end, the index followed whichever section reached
/// the top last, Storage, with Setup and About on screen below it.
#[test]
fn the_index_follows_the_page_to_its_last_section() {
    let at = |y: f32, h: f32| iced::Rectangle { x: 0.0, y, width: 800.0, height: h };
    let layout = SettingsLayout {
        top: 0.0,
        sections: vec![
            (SettingsTab::General, at(0.0, 600.0)),
            (SettingsTab::Storage, at(600.0, 900.0)),
            (SettingsTab::Setup, at(1500.0, 300.0)),
            (SettingsTab::About, at(1800.0, 100.0)),
        ],
    };
    // 1900 tall, 700 shown: the page ends at 1200.
    let read = |y| layout.reading_at(y, 700.0, 1900.0, SettingsTab::General);
    assert_eq!(read(0.0), Some(SettingsTab::General));
    assert_eq!(read(650.0), Some(SettingsTab::Storage));
    assert_eq!(read(1200.0), Some(SettingsTab::About), "the bottom marks the last section");
    // On the way there Setup has its turn.
    assert!((1000..1200).any(|y| read(y as f32) == Some(SettingsTab::Setup)));
    // A click on Setup lands at the bottom and keeps its mark.
    assert_eq!(layout.reading_at(1200.0, 700.0, 1900.0, SettingsTab::Setup), Some(SettingsTab::Setup));
}

/// A game installed before Lightforge reached Battle.net's registry only
/// once the client had run, and the tile kept saying Install until a
/// restart. The watch re-reads on a changed timestamp, and stands down
/// once the client it saw has gone.
#[test]
fn the_registry_is_read_again_when_battle_net_changes_it() {
    let (mut app, _scratch) = test_app();
    assert!(app.registry_watch.is_some(), "watched from the start");
    let t0 = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1);
    let t1 = t0 + Duration::from_secs(5);

    let _ = app.update(Message::RegistryPolled(Some(t0), Some(true)));
    assert_eq!(app.registry_watch.as_ref().unwrap().stamp, Some(t0));
    assert!(app.registry_watch.as_ref().unwrap().seen_client);

    // Battle.net wrote the file: the stamp moves, the watch keeps going.
    let _ = app.update(Message::RegistryPolled(Some(t1), None));
    assert_eq!(app.registry_watch.as_ref().unwrap().stamp, Some(t1));

    // The client it saw has closed: nothing left to watch for.
    let _ = app.update(Message::RegistryPolled(Some(t1), Some(false)));
    assert!(app.registry_watch.is_none());

    // A client not up *yet* is not a reason to stop: Wine takes seconds.
    app.registry_watch = Some(RegistryWatch::new());
    let _ = app.update(Message::RegistryPolled(None, Some(false)));
    assert!(app.registry_watch.is_some());
}

/// A game whose drive is away is held, whatever the last refresh thought
/// of it, and held in a way that cannot turn into a download. Resolving
/// a missing drive by re-fetching 150 GB onto the system disk is the one
/// outcome this whole mechanism exists to prevent.
#[test]
fn a_game_on_an_absent_drive_is_held_rather_than_played_or_downloaded() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    let code = app.selected.code.clone();

    // An install that is complete and current, so core would say Play.
    app.local = Local {
        build_key: Some("abc".to_owned()),
        version: Some("11.2.7.65000".to_owned()),
        executable: Some(PathBuf::from("/nowhere/Wow.exe")),
        store_files: 12,
        standalone: false,
        staged: None,
        portal: None,
    };
    assert!(matches!(app.action(), ActionState::Play));

    // The same product, on a library that was set up once and is not here.
    let mut away =
        library::Library::on_partition(std::path::Path::new("/nowhere"), "nvme2", None);
    away.claimed = true;
    let id = away.id.clone();
    app.config.libraries = vec![away];
    if let Some(product) = app.config.product_mut(&code) {
        product.profile.library = Some(id);
    }
    app.check_drives();

    match app.action() {
        ActionState::Offline { drive } => assert_eq!(drive, "nvme2"),
        other => panic!("expected the drive to hold the game, got {other:?}"),
    }
    // And the download path refuses on its own, because the queue is
    // restored and resumed without anyone pressing the button.
    let _ = app.enqueue();
    assert!(app.queue.is_empty(), "a download was queued onto a drive that is not there");
    assert_eq!(app.error.as_ref().map(|e| e.message.as_str()), Some("nvme2 is not mounted"));
}

/// Dragging a tile moves its whole line, branches and all, and only in
/// the direction the cursor is heading; a press and release without
/// travel is still a click.
#[test]
fn dragging_a_tile_reorders_the_band() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();

    let retail = Choice { code: ProductCode::Retail, label: "Retail".to_owned() };
    app.choices = vec![
        retail.clone(),
        Choice { code: ProductCode::Ptr, label: "PTR".to_owned() },
        Choice { code: ProductCode::ClassicEra, label: "Classic Era".to_owned() },
        Choice { code: ProductCode::EraPtr, label: "Era PTR".to_owned() },
        Choice { code: ProductCode::Classic, label: "Classic".to_owned() },
    ];
    app.config.products = app
        .choices
        .iter()
        .map(|c| Product::new(c.code.clone(), c.label.clone()))
        .collect();
    app.selected = retail;

    let classic = app.catalog.line_of(&ProductCode::Classic);
    let era = app.catalog.line_of(&ProductCode::ClassicEra);
    let retail_line = app.catalog.line_of(&ProductCode::Retail);

    // Held over Classic, nudged inside the slop, then dragged left over
    // Era (heading right: no move) and on over Retail (heading left).
    let _ = app.update(Message::TileEntered(classic.clone()));
    let _ = app.update(Message::TileGrabbed(classic.clone()));
    let _ = app.update(Message::TileDragged(300.0));
    let _ = app.update(Message::TileDragged(297.0));
    assert!(!app.tile_drag.as_ref().unwrap().moving, "a twitch started a drag");
    let _ = app.update(Message::TileEntered(era.clone()));
    let _ = app.update(Message::TileDragged(305.0));
    assert_eq!(app.lines().last(), Some(&classic), "moved against the direction of travel");
    let _ = app.update(Message::TileDragged(250.0));
    let _ = app.update(Message::TileEntered(retail_line.clone()));
    let _ = app.update(Message::TileDragged(200.0));
    let _ = app.update(Message::TileDropped);

    let order: Vec<&ProductCode> = app.config.products.iter().map(|p| &p.code).collect();
    assert_eq!(order, vec![
        &ProductCode::Classic,
        &ProductCode::Retail,
        &ProductCode::Ptr,
        &ProductCode::ClassicEra,
        &ProductCode::EraPtr,
    ]);
    assert_eq!(app.lines(), vec![classic.clone(), retail_line, era.clone()]);
    assert!(app.tile_drag.is_none());

    // A click: press and release on Era with no travel selects it.
    let _ = app.update(Message::TileEntered(era.clone()));
    let _ = app.update(Message::TileGrabbed(era.clone()));
    let _ = app.update(Message::TileDropped);
    assert_eq!(app.catalog.line_of(&app.selected.code), era);
}

/// The mouse moving takes the ring away, and the next key brings it back
/// where it was, not to the start of the page: Steam's keyboard
/// moves the pointer as it closes, and the ring went to the logo.
#[test]
fn the_ring_comes_back_where_the_mouse_took_it() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.splash = None;
    let at = |x, y| iced::Rectangle { x, y, width: 80.0, height: 30.0 };
    let key = |name: &str| focus::Target::Key(name.to_owned());
    focus::reset();
    focus::put(focus::Target::AppMenu, at(10.0, 10.0), focus::Press::Send(Message::MenuClick), 0);
    focus::put(key("frame cap"), at(400.0, 600.0), focus::Press::Click, 0);
    app.focus = Some(key("frame cap"));

    let _ = app.update(Message::FocusHidden);
    assert_eq!(app.focus, None);
    let _ = app.update(Message::FocusStep(focus::Step::Down));
    assert_eq!(app.focus, Some(key("frame cap")));

    // Gone from the page by then: the start of the page, as before.
    let _ = app.update(Message::FocusHidden);
    focus::reset();
    focus::put(focus::Target::AppMenu, at(10.0, 10.0), focus::Press::Send(Message::MenuClick), 0);
    let _ = app.update(Message::FocusStep(focus::Step::Down));
    assert_eq!(app.focus, Some(focus::Target::AppMenu));
}

/// Buttons that are gone once pressed. Install inside the addon details:
/// the ring moves on inside the dialog, and closing the dialog still takes
/// it back to the Details button that opened it. Keep on an addon row:
/// the ring lands on the Remove beside it, not at the top of the page.
#[test]
fn a_button_gone_once_pressed_leaves_the_ring_nearby() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.splash = None;
    let at = |x, y| iced::Rectangle { x, y, width: 80.0, height: 30.0 };
    let key = |name: &str| focus::Target::Key(name.to_owned());
    let send = || focus::Press::Send(Message::MenuClick);
    let settle = |app: &mut Lightforge| {
        app.focus_entering = FOCUS_ENTER_FRAMES;
        let _ = app.update(Message::FocusSettle);
    };

    // The dialog opens over the page; the ring goes into it.
    focus::reset();
    focus::put(focus::Target::AppMenu, at(10.0, 10.0), send(), 0);
    focus::put(key("details"), at(600.0, 300.0), send(), 0);
    focus::put(key("install"), at(500.0, 500.0), send(), 1);
    focus::put(key("close"), at(600.0, 500.0), send(), 1);
    app.focus = Some(key("details"));
    settle(&mut app);
    assert_eq!(app.focus, Some(key("install")));

    // Install pressed and gone: on to Close, still in the dialog.
    focus::reset();
    focus::put(focus::Target::AppMenu, at(10.0, 10.0), send(), 0);
    focus::put(key("details"), at(600.0, 300.0), send(), 0);
    focus::put(key("close"), at(600.0, 500.0), send(), 1);
    settle(&mut app);
    assert_eq!(app.focus, Some(key("close")));

    // The dialog closed: back on Details.
    focus::reset();
    focus::put(focus::Target::AppMenu, at(10.0, 10.0), send(), 0);
    focus::put(key("details"), at(600.0, 300.0), send(), 0);
    settle(&mut app);
    assert_eq!(app.focus, Some(key("details")));
    // Keep pressed on a row, and gone with the question: the ring lands
    // on the Remove that comes back beside it, not at the top of the page.
    app.focus_return = None;
    focus::reset();
    focus::put(focus::Target::AppMenu, at(10.0, 10.0), send(), 0);
    focus::put(key("delete"), at(600.0, 400.0), send(), 0);
    focus::put(key("keep"), at(690.0, 400.0), send(), 0);
    app.focus = Some(key("keep"));
    let _ = app.update(Message::FocusPress);
    focus::reset();
    focus::put(focus::Target::AppMenu, at(10.0, 10.0), send(), 0);
    focus::put(key("remove"), at(600.0, 400.0), send(), 0);
    settle(&mut app);
    assert_eq!(app.focus, Some(key("remove")));
}

#[test]
fn right_from_the_settings_index_goes_in_and_left_comes_back_out() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.splash = None;
    app.wizard = None;
    app.screen = Screen::Settings;
    let at = |x, y| iced::Rectangle { x, y, width: 80.0, height: 30.0 };
    let send = || focus::Press::Send(Message::MenuClick);
    let tab = focus::Target::SettingsTab(SettingsTab::ALL[0]);
    let switch = focus::Target::Key("switch".to_owned());

    focus::reset();
    focus::put(tab.clone(), at(20.0, 100.0), focus::Press::Send(Message::SettingsTab(SettingsTab::ALL[0])), 0);
    focus::put_in(SETTINGS_PAGE, switch.clone(), at(400.0, 100.0), send());
    app.focus = Some(tab.clone());

    // Right is A here: into the section, once it has been drawn.
    let _ = app.update(Message::FocusStep(focus::Step::Right));
    app.focus_entering = FOCUS_ENTER_FRAMES;
    let _ = app.update(Message::FocusSettle);
    assert_eq!(app.focus, Some(switch));

    // Nothing further left inside the section: back onto its entry, as B.
    let _ = app.update(Message::FocusStep(focus::Step::Left));
    assert_eq!(app.focus, Some(tab));
}

/// The Deck's controls arrive as keys: the D-pad as arrows, A as Enter,
/// B as Escape. They have to reach a game and back out of a dialog with
/// no mouse at all.
#[test]
fn the_keyboard_alone_picks_a_game_and_closes_the_release_notes() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    app.wizard = None;
    app.splash = None;
    app.update_notice = None;
    app.screen = Screen::Dashboard;

    let retail = Choice { code: ProductCode::Retail, label: "Retail".to_owned() };
    app.choices = vec![
        retail.clone(),
        Choice { code: ProductCode::ClassicEra, label: "Classic Era".to_owned() },
    ];
    app.config.products = app
        .choices
        .iter()
        .map(|c| Product::new(c.code.clone(), c.label.clone()))
        .collect();
    app.selected = retail;
    let retail_line = app.catalog.line_of(&ProductCode::Retail);
    let era = app.catalog.line_of(&ProductCode::ClassicEra);

    // What a frame would have recorded: where each control was drawn,
    // and in which layer.
    let at = |x: f32, y: f32| iced::Rectangle { x, y, width: 56.0, height: 40.0 };
    let send = focus::Press::Send;
    let page = || {
        focus::reset();
        focus::put(focus::Target::AppMenu, at(40.0, 10.0), send(Message::ToggleAppMenu), 0);
        focus::put(
            focus::Target::Tile(retail_line.clone()),
            at(110.0, 60.0),
            send(Message::LineSelected(retail_line.clone())),
            0,
        );
        focus::put(focus::Target::Tile(era.clone()), at(180.0, 60.0), send(Message::LineSelected(era.clone())), 0);
        focus::put(focus::Target::Primary, at(980.0, 660.0), send(Message::Primary), 0);
    };

    // Release notes up, over the page: the first key lands on Got it,
    // the page beneath is out of reach, and B closes them.
    page();
    focus::put(focus::Target::NotesDismiss, at(700.0, 500.0), send(Message::DismissPatchNotes), 1);
    app.patch_notes = Some(PatchNotes {
        release: lightforge_core::releases::Release { version: "9.9.9".to_owned(), intro: None, notes: vec![] },
        mute: false,
    });
    let _ = app.update(Message::FocusStep(focus::Step::Down));
    assert_eq!(app.focus, Some(focus::Target::NotesDismiss));
    let _ = app.update(Message::FocusStep(focus::Step::Up));
    assert_eq!(app.focus, Some(focus::Target::NotesDismiss), "the ring left the dialog");
    let _ = app.update(Message::FocusBack);
    assert!(app.patch_notes.is_none(), "Escape left the notes up");

    // Gone with the dialog, the ring lands on PLAY once the page is drawn.
    page();
    let _ = app.update(Message::FocusSettle);
    assert_eq!(app.focus, Some(focus::Target::Primary));

    // Up from the first game is the wordmark above it.
    app.focus = Some(focus::Target::Tile(retail_line.clone()));
    let _ = app.update(Message::FocusStep(focus::Step::Up));
    assert_eq!(app.focus, Some(focus::Target::AppMenu));

    // Enter on the wordmark opens its menu, the ring moves into it once
    // it is drawn, and Escape brings it back to the wordmark.
    let _ = app.update(Message::FocusPress);
    assert!(app.app_menu_open);
    focus::put(focus::Target::Menu("Settings"), at(40.0, 50.0), send(Message::Show(Screen::Settings)), 1);
    let _ = app.update(Message::FocusSettle);
    assert_eq!(app.focus, Some(focus::Target::Menu("Settings")));
    let _ = app.update(Message::FocusBack);
    assert!(!app.app_menu_open);
    page();
    let _ = app.update(Message::FocusSettle);
    assert_eq!(app.focus, Some(focus::Target::AppMenu));

    app.focus = Some(focus::Target::Tile(retail_line));
    let _ = app.update(Message::FocusStep(focus::Step::Right));
    let _ = app.update(Message::FocusPress);
    assert_eq!(app.catalog.line_of(&app.selected.code), era);

    // The mouse moving takes the ring away.
    let _ = app.update(Message::FocusHidden);
    assert!(app.focus.is_none());
}

/// A tile is a line. Removing Classic Era with its PTR tracked used to
/// leave the PTR behind, so the game stayed in the band under a branch
/// name, the bug Gabriel reported as "it will still be here but only the
/// ptr".
#[test]
fn removing_a_game_takes_its_ptr_and_beta_with_it() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();

    let keep = Choice { code: ProductCode::Retail, label: "Retail".to_owned() };
    app.choices = vec![
        keep.clone(),
        Choice { code: ProductCode::ClassicEra, label: "Classic Era".to_owned() },
        Choice { code: ProductCode::EraPtr, label: "Era PTR".to_owned() },
    ];
    app.config.products = app
        .choices
        .iter()
        .map(|c| Product::new(c.code.clone(), c.label.clone()))
        .collect();
    app.selected = keep;
    app.error = None;

    let _ = app.update(Message::RemoveProduct(ProductCode::ClassicEra));

    let left: Vec<&ProductCode> = app.choices.iter().map(|c| &c.code).collect();
    assert_eq!(left, vec![&ProductCode::Retail], "the PTR stayed behind");
    assert!(
        app.config.products.iter().all(|p| p.code == ProductCode::Retail),
        "the config still tracks a branch of the removed line",
    );
    // Only the save complains, and only because this harness has no
    // config directory, the removal itself was not refused.
    assert_ne!(app.error.as_ref().map(|e| e.message.as_str()), Some("that is the only game left: add another first"));
}

/// The header cannot be emptied, and a line is now the unit, so the last
/// *line* is held even when it has branches that would keep `choices`
/// from going to zero.
#[test]
fn the_last_line_cannot_be_removed_even_with_its_branches_tracked() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();

    app.choices = vec![
        Choice { code: ProductCode::ClassicEra, label: "Classic Era".to_owned() },
        Choice { code: ProductCode::EraPtr, label: "Era PTR".to_owned() },
    ];
    app.config.products = app
        .choices
        .iter()
        .map(|c| Product::new(c.code.clone(), c.label.clone()))
        .collect();
    app.selected = app.choices[0].clone();
    app.error = None;

    let _ = app.update(Message::RemoveProduct(ProductCode::ClassicEra));

    assert_eq!(app.choices.len(), 2, "the only line was removed");
    assert_eq!(app.error.as_ref().map(|e| e.message.as_str()), Some("that is the only game left: add another first"));
}

/// A game opened from Add a game is shown, not tracked, and survives the
/// band being rebuilt; the first action on it puts it in the band.
#[test]
fn a_game_opened_from_add_a_game_joins_the_band_only_when_acted_on() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();

    let retail = Choice { code: ProductCode::Retail, label: "Retail".to_owned() };
    app.choices = vec![retail.clone()];
    app.config.products = vec![Product::new(ProductCode::Retail, "Retail")];
    app.selected = retail;

    let _ = app.update(Message::OpenProduct(ProductCode::ClassicEra));
    assert_eq!(app.selected.code, ProductCode::ClassicEra);
    assert_eq!(app.choices.len(), 1, "looking at a game added it to the band");
    assert!(app.config.product(&ProductCode::ClassicEra).is_none());

    // Adoption and the wizard rebuild the band; the page stays put.
    app.sync_choices();
    assert_eq!(app.selected.code, ProductCode::ClassicEra, "the preview was dropped");

    app.track_selected();
    assert!(app.choices.iter().any(|c| c.code == ProductCode::ClassicEra));
    assert!(app.config.product(&ProductCode::ClassicEra).is_some());
    app.track_selected();
    assert_eq!(app.choices.len(), 2, "tracked twice");
}

/// Remove from a tile's menu takes the line out of the band and closes
/// the menu; on the last tile it is held.
#[test]
fn a_tiles_menu_removes_its_line_and_closes() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();

    let retail = Choice { code: ProductCode::Retail, label: "Retail".to_owned() };
    app.choices = vec![
        retail.clone(),
        Choice { code: ProductCode::ClassicEra, label: "Classic Era".to_owned() },
    ];
    app.config.products = app
        .choices
        .iter()
        .map(|c| Product::new(c.code.clone(), c.label.clone()))
        .collect();
    app.selected = retail;

    let _ = app.update(Message::TileMenu(ProductLine::ClassicEra));
    assert_eq!(app.tile_menu, Some(ProductLine::ClassicEra));
    assert!(app.panel_open());
    // A second right-click on the same tile closes it again.
    let _ = app.update(Message::TileMenu(ProductLine::ClassicEra));
    assert!(app.tile_menu.is_none());

    let _ = app.update(Message::TileMenu(ProductLine::ClassicEra));
    let _ = app.update(Message::RemoveProduct(ProductLine::ClassicEra.head()));
    assert_eq!(app.choices.len(), 1);
    assert!(app.tile_menu.is_none(), "the menu outlived its tile");
}

/// A bug report goes nowhere without a category and a way back; feedback
/// only needs the category.
#[test]
fn a_bug_report_needs_a_category_and_a_contact() {
    let dialog = |kind, category, contact: &str| ReportDialog {
        kind,
        note: iced::widget::text_editor::Content::with_text("it broke"),
        category,
        contact: contact.to_owned(),
        tags: Vec::new(),
        shot: None,
        base: String::new(),
        debug: String::new(),
        history: Vec::new(),
        stage: ReportStage::Writing,
    };
    let addons = Some(report::Category::Addons);
    assert!(!dialog(ReportKind::Bug, None, "me@example.org").can_send());
    assert!(!dialog(ReportKind::Bug, addons, "  ").can_send());
    assert!(dialog(ReportKind::Bug, addons, "someone#1234").can_send());
    assert!(dialog(ReportKind::Feedback, addons, "").can_send());
    assert!(!dialog(ReportKind::Feedback, None, "").can_send());
}

/// The popup opens once per version and then not again, and every way of
/// saying "not now" is honoured. Each `return` in `open_patch_notes` is a
/// case that should see nothing.
#[test]
fn the_release_notes_open_once_after_an_update_and_never_uninvited() {
    let version = env!("CARGO_PKG_VERSION");
    let fresh = || {
        let (mut app, _scratch) = test_app();
        app.dirs = None;
        app.queue.clear();
        app.config.setup_complete = true;
        app.config.patch_notes_muted = false;
        app.config.patch_notes_seen = Some("0.0.1".to_owned());
        app
    };

    // Updated from an older version: this is the one start that shows them.
    let mut app = fresh();
    app.open_patch_notes();
    assert_eq!(
        app.patch_notes.as_ref().map(|n| n.release.version.clone()),
        Some(version.to_owned()),
    );

    // Dismissed, and the version recorded, so a second start is quiet.
    let _ = app.update(Message::DismissPatchNotes);
    assert!(app.patch_notes.is_none());
    assert_eq!(app.config.patch_notes_seen.as_deref(), Some(version));
    assert!(!app.config.patch_notes_muted, "closing it is not muting it");
    app.open_patch_notes();
    assert!(app.patch_notes.is_none(), "shown twice for one version");

    // The checkbox means every future release, not just this one.
    let mut app = fresh();
    app.open_patch_notes();
    let _ = app.update(Message::MutePatchNotes(true));
    let _ = app.update(Message::DismissPatchNotes);
    assert!(app.config.patch_notes_muted);
    app.config.patch_notes_seen = Some("0.0.1".to_owned());
    app.open_patch_notes();
    assert!(app.patch_notes.is_none(), "muted and still opened");

    // A machine still in the wizard has a first run to get through, and
    // notes about a build nothing has been done with yet say nothing.
    let mut app = fresh();
    app.config.setup_complete = false;
    app.open_patch_notes();
    assert!(app.patch_notes.is_none());
}

#[test]
fn a_failed_download_of_another_game_still_says_so() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    let other = match app.selected.code {
        ProductCode::Retail => ProductCode::ClassicEra,
        _ => ProductCode::Retail,
    };
    app.queue.push(Download {
        code: other.clone(),
        label: String::new(),
        stage: Stage::Running { rx: tokio::sync::watch::channel(TransferState::default()).1, cancel: Cancel::new() },
        sample: TransferState::default(),
        rate: Rate::default(),
        job: Job::default(),
        pre_download: false,
    });

    let _ = app.update(Message::Downloaded(other.clone(), Err("connection reset".into())));

    let shown = &app.error.as_ref().expect("the failure is shown").message;
    assert_eq!(*shown, format!("{}: connection reset", app.label_of(&other)));
    assert!(app.queue.is_empty());
}

#[test]
fn a_resume_during_the_wind_down_is_not_swallowed() {
    let (mut app, _scratch) = test_app();
    // Nothing read from or written to the real queue file.
    app.dirs = None;
    app.queue.clear();
    let code = app.selected.code.clone();
    // Paused, then resumed before the paused run reported back: the entry
    // is already a fresh, queued one and the line is still winding down.
    app.queue.push(Download {
        code: code.clone(),
        label: String::new(),
        stage: Stage::Queued,
        sample: TransferState::default(),
        rate: Rate::default(),
        job: Job::default(),
        pre_download: false,
    });
    app.winding_down = Some(code.clone());

    let stopped = Complete { cancelled: true, ..incomplete() };
    let _ = app.update(Message::Downloaded(code, Ok(Box::new(stopped))));

    assert!(app.winding_down.is_none());
    assert!(matches!(app.queue[0].stage, Stage::Running { .. }), "the resume must start");
    assert_eq!(app.status, "downloading…");
}

#[test]
fn a_library_under_home_is_shown_short_and_one_elsewhere_is_not() {
    let home = PathBuf::from(std::env::var_os("HOME").expect("a home directory"));
    assert_eq!(
        home_relative(&home.join("Games/Blizzard/games/World of Warcraft")),
        "~/Games/Blizzard/games/World of Warcraft"
    );
    // Every part of a path on another drive says which drive it is.
    let external = PathBuf::from("/run/media/someone/ssd/games");
    assert_eq!(home_relative(&external), "/run/media/someone/ssd/games");
}

/// A queued or paused entry has no run to wind down, so its files can go
/// at once. A running one must not: the downloader still has the store
/// open, and deleting it under its own writer is the thing this defers.
#[test]
fn deleting_a_cancelled_install_waits_for_the_run_to_stop() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    let code = app.selected.code.clone();
    app.queue.push(Download {
        code: code.clone(),
        label: "Retail".to_owned(),
        stage: Stage::Queued,
        sample: TransferState::default(),
        rate: Rate::default(),
        job: Job::default(),
        pre_download: false,
    });

    app.cancel_dialog = Some(CancelDialog {
        code: code.clone(),
        label: "Retail".to_owned(),
        installed: None,
    });
    let _ = app.update(Message::CancelDownloadConfirm { delete: true });

    assert!(app.queue.is_empty(), "the entry goes either way");
    assert!(
        app.delete_after_cancel.is_empty(),
        "a queued entry had no run open, so nothing is deferred"
    );
    assert_eq!(app.discarding, Some(code), "removed at once");
}

fn running(app: &mut Lightforge, code: &ProductCode) {
    let (_tx, rx) = tokio::sync::watch::channel(TransferState::default());
    app.queue.push(Download {
        code: code.clone(),
        label: "Retail".to_owned(),
        stage: Stage::Running { rx, cancel: Cancel::new() },
        sample: TransferState::default(),
        rate: Rate::default(),
        job: Job::default(),
        pre_download: false,
    });
}

fn stopped(cancelled: bool) -> Result<Box<Complete>, Problem> {
    Ok(Box::new(Complete { cancelled, ..incomplete() }))
}

#[test]
fn a_running_download_is_removed_only_once_its_run_has_stopped() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    let code = app.selected.code.clone();
    running(&mut app, &code);
    app.cancel_dialog =
        Some(CancelDialog { code: code.clone(), label: "Retail".to_owned(), installed: None });

    let _ = app.update(Message::CancelDownloadConfirm { delete: true });
    assert_eq!(app.delete_after_cancel, std::slice::from_ref(&code));
    assert_eq!(app.discarding, None, "the run is still winding down");

    let _ = app.update(Message::Downloaded(code.clone(), stopped(true)));
    assert!(app.delete_after_cancel.is_empty());
    assert_eq!(app.discarding, Some(code));
}

#[test]
fn a_cancel_confirmed_after_the_install_finished_deletes_nothing() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    let code = app.selected.code.clone();
    app.cancel_dialog =
        Some(CancelDialog { code: code.clone(), label: "Retail".to_owned(), installed: None });

    let _ = app.update(Message::CancelDownloadConfirm { delete: true });
    assert!(app.delete_after_cancel.is_empty());
    assert_eq!(app.discarding, None);
}

#[test]
fn scan_and_repair_waits_for_a_running_download() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    let code = app.selected.code.clone();
    running(&mut app, &code);

    let _ = app.update(Message::ScanAndRepair);
    assert!(!app.scanning, "repair rewrites the indices the download is writing");
    assert!(app.error.is_some());
}

#[test]
fn queueing_a_product_that_is_downloading_leaves_its_run_alone() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    let code = app.selected.code.clone();
    running(&mut app, &code);

    let _ = app.enqueue_for(code.clone());
    assert_eq!(app.queue.len(), 1);
    assert!(matches!(app.queue[0].stage, Stage::Running { .. }));
}

#[test]
fn a_launch_waits_for_its_paused_download_to_come_to_rest() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    let code = app.selected.code.clone();
    running(&mut app, &code);
    app.busy = true;
    app.launching = Some(code.clone());

    // Pre-flight tripped the token and returned; the run has not stopped.
    let cleared = tasks::hold_prefix().cleared();
    let _ = app.update(Message::PreflightDone(Launch::Game, Ok(cleared)));
    assert_eq!(app.launch_when_quiet, Some((Launch::Game, cleared)));

    let _ = app.update(Message::Downloaded(code.clone(), stopped(true)));
    assert_eq!(app.launch_when_quiet, None, "started once the run stopped");
    assert!(app.status.starts_with("starting"), "{}", app.status);
    assert_eq!(app.launching, Some(code), "still this product's session");
}

#[test]
fn a_download_a_launch_paused_is_restarted_when_the_game_exits() {
    use lightforge_core::preflight::DownloadGuard;

    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    app.config.pause_downloads_while_playing = false;
    let code = app.selected.code.clone();
    running(&mut app, &code);
    app.downloads.register(code.clone(), Cancel::new());
    app.busy = true;
    app.launching = Some(code.clone());

    // Pre-flight pauses it, and the run reports back as cancelled.
    let mut guard = app.downloads.clone();
    assert!(guard.pause(&code).unwrap());
    let _ = app.update(Message::Downloaded(code.clone(), stopped(true)));
    assert!(matches!(app.queue[0].stage, Stage::Paused(_)));

    let _ = app.update(Message::GameStarted(Ok(tasks::Started::Up { game: game(1), generation: 1, slot: 1, not_signed_in: None })));
    assert!(matches!(app.queue[0].stage, Stage::Paused(_)), "not while the game runs");
    let _ = app.update(Message::GameExited(code, 1, Ok("exited".to_owned())));
    assert!(
        !matches!(app.queue[0].stage, Stage::Paused(_)),
        "queued again, or already running"
    );
}

#[test]
fn closing_waits_for_a_repair_to_finish() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    app.repairing = Some(app.selected.code.clone());

    let _ = app.update(Message::CloseRequested(iced::window::Id::unique()));
    assert!(app.closing.is_some());
}

#[test]
fn closing_waits_for_a_prefix_move_then_closes() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    app.prefix_moving = true;

    let _ = app.update(Message::CloseRequested(iced::window::Id::unique()));
    assert!(app.closing.is_some());

    let _ = app.update(Message::PrefixPlaced(Err("copy failed".to_owned())));
    assert!(app.closing.is_none());
}

#[test]
fn cancelling_an_update_never_deletes_anything() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    let code = app.selected.code.clone();
    app.queue.push(Download {
        code: code.clone(),
        label: "Retail".to_owned(),
        stage: Stage::Queued,
        sample: TransferState::default(),
        rate: Rate::default(),
        job: Job::default(),
        pre_download: false,
    });
    app.cancel_dialog = Some(CancelDialog {
        code: code.clone(),
        label: "Retail".to_owned(),
        // Installed, so this is an update and the game plays right now.
        installed: Some("1.15.9.70003".to_owned()),
    });

    let _ = app.update(Message::CancelDownloadConfirm { delete: false });

    assert!(app.queue.is_empty());
    assert!(app.delete_after_cancel.is_empty(), "an update's files are never removed");
    assert_eq!(app.status, "cancelled");
}

/// Asking about a product with nothing in the queue must not open a dialog
/// offering to delete its install.
#[test]
fn there_is_nothing_to_cancel_when_nothing_is_downloading() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    let code = app.selected.code.clone();

    let _ = app.update(Message::AskCancelDownload(code));

    assert!(app.cancel_dialog.is_none());
}

#[test]
fn a_download_running_at_close_is_saved_as_running() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    let code = app.selected.code.clone();
    app.queue.push(Download {
        code: code.clone(),
        label: String::new(),
        stage: Stage::Queued,
        sample: TransferState::default(),
        rate: Rate::default(),
        job: Job { total: Some(12 << 30), reached: 0 },
        pre_download: false,
    });
    let _ = app.pump();
    let running = app.queue_snapshot();
    assert_eq!(running.entries[0].standing, Standing::Running);
    app.saved_queue = running.clone();

    // Closing pauses the transfer to checkpoint it; that pause must not
    // be what the next start restores.
    let id = iced::window::Id::unique();
    let _ = app.update(Message::CloseRequested(id));
    assert!(matches!(app.queue[0].stage, Stage::Paused(_)));
    assert_eq!(app.saved_queue, running);
}

#[test]
fn a_config_that_will_not_load_is_described_kept_and_never_overwritten() {
    let dir = std::env::temp_dir().join(format!("lightforge-badcfg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs::with_dirs(dir.join("config"), dir.join("cache"), dir.join("data"));
    std::fs::create_dir_all(dirs.config_dir()).unwrap();
    let broken = "default_proton = \"GE-Proton10-34\"\nprefix_user = [oops\n";
    std::fs::write(dirs.config_file(), broken).unwrap();

    let error = Config::load_or_default(&dirs.config_file()).unwrap_err();
    let message = broken_config(&error, &dirs.config_file());
    assert!(message.contains("line 2"), "names where: {message}");
    let backup = dirs.config_file().with_extension("toml.broken");
    assert_eq!(std::fs::read_to_string(backup).unwrap(), broken);

    let (mut app, _scratch) = test_app();
    app.dirs = Some(dirs.clone());
    app.queue.clear();
    app.config_error = Some(message);
    app.config.download_limit_mbps = Some(5);
    app.save_config();
    app.persist_queue();
    assert_eq!(std::fs::read_to_string(dirs.config_file()).unwrap(), broken);
    assert!(!dirs.queue_file().exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_rate_meter_smooths_rather_than_tracking_one_tick() {
    let mut rate = Rate::default();
    rate.sample(0);
    // First real sample seeds the average outright.
    std::thread::sleep(Duration::from_millis(300));
    rate.sample(30_000_000);
    let first = rate.per_second;
    assert!(first > 0);

    // A tick with nothing stored must not drop the readout to zero: the
    // average gives up a fraction of the way, not all of it.
    std::thread::sleep(Duration::from_millis(300));
    rate.sample(30_000_000);
    assert!(rate.average > 0.0 && rate.average < first as f64);
}

#[test]
fn the_shown_rate_is_held_a_second_however_often_it_is_sampled() {
    let mut rate = Rate::default();
    rate.sample(0);
    std::thread::sleep(Duration::from_millis(300));
    rate.sample(30_000_000);
    let shown = rate.per_second;

    // Three more samples inside the hold: the average follows them, the
    // number on screen does not move.
    for _ in 0..3 {
        std::thread::sleep(Duration::from_millis(260));
        rate.sample(30_000_000);
    }
    assert_eq!(rate.per_second, shown);
    assert!(rate.average < shown as f64);

    // Past the hold, the next sample publishes where the average got to.
    std::thread::sleep(Duration::from_millis(300));
    rate.sample(30_000_000);
    assert_eq!(rate.per_second, rate.average as u64);
    assert!(rate.per_second < shown);
}

#[test]
fn the_rate_readout_drops_the_decimal_once_tenths_are_only_jitter() {
    assert_eq!(rate_of(0), "—");
    assert_eq!(rate_of(6_400_000), "6.4 MB/s");
    assert_eq!(rate_of(9_900_000), "9.9 MB/s");
    assert_eq!(rate_of(31_400_000), "31 MB/s");
}

#[test]
fn eta_is_rendered_in_the_largest_useful_unit() {
    let p = |done: u64, total: u64, rate: u64| state::Progress {
        downloaded_bytes: done,
        total_bytes: total,
        bytes_per_second: rate,
    };
    assert_eq!(eta_of(p(0, 30, 1)), "ETA 30s");
    assert_eq!(eta_of(p(0, 600, 1)), "ETA 10m");
    assert_eq!(eta_of(p(0, 7200, 1)), "ETA 2h 0m");
    // Stalled: no rate means no honest estimate.
    assert_eq!(eta_of(p(0, 100, 0)), "ETA —");
}

#[test]
fn byte_readouts_survive_an_unknown_total() {
    assert_eq!(bytes_of(1024 * 1024 * 1024, 0), "1.00 GiB");
    assert!(bytes_of(0, 1024 * 1024 * 1024).ends_with("of 1.00 GiB"));
}

fn update_notice_app() -> (Lightforge, tempfile::TempDir) {
    let (mut app, scratch) = test_app();
    app.dirs = None;
    app.update_notice = Some(lightforge_core::update::Available {
        current: "1.0.0-beta.6".to_owned(),
        latest: "1.0.0-beta.7".to_owned(),
        url: lightforge_core::update::RELEASES_PAGE.to_owned(),
    });
    (app, scratch)
}

#[test]
fn the_update_card_builds_for_every_route_and_stage_without_panicking() {
    use lightforge_core::upgrade::Origin;
    let (mut app, _scratch) = update_notice_app();
    let available = app.update_notice.clone().unwrap();
    let origins = [
        Origin::Installer { bin_dir: "/home/u/.local/bin".into() },
        Origin::Pacman { package: "lightforge".into() },
        Origin::Deb,
        Origin::Copr { atomic: true },
        Origin::Checkout { repo: "/home/u/lightforge".into() },
        Origin::Nix,
        Origin::Unknown,
    ];
    let stages = [
        None,
        Some(UpgradeStage::Fetching),
        Some(UpgradeStage::InTerminal { command: "makepkg -si --noconfirm".into(), stamp: None }),
        Some(UpgradeStage::NoTerminal { command: "sh update.sh".into() }),
        Some(UpgradeStage::Installed),
        Some(UpgradeStage::Failed("no connection".into())),
    ];
    for origin in origins {
        app.origin = origin;
        for stage in stages.clone() {
            app.upgrade = stage.map(|stage| Upgrade { stage, rx: None, sample: (5, Some(10)) });
            let _ = app.update_card(&available);
        }
    }
}

/// Later is not "never": the next start asks again, until the update
/// is installed.
#[test]
fn a_newer_release_is_offered_on_every_start_until_installed() {
    let found = lightforge_core::update::Available {
        current: "1.0.0-beta.9".to_owned(),
        latest: "1.0.0-beta.10".to_owned(),
        url: lightforge_core::update::RELEASES_PAGE.to_owned(),
    };
    let (mut app, _scratch) = test_app();
    let _ = app.update(Message::UpdateChecked(Some(found.clone())));
    assert!(app.update_notice.is_some());
    let _ = app.update(Message::DismissUpdate);
    assert!(app.update_notice.is_none());
    let saved = app.config.clone();

    let (mut next_start, _scratch) = test_app();
    next_start.config = saved;
    let _ = next_start.update(Message::UpdateChecked(Some(found)));
    assert!(next_start.update_notice.is_some(), "Later hid the release for good");
}

#[test]
fn the_check_button_shows_a_release_that_was_dismissed_before() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    let found = lightforge_core::update::Available {
        current: "1.0.0-beta.6".to_owned(),
        latest: "1.0.0-beta.7".to_owned(),
        url: lightforge_core::update::RELEASES_PAGE.to_owned(),
    };
    let _ = app.update(Message::UpdateChecked(Some(found.clone())));
    let _ = app.update(Message::DismissUpdate);
    let _ = app.update(Message::LauncherChecked(Ok(Some(found))));
    assert!(app.update_notice.is_some(), "the button's answer was swallowed by Later");
    assert_eq!(app.launcher_check, LauncherCheck::Idle);
}

#[test]
fn a_dismissed_release_stays_one_press_away_in_settings() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    let found = lightforge_core::update::Available {
        current: "1.0.0-beta.7".to_owned(),
        latest: "1.0.0-beta.8".to_owned(),
        url: lightforge_core::update::RELEASES_PAGE.to_owned(),
    };
    // Later: the notice closes for this session, the release stays known.
    let _ = app.update(Message::UpdateChecked(Some(found)));
    let _ = app.update(Message::DismissUpdate);
    assert!(app.update_notice.is_none() && app.newer_release.is_some());
    let _ = app.about_section();

    // Installed by the installer: Lightforge updates itself.
    app.origin = lightforge_core::upgrade::Origin::Installer { bin_dir: "/home/u/.local/bin".into() };
    let _ = app.update(Message::UpdateNow);
    assert!(app.update_notice.is_some(), "the notice is back to show the progress");
    assert!(app.upgrading(), "and the update has started");
}

#[test]
fn update_now_on_a_checkout_shows_the_commands_instead() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.origin = lightforge_core::upgrade::Origin::Checkout { repo: "/src/lightforge".into() };
    app.newer_release = Some(lightforge_core::update::Available {
        current: "1.0.0-beta.7".to_owned(),
        latest: "1.0.0-beta.8".to_owned(),
        url: lightforge_core::update::RELEASES_PAGE.to_owned(),
    });

    let _ = app.update(Message::UpdateNow);
    assert!(app.update_notice.is_some() && !app.upgrading());
}

#[test]
fn the_check_button_says_what_it_found() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    let _ = app.update(Message::LauncherChecked(Ok(None)));
    assert_eq!(app.launcher_check, LauncherCheck::Newest);
    assert!(app.update_notice.is_none());
    let _ = app.update(Message::LauncherChecked(Err("no network connection".to_owned())));
    assert_eq!(app.launcher_check, LauncherCheck::Failed("no network connection".to_owned()));
    for state in [LauncherCheck::Idle, LauncherCheck::Asking, LauncherCheck::Newest] {
        app.launcher_check = state;
        let _ = app.about_section();
    }
}

#[test]
fn the_update_notice_stays_while_files_are_being_replaced() {
    let (mut app, _scratch) = update_notice_app();
    app.upgrade = Some(Upgrade { stage: UpgradeStage::Fetching, rx: None, sample: (0, None) });
    let _ = app.update(Message::DismissUpdate);
    assert!(app.update_notice.is_some(), "closed halfway through an update");

    app.upgrade.as_mut().unwrap().stage = UpgradeStage::Installed;
    let _ = app.update(Message::DismissUpdate);
    assert!(app.update_notice.is_none() && app.upgrade.is_none());
}

#[test]
fn a_package_manager_replacing_the_binary_ends_the_wait() {
    let dir = std::env::temp_dir().join(format!("lightforge-upgrade-watch-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("lightforge-gui");
    std::fs::write(&exe, "old").unwrap();

    let (mut app, _scratch) = update_notice_app();
    app.exe = Some(exe.clone());
    let stamp = tasks::upgrade::stamp(&exe);
    app.upgrade = Some(Upgrade {
        stage: UpgradeStage::InTerminal { command: "makepkg -si".into(), stamp },
        rx: None,
        sample: (0, None),
    });

    let _ = app.update(Message::UpgradeWatch);
    assert!(matches!(app.upgrade.as_ref().unwrap().stage, UpgradeStage::InTerminal { .. }));

    // What pacman does: a new file renamed over the old one.
    std::fs::write(dir.join("new"), "new").unwrap();
    std::fs::rename(dir.join("new"), &exe).unwrap();
    let _ = app.update(Message::UpgradeWatch);
    assert_eq!(app.upgrade.as_ref().unwrap().stage, UpgradeStage::Installed);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_proton_installer_opens_on_proton_ge_switches_tabs_and_closes_on_escape() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    app.wizard = None;
    app.splash = None;
    app.update_notice = None;
    app.patch_notes = None;
    // A list already fetched, so opening it asks GitHub for nothing.
    app.proton_available = vec![(proton::ProtonFamily::GloriousEggroll, vec!["GE-Proton11-7".to_owned()])];

    let _ = app.update(Message::OpenProtonInstaller);
    assert_eq!(app.proton_installer, Some(ProtonCategory::GloriousEggroll));

    for tab in ProtonCategory::ALL {
        let _ = app.update(Message::ProtonInstallerTab(tab));
        assert_eq!(app.proton_installer, Some(tab));
        // Every tab draws, including the two that only explain.
        let _ = app.proton_installer_card(tab);
    }

    assert!(matches!(app.dialog_dismissal(), Some(Message::CloseProtonInstaller)));
    let _ = app.update(Message::CloseProtonInstaller);
    assert_eq!(app.proton_installer, None);
}

fn game(pid: u32) -> lightforge_core::preflight::GameProcess {
    lightforge_core::preflight::GameProcess { pid, name: "Wow.exe".to_owned() }
}

#[test]
fn stop_asks_first_and_play_comes_back_when_the_game_is_gone() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    app.wizard = None;
    app.splash = None;
    app.update_notice = None;
    app.patch_notes = None;
    app.screen = Screen::Dashboard;
    let code = app.selected.code.clone();

    // Nothing is running: STOP has nothing to ask about.
    let _ = app.update(Message::AskStopGame);
    assert!(app.stop_dialog.is_none());

    // A launch of ours, and its game seen in the prefix.
    app.busy = true;
    app.launching = Some(code.clone());
    let _ = app.update(Message::GameStarted(Ok(tasks::Started::Up { game: game(1), generation: 1, slot: 1, not_signed_in: None })));
    assert!(app.session(&code).is_some() && !app.busy && app.launching.is_none());
    let _ = app.update(Message::AskStopGame);
    assert!(app.stop_dialog.is_some());
    assert!(matches!(app.dialog_dismissal(), Some(Message::StopGameDismiss)));
    // Drawn, on the managed panel and as the dialog.
    let _ = app.view();

    // Keeping the game going changes nothing.
    let _ = app.update(Message::StopGameDismiss);
    assert!(app.stop_dialog.is_none() && app.session(&code).is_some_and(|s| !s.stopping));

    // Confirmed: the game is told to go, once.
    let _ = app.update(Message::AskStopGame);
    let _ = app.update(Message::StopGameConfirm);
    assert!(app.stop_dialog.is_none() && app.session(&code).is_some_and(|s| s.stopping));
    let _ = app.update(Message::StopGameConfirm);

    // The watcher reports the exit: PLAY is back and nothing is left over.
    let _ = app.update(Message::GameExited(code.clone(), 1, Ok("Wow.exe exited".to_owned())));
    assert!(app.playing.is_empty() && !app.in_play());
}

#[test]
fn a_second_game_starts_while_the_first_one_runs() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    let first = ProductCode::Forever;
    let second = ProductCode::Retail;

    app.selected.code = first.clone();
    app.busy = true;
    app.launching = Some(first.clone());
    let _ = app.update(Message::GameStarted(Ok(tasks::Started::Up { game: game(1), generation: 1, slot: 1, not_signed_in: None })));
    assert!(!app.busy, "the launcher is free while the first game runs");

    // STOP belongs to the running game's tile, not to every tile.
    app.selected.code = second.clone();
    let _ = app.update(Message::AskStopGame);
    assert!(app.stop_dialog.is_none());

    app.busy = true;
    app.launching = Some(second.clone());
    let _ = app.update(Message::GameStarted(Ok(tasks::Started::Up { game: game(2), generation: 2, slot: 1, not_signed_in: None })));
    assert_eq!(app.playing.len(), 2);

    // One exiting leaves the other's session alone.
    let _ = app.update(Message::GameExited(first.clone(), 1, Ok("Wow.exe exited".to_owned())));
    assert!(app.session(&first).is_none() && app.session(&second).is_some());
    assert!(app.in_play(), "the second game still holds the store");
}

#[test]
fn multibox_clients_of_one_game_are_tracked_and_stopped_apart() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    let code = app.selected.code.clone();
    app.config.product_mut(&code).unwrap().profile.multibox = Some(2);

    for (pid, slot) in [(1, 1), (2, 2)] {
        app.busy = true;
        app.launching = Some(code.clone());
        let _ = app.update(Message::GameStarted(Ok(tasks::Started::Up { game: game(pid), generation: pid.into(), slot, not_signed_in: None })));
    }
    assert_eq!(app.sessions(&code).count(), 2);
    let _ = app.view();

    let _ = app.update(Message::StopClient(2));
    assert!(app.sessions(&code).any(|s| s.slot == 2 && s.stopping));
    assert!(app.session(&code).is_some_and(|s| !s.stopping), "STOP stays on for the main client");

    let _ = app.update(Message::GameExited(code.clone(), 2, Ok("Wow.exe exited".to_owned())));
    assert!(app.sessions(&code).map(|s| s.slot).eq([1]));
}

#[test]
fn stop_ends_every_multibox_client_of_the_game() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    let code = app.selected.code.clone();
    app.config.product_mut(&code).unwrap().profile.multibox = Some(3);
    for (pid, slot) in [(1, 1), (2, 2), (3, 3)] {
        app.launching = Some(code.clone());
        let _ = app.update(Message::GameStarted(Ok(tasks::Started::Up { game: game(pid), generation: pid.into(), slot, not_signed_in: None })));
    }

    let _ = app.update(Message::AskStopGame);
    let _ = app.update(Message::StopGameConfirm);
    assert!(app.sessions(&code).all(|s| s.stopping));

    // The dialog is not reopened by one of them going early.
    let _ = app.update(Message::GameExited(code.clone(), 1, Ok("Wow.exe exited".to_owned())));
    assert_eq!(app.sessions(&code).count(), 2);
}

#[test]
fn multibox_play_starts_the_next_client_once_one_is_up() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    let code = app.selected.code.clone();
    app.config.product_mut(&code).unwrap().profile.multibox = Some(2);
    app.busy = true;
    app.launching = Some(code.clone());
    app.more_clients = 1;

    let _ = app.update(Message::GameStarted(Ok(tasks::Started::Up { game: game(1), generation: 1, slot: 1, not_signed_in: None })));

    assert_eq!(app.more_clients, 0);
    assert_eq!(app.launching.as_ref(), Some(&code), "the second client's pre-flight is under way");
}

#[test]
fn a_failed_multibox_client_ends_the_chain() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    app.busy = true;
    app.launching = Some(app.selected.code.clone());
    app.more_clients = 2;
    let _ = app.update(Message::Launched(Err("game exited (exit status: 1)".into())));
    assert_eq!(app.more_clients, 0);
}

/// A run that ends short without an error used to say only "stopped", which
/// read as a hang and gave nothing to report. The reasons are the status now.
#[test]
fn a_run_that_ends_incomplete_says_why() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    let code = app.selected.code.clone();
    running(&mut app, &code);

    let done = Complete { reasons: vec!["3 files failed (first: connection reset)".to_owned()], ..incomplete() };
    let _ = app.update(Message::Downloaded(code, Ok(Box::new(done))));

    assert!(app.status.contains("3 files failed (first: connection reset)"), "{}", app.status);
}

#[test]
fn env_edits_are_saved_once_typing_pauses_not_per_keystroke() {
    use iced::widget::text_editor::{Action, Content, Edit};
    let dir = std::env::temp_dir().join(format!("lightforge-envsave-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs::with_dirs(dir.join("config"), dir.join("cache"), dir.join("data"));
    std::fs::create_dir_all(dirs.config_dir()).unwrap();

    let (mut app, _scratch) = test_app();
    app.dirs = Some(dirs.clone());
    app.config_error = None;
    app.bnet_env_editor = Content::new();
    app.config.battle_net_tweaks.env.clear();

    for c in "DXVK_HUD=1".chars() {
        let _ = app.update(Message::EnvEdit(Scope::BattleNet, Action::Edit(Edit::Insert(c))));
    }
    assert_eq!(app.config.battle_net_tweaks.env.get("DXVK_HUD").map(String::as_str), Some("1"), "in effect at once");
    assert!(!dirs.config_file().exists(), "nothing written while typing");

    let _ = app.update(Message::TypingPaused(1));
    assert!(!dirs.config_file().exists(), "a pause after an older keystroke saves nothing");

    let _ = app.update(Message::TypingPaused(app.typed_edits));
    let saved = Config::load_or_default(&dirs.config_file()).unwrap();
    assert_eq!(saved.battle_net_tweaks.env.get("DXVK_HUD").map(String::as_str), Some("1"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_typed_speed_limit_paces_at_once_and_is_saved_once_typing_pauses() {
    let dir = std::env::temp_dir().join(format!("lightforge-limitsave-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs::with_dirs(dir.join("config"), dir.join("cache"), dir.join("data"));
    std::fs::create_dir_all(dirs.config_dir()).unwrap();

    let (mut app, _scratch) = test_app();
    app.dirs = Some(dirs.clone());
    app.config_error = None;

    for value in ["1", "12"] {
        let _ = app.update(Message::DownloadLimitChanged(value.to_owned()));
    }
    assert_eq!(app.download_limit.bytes_per_second(), app.config.download_limit_bytes(), "a running download follows");
    assert!(app.download_limit.bytes_per_second() > 0);
    assert!(!dirs.config_file().exists(), "nothing written while typing");

    let _ = app.update(Message::TypingPaused(app.typed_edits));
    let saved = Config::load_or_default(&dirs.config_file()).unwrap();
    assert_eq!(saved.download_limit_mbps, Some(12));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_env_edit_still_waiting_is_saved_when_the_window_closes() {
    use iced::widget::text_editor::{Action, Content, Edit};
    let dir = std::env::temp_dir().join(format!("lightforge-envclose-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs::with_dirs(dir.join("config"), dir.join("cache"), dir.join("data"));
    std::fs::create_dir_all(dirs.config_dir()).unwrap();

    let (mut app, _scratch) = test_app();
    app.dirs = Some(dirs.clone());
    app.config_error = None;
    app.queue.clear();
    app.bnet_env_editor = Content::new();
    for c in "A=1".chars() {
        let _ = app.update(Message::EnvEdit(Scope::BattleNet, Action::Edit(Edit::Insert(c))));
    }
    let _ = app.update(Message::CloseRequested(iced::window::Id::unique()));

    let saved = Config::load_or_default(&dirs.config_file()).unwrap();
    assert_eq!(saved.battle_net_tweaks.env.get("A").map(String::as_str), Some("1"));
    let _ = std::fs::remove_dir_all(&dir);
}

// The launch options share the env editor's save-on-pause, and belong to
// the game the panel shows, not to every game.
#[test]
fn launch_options_are_the_shown_games_and_saved_once_typing_pauses() {
    let dir = std::env::temp_dir().join(format!("lightforge-optionsave-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs::with_dirs(dir.join("config"), dir.join("cache"), dir.join("data"));
    std::fs::create_dir_all(dirs.config_dir()).unwrap();

    let (mut app, _scratch) = test_app();
    app.dirs = Some(dirs.clone());
    app.config_error = None;
    let shown = app.selected.code.clone();

    for line in ["~", "~/.local/bin/wow.sh %command%"] {
        let _ = app.update(Message::LaunchOptionsTyped(line.to_owned()));
    }
    assert!(!dirs.config_file().exists(), "nothing written while typing");

    let _ = app.update(Message::TypingPaused(app.typed_edits));
    let saved = Config::load_or_default(&dirs.config_file()).unwrap();
    assert_eq!(saved.product(&shown).unwrap().profile.launch_options, "~/.local/bin/wow.sh %command%");
    assert!(
        saved.products.iter().filter(|p| p.code != shown).all(|p| p.profile.launch_options.is_empty()),
        "no other game got them"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn paused_pre_download(code: ProductCode) -> Download {
    Download {
        code,
        label: String::new(),
        stage: Stage::Paused(state::Progress::default()),
        sample: TransferState::default(),
        rate: Rate::default(),
        job: Job { total: Some(5 << 30), reached: 1 << 30 },
        pre_download: true,
    }
}

#[test]
fn a_pre_download_leaves_play_alone() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    app.local = Local {
        build_key: Some("abc".to_owned()),
        version: Some("11.2.7.65000".to_owned()),
        executable: Some(PathBuf::from("/nowhere/Wow.exe")),
        store_files: 12,
        standalone: false,
        staged: None,
        portal: None,
    };
    let code = app.selected.code.clone();
    app.queue.push(paused_pre_download(code.clone()));

    assert!(matches!(app.action(), ActionState::Play));
    assert!(app.queue_snapshot().entries[0].pre_download, "a restart must not turn it into an update");
}

#[test]
fn an_update_takes_over_a_paused_pre_download_as_a_job_of_its_own() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    let code = app.selected.code.clone();
    app.queue.push(paused_pre_download(code.clone()));

    let _ = app.enqueue_for(code);

    let entry = &app.queue[0];
    assert!(!entry.pre_download);
    assert_eq!(entry.job.total, None, "the pre-download's bar is not the update's");
}

/// The delete path uninstalls the product, and a pre-download's product is
/// an installed game. Whatever the dialog asked, nothing may be deleted.
#[test]
fn cancelling_a_pre_download_never_deletes_the_installed_game() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    let code = app.selected.code.clone();
    app.queue.push(paused_pre_download(code.clone()));
    app.cancel_dialog = Some(CancelDialog { code, label: String::new(), installed: None });

    let _ = app.update(Message::CancelDownloadConfirm { delete: true });

    assert!(app.delete_after_cancel.is_empty());
    assert!(app.queue.is_empty());
}

fn moving(code: ProductCode) -> Moving {
    Moving {
        code,
        from: library::Library::main_at(PathBuf::from("/nowhere/a/games"), "A"),
        to: library::Library::adopted(PathBuf::from("/nowhere/b/games"), "B"),
        progress: Arc::default(),
        cancel: Cancel::new(),
        releasing: false,
    }
}

/// The new library is recorded before the old copy is touched, so a crash
/// between the two leaves the game in two places, never in none.
#[test]
fn a_committed_copy_points_the_config_at_the_new_library_first() {
    let dir = std::env::temp_dir().join(format!("lightforge-moved-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (mut app, _scratch) = test_app();
    app.dirs = Some(AppDirs::with_dirs(dir.join("config"), dir.join("cache"), dir.join("data")));
    app.track_selected();
    let code = app.selected.code.clone();
    let move_ = moving(code.clone());
    let to = move_.to.id.clone();
    app.moving = Some(move_);

    let _ = app.update(Message::GameCopied(code.clone(), Ok(lightforge_core::migrate::Moved::Copied { files: 1, bytes: 1 })));

    assert_eq!(app.config.product(&code).unwrap().profile.library.as_deref(), Some(to.as_str()));
    assert!(app.moving.as_ref().unwrap().releasing);
    let saved = Config::load_or_default(&dir.join("config/config.toml")).unwrap();
    assert_eq!(saved.product(&code).unwrap().profile.library.as_deref(), Some(to.as_str()));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Keyed by the AddOns folder's path, a ledger left behind would show every
/// addon of the moved game as unmanaged.
#[test]
fn a_committed_copy_takes_the_addon_ledger_along() {
    use lightforge_core::addons::Ledger;

    let (mut app, scratch) = test_app();
    app.track_selected();
    let code = app.selected.code.clone();
    let mut move_ = moving(code.clone());
    move_.from = library::Library::main_at(scratch.path().join("a/games"), "A");
    move_.to = library::Library::adopted(scratch.path().join("b/games"), "B");
    app.config.libraries = vec![move_.from.clone(), move_.to.clone()];
    app.config.product_mut(&code).unwrap().profile.library = Some(move_.from.id.clone());
    app.rebuild_layout();
    let data = app.dirs.as_ref().unwrap().data_dir().to_path_buf();
    let before = Ledger::path_for(&data, &app.layout.addons_dir(&code), &code);
    Ledger::default().save(&before).unwrap();
    app.moving = Some(move_);

    let _ = app.update(Message::GameCopied(code.clone(), Ok(lightforge_core::migrate::Moved::Copied { files: 1, bytes: 1 })));

    assert!(!before.exists());
    assert!(Ledger::path_for(&data, &app.layout.addons_dir(&code), &code).is_file());
}

/// Releasing now would delete the copy the config on disk still points at.
#[test]
fn a_copy_whose_config_cannot_be_saved_keeps_the_old_one() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.track_selected();
    let code = app.selected.code.clone();
    let move_ = moving(code.clone());
    let from = move_.from.id.clone();
    app.moving = Some(move_);

    let _ = app.update(Message::GameCopied(code.clone(), Ok(lightforge_core::migrate::Moved::Copied { files: 1, bytes: 1 })));

    assert_eq!(app.config.product(&code).unwrap().profile.library.as_deref(), Some(from.as_str()));
    assert!(app.moving.is_none());
    assert!(app.error.as_ref().unwrap().message.contains("stays on A"));
}

#[test]
fn a_failed_copy_leaves_the_game_where_it_was() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.track_selected();
    let code = app.selected.code.clone();
    let before = app.config.product(&code).unwrap().profile.library.clone();
    app.moving = Some(moving(code.clone()));

    let _ = app.update(Message::GameCopied(code.clone(), Err("2 copied files did not read back intact".to_owned())));

    assert!(app.moving.is_none());
    assert_eq!(app.config.product(&code).unwrap().profile.library, before);
    assert!(app.error.is_some());
}

/// A run that stopped short, nothing stored.
fn incomplete() -> Complete {
    Complete {
        complete: false,
        cancelled: false,
        files: 0,
        version: None,
        reasons: Vec::new(),
        flavor: "_retail_".to_owned(),
        executable: None,
    }
}

#[test]
fn battle_net_running_offers_show_and_quit_and_closes_the_menu_when_it_goes() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.wizard = None;
    app.splash = None;
    app.update_notice = None;
    app.patch_notes = None;
    app.screen = Screen::Dashboard;

    let _ = app.update(Message::ClientSeen { up: true, game: false });
    let _ = app.update(Message::ToggleClientMenu);
    assert!(app.client_menu_open && app.panel_open());
    // Drawn with its dot, chevron and menu.
    let _ = app.view();

    let _ = app.update(Message::ClientSeen { up: false, game: false });
    assert!(!app.client_up && !app.client_menu_open);
}

#[test]
fn nothing_starts_in_the_background_unless_asked() {
    let (mut app, _scratch) = test_app();
    let _ = app.warm_client();
    assert_eq!(app.client_phase, ClientPhase::Settled);
}

#[test]
fn a_hand_off_waits_while_the_background_client_signs_in() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.client_phase = ClientPhase::SigningIn;

    let _ = app.preflight(Launch::BattleNet);
    assert_eq!(app.launch_after_client, Some((Launch::BattleNet, app.selected.code.clone())));
    assert!(app.busy, "the button is held while it waits");

    let _ = app.update(Message::BackgroundClient(app.client_generation, Ok(tasks::Warmed::Ready)));
    assert_eq!(app.client_phase, ClientPhase::Settled);
    assert_eq!(app.launch_after_client, None);
}

#[test]
fn a_hand_off_held_for_sign_in_starts_the_game_it_was_for() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.client_phase = ClientPhase::SigningIn;
    let hearthstone = ProductCode::Custom("hs_beta".to_owned());
    app.selected.code = hearthstone.clone();
    let _ = app.preflight(Launch::BattleNet);

    app.selected.code = ProductCode::Retail;
    let _ = app.update(Message::BackgroundClient(app.client_generation, Ok(tasks::Warmed::Ready)));
    assert_eq!(app.launching, Some(hearthstone));
}

#[test]
fn play_does_not_wait_for_the_background_client() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.client_phase = ClientPhase::SigningIn;

    let _ = app.preflight(Launch::Game);
    assert_eq!(app.launch_after_client, None);
}

#[test]
fn a_client_that_needs_signing_in_releases_the_launch_waiting_on_it() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.client_phase = ClientPhase::SigningIn;
    let _ = app.preflight(Launch::BattleNet);

    let started = std::time::SystemTime::now();
    let _ = app.update(Message::BackgroundClient(app.client_generation, Ok(tasks::Warmed::NeedsSignIn { started })));
    assert_eq!(app.client_phase, ClientPhase::NeedsSignIn);
    assert!(!app.busy, "nobody can sign in behind a held button");

    // Drawn with its warning dot.
    let _ = app.view();

    let _ = app.update(Message::ClientSeen { up: false, game: false });
    assert_eq!(app.client_phase, ClientPhase::Settled, "it was quit, so it no longer needs anything");
}

#[test]
fn a_hand_off_games_pin_is_locked_only_while_the_client_is_kept_in_the_background() {
    let (mut app, _scratch) = test_app();
    let hearthstone = ProductCode::Custom("hs_beta".to_owned());
    assert!(!app.pin_follows_client(&hearthstone));

    app.config.battle_net_in_background = true;
    assert!(app.pin_follows_client(&hearthstone));
    assert!(!app.pin_follows_client(&ProductCode::Retail), "Play starts WoW under its own pin");
}

#[test]
fn a_launch_that_starts_nothing_says_why_where_it_stays_on_screen() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.busy = true;
    app.launching = Some(ProductCode::Forever);

    let _ = app.update(Message::HandoffStarted(Ok(tasks::Handoff::NeedsUpdate)));
    assert!(!app.busy);
    let shown = app.error.as_ref().expect("the status line would be overwritten by the reload");
    assert!(shown.message.contains("press Play"), "{}", shown.message);
}

#[test]
fn the_button_says_update_while_the_client_holds_the_game_back() {
    let (mut app, _scratch) = test_app();
    // A product with a compiled-in family, so the client knows which tile.
    app.selected.code = ProductCode::Forever;
    app.installed_versions.insert("wowf".to_owned(), "1.60.1".to_owned());
    assert_eq!(app.handoff_act(), HandoffAct::Play);

    let _ = app.update(Message::ClientUpdatePending(ProductCode::Forever, true));
    assert_eq!(app.handoff_act(), HandoffAct::Update);
    assert_eq!(app.handoff_act().label(), "Update via Battle.net");

    let _ = app.update(Message::ClientSeen { up: false, game: false });
    assert_eq!(app.handoff_act(), HandoffAct::Play, "no client, nothing known about it");
}

#[test]
fn the_button_says_update_while_the_version_service_is_ahead_of_the_registry() {
    let (mut app, _scratch) = test_app();
    app.selected.code = ProductCode::Forever;
    app.installed_versions.insert("wowf".to_owned(), "1.60.1.70888".to_owned());

    let _ = app.update(Message::LatestBuild(ProductCode::Forever, Some("1.60.1.70888".to_owned())));
    assert_eq!(app.handoff_act(), HandoffAct::Play);

    let _ = app.update(Message::LatestBuild(ProductCode::Forever, Some("1.60.2.71001".to_owned())));
    assert_eq!(app.handoff_act(), HandoffAct::Update, "no client needs to be running");

    app.installed_versions.insert("wowf".to_owned(), "1.60.2.71001".to_owned());
    assert_eq!(app.handoff_act(), HandoffAct::Play, "Agent recorded the new build");
}

#[test]
fn a_build_found_for_another_game_does_not_change_the_button() {
    let (mut app, _scratch) = test_app();
    app.selected.code = ProductCode::Forever;
    app.installed_versions.insert("wowf".to_owned(), "1.60.1.70888".to_owned());

    let _ = app.update(Message::LatestBuild(ProductCode::Custom("hs_beta".to_owned()), Some("37.0.2".to_owned())));
    assert_eq!(app.handoff_act(), HandoffAct::Play);
}

#[test]
fn a_battle_net_game_held_for_an_update_updates_without_the_background_mode() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.config.battle_net_in_background = false;
    let hearthstone = ProductCode::Custom("hs_beta".to_owned());
    app.selected.code = hearthstone.clone();
    app.busy = true;
    app.launching = Some(hearthstone.clone());

    let _ = app.update(Message::HandoffStarted(Ok(tasks::Handoff::NeedsUpdate)));
    assert!(app.error.is_none());
    assert_eq!(app.client_update.as_ref().map(|u| u.code.clone()), Some(hearthstone));
}

#[test]
fn a_battle_net_game_held_for_an_update_updates_and_leaves_the_launcher_free() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.config.battle_net_in_background = true;
    let hearthstone = ProductCode::Custom("hs_beta".to_owned());
    app.selected.code = hearthstone.clone();
    app.busy = true;
    app.launching = Some(hearthstone.clone());

    let _ = app.update(Message::HandoffStarted(Ok(tasks::Handoff::NeedsUpdate)));
    assert!(!app.busy, "WoW can be played during a Hearthstone patch");
    assert!(app.error.is_none());
    assert_eq!(app.client_update.as_ref().map(|u| u.code.clone()), Some(hearthstone.clone()));
    let _ = app.view();

    let _ = app.update(Message::StopWatchingClientUpdate);
    assert!(app.client_update.as_ref().is_some_and(|u| u.stop.is_cancelled()));

    let _ = app.update(Message::ClientUpdateDone(hearthstone, Ok(tasks::ClientUpdated::StoppedWatching)));
    assert!(app.client_update.is_none() && !app.busy, "stopping watching starts nothing");
}

#[test]
fn a_finished_update_starts_the_game_it_was_asked_for() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    let hearthstone = ProductCode::Custom("hs_beta".to_owned());
    app.selected.code = hearthstone.clone();
    let _ = app.start_client_update(hearthstone.clone());

    let _ = app.update(Message::ClientUpdateDone(hearthstone, Ok(tasks::ClientUpdated::Completed)));
    assert!(app.busy, "the launch's pre-flight is under way");
}

#[test]
fn a_game_lightforge_manages_is_never_updated_through_the_client() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.config.battle_net_in_background = true;
    app.launching = Some(ProductCode::Forever);
    app.busy = true;

    let _ = app.update(Message::HandoffStarted(Ok(tasks::Handoff::NeedsUpdate)));
    assert!(app.client_update.is_none());
    assert!(app.error.as_ref().is_some_and(|e| e.message.contains("press Play")));
}

#[test]
fn switching_seamless_mode_offers_a_restart_and_later_applies_it_without_one() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.config.setup_complete = true;

    let _ = app.update(Message::BattleNetInBackground(true));
    assert_eq!(app.mode_restart, Some(true));
    assert_eq!(app.client_phase, ClientPhase::Settled, "nothing starts until the answer");
    let _ = app.view();

    let _ = app.update(Message::ModeRestartLater);
    assert_eq!(app.mode_restart, None);
    assert_eq!(app.client_phase, ClientPhase::SigningIn);
}

#[test]
fn switching_seamless_mode_off_closes_the_client_when_later_is_chosen() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.config.battle_net_in_background = true;

    let _ = app.update(Message::BattleNetInBackground(false));
    assert_eq!(app.mode_restart, Some(false));

    let _ = app.update(Message::ModeRestartLater);
    assert!(app.quitting_client);
}

#[test]
fn a_client_that_gave_way_returns_once_nothing_needs_the_prefix() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.config.battle_net_in_background = true;
    app.config.setup_complete = true;
    tasks::owe_client();

    app.scanning = true;
    let _ = app.update(Message::ClientSeen { up: false, game: false });
    assert_eq!(app.client_phase, ClientPhase::Settled, "not during a scan");

    app.scanning = false;
    let _ = app.update(Message::ClientSeen { up: false, game: false });
    assert_eq!(app.client_phase, ClientPhase::SigningIn);
}

#[test]
fn a_client_the_cli_closed_comes_back() {
    let (mut app, _scratch) = test_app();
    app.config.battle_net_in_background = true;
    // Beside the instance lock, named after this test's own config folder.
    let owed = app.dirs.as_ref().unwrap().instance_file("owed");
    // Without XDG_RUNTIME_DIR (Nix builds, CI) that is the cache folder, which the GUI's lock creates.
    std::fs::create_dir_all(owed.parent().unwrap()).unwrap();
    std::fs::write(&owed, "").unwrap();

    let _ = app.update(Message::ClientSeen { up: false, game: false });
    assert_eq!(app.client_phase, ClientPhase::SigningIn);
    assert!(!owed.exists(), "taken, so the next poll does not start another");
}

#[test]
fn the_background_client_waits_for_a_running_download() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.config.battle_net_in_background = true;
    app.queue.push(Download {
        code: ProductCode::Retail,
        label: String::new(),
        stage: Stage::Running { rx: tokio::sync::watch::channel(TransferState::default()).1, cancel: Cancel::new() },
        sample: TransferState::default(),
        rate: Rate::default(),
        job: Job::default(),
        pre_download: false,
    });
    let _ = tasks::take_client_owed();

    let _ = app.warm_client();
    assert_eq!(app.client_phase, ClientPhase::Settled);
    assert!(tasks::take_client_owed(), "the client poll brings it back once the download is done");
}

#[test]
fn a_launch_that_found_the_client_updating_itself_is_sent_again() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.config.battle_net_in_background = true;
    app.config.setup_complete = true;
    app.busy = true;

    let _ = app.update(Message::HandoffStarted(Ok(tasks::Handoff::ClientUpdated)));
    assert_eq!(app.launch_after_client, Some((Launch::BattleNet, app.selected.code.clone())));
    assert_eq!(app.client_phase, ClientPhase::SigningIn);
    assert!(app.busy, "the button stays held for the second try");
}

#[test]
fn a_client_that_keeps_updating_itself_stops_being_retried() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.config.battle_net_in_background = true;
    app.busy = true;

    for _ in 0..2 {
        let _ = app.update(Message::HandoffStarted(Ok(tasks::Handoff::ClientUpdated)));
        assert!(app.busy && app.error.is_none());
        app.client_phase = ClientPhase::Settled;
    }
    let _ = app.update(Message::HandoffStarted(Ok(tasks::Handoff::ClientUpdated)));
    assert!(!app.busy);
    assert!(app.error.as_ref().is_some_and(|e| e.message.contains("keeps restarting")));
}

#[test]
fn a_retry_with_no_client_to_wait_for_goes_straight_to_the_hand_off() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.config.battle_net_in_background = true;
    app.config.battle_net_declined = true;
    app.busy = true;

    let _ = app.update(Message::HandoffStarted(Ok(tasks::Handoff::ClientUpdated)));
    assert_eq!(app.launch_after_client, None, "nothing would ever release it");
    assert!(app.busy, "the hand-off's pre-flight is under way");
}

#[test]
fn an_overtaken_warm_up_is_not_listened_to() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.client_phase = ClientPhase::SigningIn;
    app.client_generation = 2;

    let started = std::time::SystemTime::now();
    let _ = app.update(Message::BackgroundClient(1, Ok(tasks::Warmed::NeedsSignIn { started })));
    assert_eq!(app.client_phase, ClientPhase::SigningIn);
}

#[test]
fn switching_the_mode_off_during_a_launch_closes_the_client_after_it() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.busy = true;

    let _ = app.close_background_client();
    assert!(!app.quitting_client, "the launch may be starting it");

    let _ = app.update(Message::Launched(Ok(String::new())));
    assert!(app.quitting_client);
}

#[test]
fn switching_the_mode_off_cancels_a_warm_up_that_has_not_started_the_client() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.config.battle_net_in_background = true;
    let _ = app.warm_client();
    let warming = app.warming.clone().expect("a warm-up is running");

    let _ = app.close_background_client();
    assert!(warming.is_cancelled());
}

#[test]
fn a_game_updating_through_battle_net_lets_paused_downloads_go_on() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.config.battle_net_in_background = true;
    app.queue.clear();
    app.queue.push(Download {
        code: ProductCode::Retail,
        label: String::new(),
        stage: Stage::Paused(state::Progress::default()),
        sample: TransferState::default(),
        rate: Rate::default(),
        job: Job::default(),
        pre_download: false,
    });
    app.resume_after_play.push(ProductCode::Retail);
    let hearthstone = ProductCode::Custom("hs_beta".to_owned());
    app.launching = Some(hearthstone.clone());
    app.busy = true;

    let _ = app.update(Message::HandoffStarted(Ok(tasks::Handoff::NeedsUpdate)));
    assert!(app.resume_after_play.is_empty());
    assert!(!matches!(app.queue[0].stage, Stage::Paused(_)));
}

#[test]
fn a_client_owed_while_a_game_runs_waits_for_the_game() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.config.battle_net_in_background = true;
    tasks::owe_client();

    let _ = app.update(Message::ClientSeen { up: false, game: true });
    assert_eq!(app.client_phase, ClientPhase::Settled);
    assert!(tasks::take_client_owed(), "still owed for when the game is gone");
}

#[test]
fn quitting_battle_net_asks_first_only_when_a_game_runs() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;

    let _ = app.update(Message::QuitBattleNetChecked(vec!["Overwatch.exe".to_owned()]));
    assert!(app.quit_client_dialog.is_some() && !app.quitting_client);
    assert!(matches!(app.dialog_dismissal(), Some(Message::QuitBattleNetDismiss)));
    let _ = app.update(Message::QuitBattleNetDismiss);
    assert!(app.quit_client_dialog.is_none() && !app.quitting_client);

    let _ = app.update(Message::QuitBattleNetChecked(Vec::new()));
    assert!(app.quit_client_dialog.is_none() && app.quitting_client);
    let _ = app.update(Message::BattleNetQuit(Ok("Battle.net closed".to_owned())));
    assert!(!app.quitting_client);
}

#[test]
fn battle_net_is_not_quit_while_a_launch_may_be_starting_it() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.busy = true;

    let _ = app.update(Message::QuitBattleNetChecked(Vec::new()));
    assert!(!app.quitting_client);
}

#[test]
fn a_fresh_proton_copy_sets_up_again_only_when_asked_for_by_the_fix() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;

    let _ = app.update(Message::FreshProton("GE-Proton11-7".to_owned()));
    assert!(app.setup_running && app.setup_after_proton);
    let _ = app.update(Message::ProtonInstalled(Ok(())));
    assert!(!app.setup_running && !app.setup_after_proton);

    // An install from the Proton window leaves setup alone, and a failed one
    // does not leave a setup owed to the next install.
    let _ = app.update(Message::FreshProton("GE-Proton11-7".to_owned()));
    let _ = app.update(Message::ProtonInstalled(Err("no network connection".into())));
    assert!(!app.setup_after_proton);
    let _ = app.update(Message::InstallProton("GE-Proton11-7".to_owned()));
    assert!(app.setup_running && !app.setup_after_proton);
}

#[test]
fn a_new_game_language_leaves_a_game_mid_download_in_its_own() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    app.config.locale = "enUS".to_owned();
    let code = app.selected.code.clone();
    if let Some(product) = app.config.product_mut(&code) {
        product.profile.locale = None;
    }
    running(&mut app, &code);

    let _ = app.update(Message::GameLanguage("deDE".to_owned()));
    assert_eq!(app.config.locale, "deDE");
    assert_eq!(app.config.locale_for(&code), "enUS", "its files are enUS: switching is Modify Install's");
    let _ = app.downloads_section();
}

#[test]
fn a_link_that_is_not_a_web_page_is_not_opened() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;

    let _ = app.update(Message::OpenUrl("file:///home/someone/evil.desktop".to_owned()));

    assert!(app.error.as_ref().unwrap().message.starts_with("not opening file://"));
}

#[test]
fn a_settings_report_keeps_env_flags_and_hides_the_rest() {
    let (mut app, _scratch) = test_app();
    app.dirs = None;
    app.config.battle_net_tweaks.env = [
        ("DXVK_HUD".to_owned(), "fps".to_owned()),
        ("API_TOKEN".to_owned(), "ghp_abcdefghijklmnopqrstuvwxyz0123".to_owned()),
    ]
    .into();

    let sent = app.settings_attachment();

    assert!(sent.contains("DXVK_HUD = \"fps\""), "{sent}");
    assert!(sent.contains("API_TOKEN = \"(hidden)\""), "{sent}");
    assert!(!sent.contains("ghp_"));
}

/// An installer's run on the Game Tools page: started, finished by the
/// user, and the program picked out of what it added, for the game chosen.
#[test]
fn a_companion_is_added_from_what_its_installer_put_in_the_prefix() {
    let (mut app, _scratch) = test_app();
    let drive_c = app.layout.prefix().join("drive_c");
    let exe = drive_c.join("users/steamuser/AppData/Local/Uploader/app-1.2.0/Uploader.exe");
    let _ = app.update(Message::CompanionGamePicked(ProductCode::Forever));
    app.companion_install = Some(CompanionInstall { game: app.companion_target(), stage: CompanionStage::Starting });

    let _ = app.update(Message::CompanionInstallerStarted(Ok(Default::default())));
    assert!(matches!(app.companion_install.as_ref().unwrap().stage, CompanionStage::Running(_)));
    let _ = app.update(Message::CompanionInstallDone);
    let _ = app.update(Message::CompanionCandidates(vec![exe.clone()]));
    let _ = app.companions_screen();
    let _ = app.update(Message::CompanionChosen(exe));

    assert!(app.companion_install.is_none());
    let added = &app.config.companions[0];
    assert_eq!(added.name, "Uploader");
    assert_eq!(added.game, ProductCode::Forever);
    assert_eq!(added.exe, PathBuf::from("users/steamuser/AppData/Local/Uploader/app-1.2.0/Uploader.exe"));
    assert!(!added.start_with_game, "off until asked for");
}

#[test]
fn a_companion_starts_with_its_game_only_when_switched_on_and_leaves_with_remove() {
    let (mut app, _scratch) = test_app();
    let program = app.layout.prefix().join("drive_c/Program Files/Tracker/Tracker.exe");
    let _ = app.update(Message::CompanionPicked(CompanionPick::Program, Some(program.clone())));
    let _ = app.update(Message::CompanionPicked(CompanionPick::Program, Some(program)));
    assert_eq!(app.config.companions.len(), 1, "the same program twice is one entry");

    let _ = app.update(Message::CompanionAutoStart(0, true));
    assert!(app.config.companions[0].start_with_game);
    let _ = app.companions_screen();

    let _ = app.update(Message::CompanionRemove(0));
    assert!(app.config.companions.is_empty());
}

#[test]
fn an_installer_that_would_not_start_ends_the_install_with_its_error() {
    let (mut app, _scratch) = test_app();
    app.companion_install = Some(CompanionInstall { game: ProductCode::Retail, stage: CompanionStage::Starting });
    let _ = app.update(Message::CompanionInstallerStarted(Err("no supported Proton-GE build installed".to_owned().into())));
    assert!(app.companion_install.is_none());
    assert!(app.error.is_some());
}

#[test]
fn a_refused_prefix_move_frees_the_launcher_and_says_why() {
    let (mut app, _scratch) = test_app();
    app.prefix_folder = "/mnt/x/prefixes".to_owned();
    let _ = app.update(Message::MovePrefix);
    assert!(app.prefix_moving && app.locked(), "nothing may start in a prefix on its way");

    let _ = app.update(Message::PrefixPlaced(Err("close these first".to_owned())));
    assert!(!app.prefix_moving && !app.locked());
    assert!(app.error.is_some());
    assert_eq!(app.config.prefix_dir, None);
}

#[test]
fn a_finished_prefix_move_is_saved_and_the_layout_follows_it() {
    let (mut app, scratch) = test_app();
    let to = scratch.path().join("prefixes/lightforge");
    std::fs::create_dir_all(&to).unwrap();
    let from = app.layout.compat_data();
    app.prefix_moving = true;
    app.busy = true;

    let moved = lightforge_core::prefix_move::Moved {
        from,
        to: to.clone(),
        how: lightforge_core::prefix_move::How::Renamed,
    };
    let _ = app.update(Message::PrefixPlaced(Ok(moved)));
    assert_eq!(app.layout.compat_data(), to);
    let saved = Config::load_or_default(&app.dirs.as_ref().unwrap().config_file()).unwrap();
    assert_eq!(saved.prefix_dir.as_ref(), Some(&to));
    assert!(app.prefix_moving, "still working until the old copy is gone");

    let _ = app.update(Message::PrefixReleased(Ok(())));
    assert!(!app.prefix_moving && !app.locked());
    assert!(app.prefix_notice.as_deref().is_some_and(|note| note.starts_with("moved to")));
}

#[test]
fn a_prefix_move_waits_for_setup_to_finish() {
    let (mut app, _scratch) = test_app();
    app.prefix_folder = "/mnt/x/prefixes".to_owned();
    app.setup_running = true;
    let _ = app.update(Message::MovePrefix);
    assert!(!app.prefix_moving);
    assert!(app.error.is_some());
}

#[test]
fn a_failed_battle_net_repair_frees_the_setup_page_and_says_why() {
    let (mut app, _scratch) = test_app();
    let _ = app.update(Message::RepairBattleNet);
    assert!(app.setup_running);

    let _ = app.update(Message::BattleNetRepaired(Err("close these first: Agent.exe".to_owned().into())));
    assert!(!app.setup_running);
    assert!(app.error.is_some());
    assert!(app.repair_notice.is_none());
}

#[test]
fn a_battle_net_repair_waits_for_a_running_setup() {
    let (mut app, _scratch) = test_app();
    app.setup_running = true;
    let _ = app.update(Message::RepairBattleNet);
    assert!(app.error.is_some());
}

fn setup_status(app: &Lightforge, proton: bool, battle_net: bool) -> lightforge_core::setup::Status {
    let mut prefix = lightforge_core::prefix::PrefixStatus::inspect(&app.layout);
    prefix.initialized = true;
    prefix.link = lightforge_core::prefix::LinkState::Correct;
    lightforge_core::setup::Status {
        proton: proton.then(|| lightforge_core::proton::ProtonRelease {
            version: "GE-Proton11-7".into(),
            flavor: lightforge_core::proton::ProtonFlavor::GloriousEggroll,
            source: lightforge_core::proton::ProtonSource::Managed,
            path: PathBuf::from("/tmp/ge"),
            built_at: None,
        }),
        installed: Vec::new(),
        prefix,
        battle_net,
        battle_net_wanted: true,
        thirty_two_bit: true,
    }
}

#[test]
fn an_unfinished_setup_opens_on_play_and_says_what_is_missing() {
    let (mut app, _scratch) = test_app();
    app.splash = None;
    let status = setup_status(&app, false, false);
    let _ = app.update(Message::SetupStatus(Some(Box::new(status))));
    assert_eq!(app.screen, Screen::Dashboard);
    assert_eq!(app.setup_notice.as_deref(), Some("Setup is not finished: Proton-GE, Battle.net missing"));
}

#[test]
fn a_closed_setup_notice_stays_closed_for_the_session() {
    let (mut app, _scratch) = test_app();
    let _ = app.update(Message::SetupStatus(Some(Box::new(setup_status(&app, true, false)))));
    let _ = app.update(Message::SetupNoticeClose);
    let _ = app.update(Message::SetupStatus(Some(Box::new(setup_status(&app, true, false)))));
    assert!(app.setup_notice.is_none());
}

#[test]
fn ignoring_the_setup_notice_turns_it_off_for_good() {
    let (mut app, _scratch) = test_app();
    let _ = app.update(Message::SetupStatus(Some(Box::new(setup_status(&app, true, false)))));
    let _ = app.update(Message::ShowSetupNotice(false));
    assert!(app.setup_notice.is_none());
    assert!(app.config.setup_notice_muted);
}

#[test]
fn a_muted_setup_notice_stays_away_on_the_next_start() {
    let (mut app, _scratch) = test_app();
    app.config.setup_notice_muted = true;
    let _ = app.update(Message::SetupStatus(Some(Box::new(setup_status(&app, true, false)))));
    assert!(app.setup_notice.is_none());
}

#[test]
fn finishing_setup_takes_the_notice_away() {
    let (mut app, _scratch) = test_app();
    let _ = app.update(Message::SetupStatus(Some(Box::new(setup_status(&app, true, false)))));
    assert!(app.setup_notice.is_some());
    let _ = app.update(Message::SetupStatus(Some(Box::new(setup_status(&app, true, true)))));
    assert!(app.setup_notice.is_none());
}

#[test]
fn the_setup_notice_leads_to_the_setup_section() {
    let (mut app, _scratch) = test_app();
    app.splash = None;
    let _ = app.update(Message::SetupStatus(Some(Box::new(setup_status(&app, true, false)))));
    let _ = app.update(Message::SetupNoticeOpen);
    assert!(app.setup_notice.is_none());
    assert_eq!(app.screen, Screen::Settings);
}

#[test]
fn a_deep_scan_that_found_only_an_unreadable_index_still_repairs() {
    let (mut app, _scratch) = test_app();
    let report = lightforge_core::tact::verify::Report {
        damaged_indices: vec!["/games/Data/data/0500000043.idx".into()],
        ..Default::default()
    };
    let _ = app.update(Message::DeepScanned(Box::new(Ok(report))));
    assert!(app.status.contains("1 unreadable index files"), "{}", app.status);
    assert!(app.repairing.is_some());
}

/// Seamless mode, the selected WoW installed and current, Battle.net still
/// signing in: a hand-off waits for it, a direct start does not.
fn seamless_and_playable(registered: bool) -> (Lightforge, tempfile::TempDir, ProductCode) {
    let (mut app, scratch) = test_app();
    app.dirs = None;
    app.queue.clear();
    app.local = Local {
        build_key: Some("abc".to_owned()),
        version: Some("11.2.7.65000".to_owned()),
        executable: Some(PathBuf::from("/nowhere/Wow.exe")),
        store_files: 12,
        standalone: false,
        staged: None,
        portal: None,
    };
    app.config.battle_net_in_background = true;
    app.client_phase = ClientPhase::SigningIn;
    let code = app.selected.code.clone();
    if registered {
        app.installed_versions.insert(code.as_str().to_owned(), "11.2.7.65000".to_owned());
    }
    (app, scratch, code)
}

#[test]
fn in_seamless_mode_play_hands_a_registered_wow_to_battle_net() {
    let (mut app, _scratch, code) = seamless_and_playable(true);
    assert!(matches!(app.action(), ActionState::Play));

    let _ = app.update(Message::Primary);

    assert_eq!(app.launch_after_client, Some((Launch::BattleNet, code)), "it waits for the sign-in, then hands off");
}

#[test]
fn in_seamless_mode_play_starts_a_wow_battle_net_does_not_know_itself() {
    let (mut app, _scratch, _code) = seamless_and_playable(false);

    let _ = app.update(Message::Primary);

    assert_eq!(app.launch_after_client, None);
    assert!(app.busy, "the direct start went ahead");
}

#[test]
fn launch_via_lightforge_starts_the_game_without_battle_net() {
    let (mut app, _scratch, _code) = seamless_and_playable(true);

    let _ = app.update(Message::LaunchViaLightforge);

    assert_eq!(app.launch_after_client, None);
    assert!(app.busy, "the direct start went ahead");
}

fn offerings_with_textures_on_disk(bytes: u64) -> lightforge_core::tact::install::Offerings {
    lightforge_core::tact::install::Offerings {
        remote: lightforge_core::tact::version::Version {
            region: "eu".into(),
            build_config: "8ef148828ac83e009f604e5db1c4eddb".into(),
            cdn_config: "a5bee1bb8d8c1d424b443a4a22437d02".into(),
            key_ring: None,
            build_id: 71427,
            versions_name: "1.60.1.71427".into(),
            product_config: "0d21f2f209a32c57f8c9b838cb35fd0a".into(),
        },
        optional: vec!["Alternate".into(), "HighRes".into(), "Talebound".into()],
        wanted_files: 1_042_087,
        wanted_bytes: 50_573_000_000,
        base_bytes: 0,
        optional_present: vec![("Alternate".into(), 0), ("HighRes".into(), bytes), ("Talebound".into(), 0)],
    }
}

#[test]
fn textures_left_on_disk_are_offered_for_deletion() {
    let (mut app, _scratch) = test_app();
    let _ = app.update(Message::OpenGameSettings);
    let code = app.selected.code.clone();
    let _ = app.update(Message::TexturesFound(code, Box::new(Ok(offerings_with_textures_on_disk(5_782_467_206)))));
    assert_eq!(app.game_settings.as_ref().and_then(|s| s.textures_found), Some(5_782_467_206));
}

#[test]
fn a_store_without_the_textures_shows_no_texture_row() {
    let (mut app, _scratch) = test_app();
    let _ = app.update(Message::OpenGameSettings);
    let code = app.selected.code.clone();
    let _ = app.update(Message::TexturesFound(code, Box::new(Ok(offerings_with_textures_on_disk(0)))));
    assert_eq!(app.game_settings.as_ref().map(|s| s.textures_found), Some(None));
}

#[test]
fn a_texture_plan_for_another_game_is_dropped() {
    let (mut app, _scratch) = test_app();
    let _ = app.update(Message::OpenGameSettings);
    let _ = app.update(Message::DeleteTextures);
    let other = ProductCode::ClassicEra;
    assert_ne!(other, app.selected.code);

    let _ = app.update(Message::OptionalPlanned(other, Err("listing failed".to_owned())));

    let settings = app.game_settings.as_ref().expect("still open");
    assert!(matches!(settings.textures, TexturesStep::Planning));
    assert!(settings.note.is_none());
}

#[test]
fn deleting_textures_holds_the_store_after_the_popup_closes() {
    let (mut app, _scratch) = test_app();
    app.removing_textures = Some(app.selected.code.clone());
    let _ = app.update(Message::CloseGameSettings);
    assert_eq!(app.store_writer(), Some("deleting the textures"));
}

#[test]
fn another_client_joins_the_build_serving_the_prefix() {
    let (mut app, _scratch) = test_app();
    let code = app.selected.code.clone();
    assert_eq!(app.runs_for(Launch::Game, &code), tasks::Runs::Game);
    app.playing.push(Session { code: code.clone(), game: game(4242), slot: 1, stopping: false });
    assert_eq!(app.runs_for(Launch::Game, &code), tasks::Runs::Beside);
}

#[test]
fn a_client_of_another_game_keeps_its_own_pin() {
    let (mut app, _scratch) = test_app();
    let code = app.selected.code.clone();
    app.playing.push(Session { code: ProductCode::ClassicEra, game: game(4242), slot: 1, stopping: false });
    assert_ne!(code, ProductCode::ClassicEra);
    assert_eq!(app.runs_for(Launch::Game, &code), tasks::Runs::Game);
}

#[test]
fn a_failed_addon_pass_runs_again_on_the_next_play() {
    let (mut app, _scratch) = test_app();
    let code = app.selected.code.clone();
    app.addon_auto_done.push(code.clone());
    let _ = app.update(Message::AutoUpdateFinished(code.clone(), Err("curseforge.com: connection refused".into())));
    assert!(!app.addon_auto_done.contains(&code));
}

#[test]
fn a_pass_skipped_for_a_running_game_runs_again_on_the_next_play() {
    let (mut app, _scratch) = test_app();
    let code = app.selected.code.clone();
    app.addon_auto_done.push(code.clone());
    let _ = app.update(Message::AutoUpdateFinished(code.clone(), Ok(addonwork::AutoPass::Skipped)));
    assert!(!app.addon_auto_done.contains(&code));
}

#[test]
fn a_pass_with_an_addon_left_out_is_not_repeated_this_session() {
    let (mut app, _scratch) = test_app();
    let code = app.selected.code.clone();
    app.addon_auto_done.push(code.clone());
    let left_out = lightforge_core::addons::manage::Unavailable {
        name: "Details".into(),
        reason: "the author does not allow third-party downloads".into(),
        website_url: Some("https://www.curseforge.com/wow/addons/details".into()),
        github: None,
    };
    let report = lightforge_core::addons::Report { unavailable: vec![left_out], ..Default::default() };
    let _ = app.update(Message::AutoUpdateFinished(code.clone(), Ok(addonwork::AutoPass::Ran(Box::new(report)))));
    assert!(app.addon_auto_done.contains(&code));
}

#[test]
fn the_update_on_play_switch_is_saved_for_the_cli() {
    let dir = std::env::temp_dir().join(format!("lightforge-updateonplay-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs::with_dirs(dir.join("config"), dir.join("cache"), dir.join("data"));
    std::fs::create_dir_all(dirs.config_dir()).unwrap();
    let (mut app, _scratch) = test_app();
    app.dirs = Some(dirs.clone());
    app.config_error = None;

    let _ = app.update(Message::UpdateOnPlay(true));

    assert!(Config::load_or_default(&dirs.config_file()).unwrap().update_on_play);
    let _ = std::fs::remove_dir_all(&dir);
}

fn search_reply(query: &str) -> Box<addonwork::SearchOutcome> {
    Box::new(addonwork::SearchOutcome { query: query.to_owned(), problems: vec!["late".to_owned()], ..Default::default() })
}

#[test]
fn a_search_reply_for_an_older_query_runs_the_newer_one() {
    let (mut app, _scratch) = test_app();
    app.addon_tab = AddonTab::Browse;
    app.search_input = "bigwigs".to_owned();
    app.searching = true;

    let _ = app.update(Message::SearchDone(app.selected.code.clone(), search_reply("big")));

    assert!(app.search.problems.is_empty(), "the old reply is not shown");
    assert!(app.searching, "the typed query was asked");
}

#[test]
fn a_search_reply_for_another_game_is_not_shown() {
    let (mut app, _scratch) = test_app();
    app.addon_tab = AddonTab::Browse;
    let other = ProductCode::ClassicEra;
    assert_ne!(other, app.selected.code);

    let _ = app.update(Message::SearchDone(other, search_reply("")));

    assert!(app.search.problems.is_empty());
}

#[test]
fn an_older_refresh_landing_last_is_dropped() {
    let (mut app, _scratch) = test_app();
    let code = app.selected.code.clone();
    let answer = |version: &str| {
        Box::new(tasks::Refreshed {
            local: lightforge_core::state::Local { version: Some(version.to_owned()), ..Default::default() },
            remote: None,
            bgdl: None,
            offline: None,
        })
    };
    let _ = app.reload(code.clone());
    let older = app.refreshes;
    let _ = app.reload(code.clone());
    let newer = app.refreshes;

    let _ = app.update(Message::Refreshed(code.clone(), newer, answer("1.15.9.70000")));
    let _ = app.update(Message::Refreshed(code, older, answer("1.15.8.60000")));
    assert_eq!(app.local.version.as_deref(), Some("1.15.9.70000"));
}

fn wow_account(name: &str, region: &str) -> WowAccount {
    WowAccount { name: name.into(), region: region.into() }
}

#[test]
fn the_own_sign_in_stays_off_until_its_warning_is_accepted() {
    let (mut app, _scratch) = test_app();
    let _ = app.update(Message::OwnLogin(true));
    assert!(matches!(app.top_dialog(), Some(Dialog::OwnLoginRisk)));
    assert!(!app.config.own_login);
    let _ = app.update(Message::OwnLoginDecline);
    assert!(app.top_dialog().is_none() && !app.config.own_login);

    let _ = app.update(Message::OwnLogin(true));
    let _ = app.update(Message::OwnLoginAccept);
    assert!(app.top_dialog().is_none() && app.config.own_login);
}

#[test]
fn switching_the_own_sign_in_off_forgets_the_accounts() {
    let (mut app, _scratch) = test_app();
    app.config.own_login = true;
    app.config.wow_accounts = vec![wow_account("WoW1", "EU"), wow_account("WoW2", "EU")];
    let _ = app.update(Message::WowAccountPicked(wow_account("WoW2", "EU")));
    assert!(app.config.products.iter().any(|p| p.profile.wow_account.is_some()));

    let _ = app.update(Message::OwnLogin(false));
    assert!(!app.config.own_login && app.config.wow_accounts.is_empty());
    assert!(app.config.products.iter().all(|p| p.profile.wow_account.is_none()));
}

#[test]
fn an_answer_to_a_cancelled_sign_in_changes_nothing() {
    let (mut app, _scratch) = test_app();
    app.config.own_login = true;
    let _ = app.update(Message::AccountSignIn(lightforge_bnet::Method::DefaultBrowser));
    let _ = app.update(Message::AccountSignInCancel);
    let _ = app.update(Message::AccountSignedIn(Ok(())));
    assert!(matches!(app.account, Account::Checking));
}

/// Signed in with the accounts a real one had: two in the EU, one for PTR.
fn signed_in_app() -> (Lightforge, tempfile::TempDir) {
    let (mut app, scratch) = test_app();
    app.config.own_login = true;
    app.account = Account::SignedIn;
    app.config.wow_accounts = vec![wow_account("WoW1", "EU"), wow_account("WoW2", "EU"), wow_account("WoW1", "PTR")];
    (app, scratch)
}

#[test]
fn the_account_picker_offers_only_what_the_game_can_use() {
    let (mut app, _scratch) = signed_in_app();
    app.config.wow_accounts.push(wow_account("WoW1", "US"));
    app.local.portal = Some(lightforge_core::portal::Portal::Eu);
    let (accounts, picked) = app.account_picker().unwrap();
    assert_eq!(accounts, [wow_account("WoW1", "EU"), wow_account("WoW2", "EU")]);
    assert!(picked.is_none());

    app.config.wow_accounts.remove(1);
    assert!(app.account_picker().is_none(), "one left is no choice");
    app.config.own_login = false;
    assert!(app.account_picker().is_none());
}

#[test]
fn play_signs_in_on_the_picked_account_and_never_guesses() {
    let (mut app, _scratch) = signed_in_app();
    let retail = ProductCode::Retail;
    assert!(app.login_for(&retail).is_err());
    let _ = app.preflight_for(Launch::Game, retail.clone());
    assert!(app.error.is_some() && !app.busy, "nothing starts before the account is picked");

    app.config.product_mut(&retail).unwrap().profile.wow_account = Some(wow_account("WoW2", "EU"));
    assert_eq!(app.login_for(&retail), Ok(Some(wow_account("WoW2", "EU"))));
    assert_eq!(app.login_for(&ProductCode::Ptr), Ok(Some(wow_account("WoW1", "PTR"))));
}

#[test]
fn play_leaves_the_login_to_the_game_when_nobody_is_signed_in() {
    let (mut app, _scratch) = signed_in_app();
    app.account = Account::SignedOut;
    assert_eq!(app.login_for(&ProductCode::Retail), Ok(None));
}

#[test]
fn an_account_already_playing_is_not_signed_in_twice() {
    let (mut app, _scratch) = signed_in_app();
    let retail = ProductCode::Retail;
    app.config.product_mut(&retail).unwrap().profile.wow_account = Some(wow_account("WoW1", "EU"));
    app.playing.push(Session { code: retail.clone(), game: game(1), slot: 1, stopping: false });
    assert_eq!(app.login_for(&retail), Ok(None));
}

#[test]
fn the_own_sign_in_switches_seamless_mode_off() {
    let (mut app, _scratch) = test_app();
    app.config.battle_net_in_background = true;
    let _ = app.update(Message::OwnLogin(true));
    assert!(app.config.battle_net_in_background, "not before the warning is accepted");
    let _ = app.update(Message::OwnLoginAccept);
    assert!(app.config.own_login && !app.config.battle_net_in_background);
    assert!(app.mode_restart.is_none());
}

#[test]
fn a_game_that_could_not_be_signed_in_still_runs_and_says_why() {
    let (mut app, _scratch) = signed_in_app();
    app.launching = Some(ProductCode::Retail);
    let up = tasks::Started::Up {
        game: game(1),
        generation: 1,
        slot: 1,
        not_signed_in: Some("the keyring is locked".into()),
    };
    let _ = app.update(Message::GameStarted(Ok(up)));
    assert!(app.session(&ProductCode::Retail).is_some());
    assert!(app.error.as_ref().unwrap().message.contains("the keyring is locked"));
}

#[test]
fn the_sign_in_is_renewed_only_while_signed_in_and_not_playing() {
    let (mut app, _scratch) = signed_in_app();
    assert_eq!(app.update(Message::AccountRefresh).units(), 1);
    app.launching = Some(ProductCode::Retail);
    assert_eq!(app.update(Message::AccountRefresh).units(), 0);
    app.launching = None;
    app.account = Account::SignedOut;
    assert_eq!(app.update(Message::AccountRefresh).units(), 0);
}

#[test]
fn a_first_sign_in_offers_to_uninstall_the_client() {
    let (mut app, _scratch) = test_app();
    app.config.own_login = true;
    app.setup = Some(setup_status(&app, true, true));
    let _ = app.update(Message::AccountSignIn(lightforge_bnet::Method::DefaultBrowser));
    let _ = app.update(Message::AccountSignedIn(Err("cancelled".into())));
    assert!(app.uninstall_client_dialog.is_none(), "a failed sign-in still needs the client");

    let _ = app.update(Message::AccountSignIn(lightforge_bnet::Method::DefaultBrowser));
    let _ = app.update(Message::AccountSignedIn(Ok(())));
    assert!(matches!(app.top_dialog(), Some(Dialog::UninstallClient(_))));
    let _ = app.update(Message::UninstallClientDismiss);
    assert!(app.top_dialog().is_none() && !app.config.battle_net_declined);
}

#[test]
fn no_client_means_no_question_about_it() {
    let (mut app, _scratch) = test_app();
    app.config.own_login = true;
    app.setup = Some(setup_status(&app, true, false));
    let _ = app.update(Message::AccountSignIn(lightforge_bnet::Method::DefaultBrowser));
    let _ = app.update(Message::AccountSignedIn(Ok(())));
    assert!(app.uninstall_client_dialog.is_none());
}

#[test]
fn the_uninstall_offer_names_the_games_it_strands() {
    let (mut app, _scratch) = signed_in_app();
    app.config.products.push(lightforge_core::Product::new("rtro".to_owned().into(), "Blizzard Arcade Collection"));
    for code in ["rtro", "wow"] {
        app.installed_versions.insert(code.to_owned(), "1.0".to_owned());
    }
    let _ = app.update(Message::AskUninstallClient);
    assert_eq!(app.uninstall_client_dialog.as_ref().unwrap().games, ["Blizzard Arcade Collection"]);
}

#[test]
fn an_uninstall_under_way_cannot_be_dismissed_and_holds_the_store() {
    let (mut app, _scratch) = signed_in_app();
    let _ = app.update(Message::AskUninstallClient);
    let _ = app.update(Message::UninstallClientConfirm);
    let _ = app.update(Message::UninstallClientDismiss);
    assert!(app.uninstall_client_dialog.is_some());
    assert!(app.store_writer().is_some());

    let _ = app.update(Message::ClientUninstalled(Ok(2_000_000_000)));
    assert!(app.uninstall_client_dialog.is_none());
    assert!(app.config.battle_net_declined, "setup does not ask for it back");
}

#[test]
fn a_failed_uninstall_keeps_the_client_wanted() {
    let (mut app, _scratch) = signed_in_app();
    let _ = app.update(Message::AskUninstallClient);
    let _ = app.update(Message::UninstallClientConfirm);
    let _ = app.update(Message::ClientUninstalled(Err("Wow.exe is running".into())));
    assert!(app.uninstall_client_dialog.is_none() && app.error.is_some());
    assert!(!app.config.battle_net_declined);
}

#[test]
fn the_clients_settings_go_while_the_own_sign_in_is_on() {
    let (mut app, _scratch) = test_app();
    assert!(app.settings_tabs().any(|tab| tab == SettingsTab::BattleNet));
    app.config.own_login = true;
    assert!(app.settings_tabs().all(|tab| tab != SettingsTab::BattleNet));
    assert!(app.settings_tabs().any(|tab| tab == SettingsTab::Account));
}

#[test]
fn the_games_read_from_the_account_are_kept_until_sign_out() {
    let (mut app, _scratch) = signed_in_app();
    let _ = app.update(Message::AccountRead);
    let games = tasks::AccountGames { wow_accounts: Vec::new(), owned: vec!["Fen".into()] };
    let _ = app.update(Message::AccountsRead(Ok(Some(games))));
    assert_eq!(app.config.owned_games, Some(vec!["Fen".to_owned()]));

    let _ = app.update(Message::AccountSignOut);
    assert_eq!(app.config.owned_games, None);
}

#[test]
fn battle_net_is_asked_before_the_download_of_a_paid_game_the_account_does_not_list() {
    let (mut app, _scratch) = signed_in_app();
    let code = |code: &str| ProductCode::from(code.to_owned());
    app.config.owned_games = Some(vec!["OSI".into()]);
    assert!(app.may_not_own(&code("fenris")));
    assert!(!app.may_not_own(&code("osi")) && !app.may_not_own(&code("hsb")) && !app.may_not_own(&ProductCode::Retail));
    app.client_up = true;
    assert!(!app.may_not_own(&code("fenris")), "asking would sign the client out");
}

#[test]
fn a_game_under_two_codes_is_listed_once_as_the_one_already_added() {
    let (mut app, _scratch) = test_app();
    let entry = |code: &str| {
        let code = ProductCode::from(code.to_owned());
        CatalogEntry {
            label: "Hearthstone".into(),
            line: code.line(),
            branch: code.branch(),
            kind: Kind::HandOff,
            code,
        }
    };
    app.catalog = Catalog::with(["hsb", "hs_beta"].map(entry));
    let listed = |app: &Lightforge| -> Vec<String> {
        app.other_games().iter().filter(|e| e.label == "Hearthstone").map(|e| e.code.to_string()).collect()
    };
    assert_eq!(listed(&app), ["hsb"]);
    let _ = app.update(Message::AddProduct(ProductCode::from("hs_beta".to_owned())));
    assert_eq!(listed(&app), ["hs_beta"]);
}

/// Signed in, with a catalogue that has Game Pass games in it.
fn games_app() -> (Lightforge, tempfile::TempDir) {
    let (mut app, scratch) = signed_in_app();
    let json = r#"{"schema": 2,
        "products": {"osi": {"label": "Diablo II: Resurrected", "game_pass": true}},
        "unsupported": {"aqua": {"label": "Avowed", "game_pass": true}, "W2": {"label": "Warcraft II"}}}"#;
    app.manifest = Some(Arc::new(Manifest::parse(json.as_bytes()).unwrap()));
    app.refresh_catalog();
    app.config.owned_games = Some(vec!["WoW".into(), "OSI".into()]);
    (app, scratch)
}

fn codes(games: &[crate::view::games::Listed]) -> Vec<&str> {
    games.iter().map(|game| game.code.as_str()).collect()
}

#[test]
fn the_games_page_keeps_what_lightforge_cannot_install_apart() {
    let (app, _scratch) = games_app();
    let games = app.games();
    assert!(codes(&games.warcraft).contains(&"wow"));
    assert_eq!(codes(&games.others)[0], "osi", "owned first");
    let blocked = codes(&games.blocked);
    assert!(["aqua", "W2"].iter().all(|code| blocked.contains(code)));
    assert!(games.others.iter().all(|game| game.blocked.is_none()));
}

#[test]
fn the_games_page_narrows_to_the_account_and_to_game_pass() {
    let (mut app, _scratch) = games_app();
    let _ = app.update(Message::GamesFilter(GamesFilter::Mine));
    let games = app.games();
    assert!(codes(&games.warcraft).contains(&"wow"));
    assert_eq!((codes(&games.others), codes(&games.blocked)), (vec!["osi"], vec![]));

    let _ = app.update(Message::GamesFilter(GamesFilter::GamePass));
    let games = app.games();
    assert!(games.warcraft.is_empty());
    assert_eq!((codes(&games.others), codes(&games.blocked)), (vec!["osi"], vec!["aqua"]));
}

#[test]
fn battle_net_keeps_its_own_games_on_the_games_page() {
    let (mut app, _scratch) = games_app();
    app.config.own_login = false;
    app.config.battle_net_declined = false;
    app.refresh_catalog();
    assert!(codes(&app.games().others).contains(&"pro"));
    app.config.battle_net_declined = true;
    assert!(app.games().others.is_empty());
}

fn osi() -> ProductCode {
    ProductCode::from("osi".to_owned())
}

fn w1r() -> ProductCode {
    ProductCode::from("w1r".to_owned())
}

#[test]
fn warcraft_1_is_ours_only_while_lightforge_signs_in_itself() {
    let (mut app, _scratch) = signed_in_app();
    assert_eq!(app.kind_of(&w1r()), Kind::Standalone);
    app.config.own_login = false;
    assert_eq!(app.kind_of(&w1r()), Kind::HandOff);
    app.config.own_login = true;
    assert_eq!(app.kind_of(&ProductCode::Retail), Kind::Managed);
}

#[test]
fn a_hearthstone_tile_from_battle_net_becomes_ours_with_the_switch() {
    let (mut app, _scratch) = signed_in_app();
    let code = |code: &str| ProductCode::from(code.to_owned());
    app.config.own_login = false;
    app.known_codes = vec!["hs_beta".into()];
    let json = r#"{"schema": 2, "products": {"hs_beta": {"label": "Hearthstone"}, "hsb": {"label": "Hearthstone"}}}"#;
    app.manifest = Some(Arc::new(Manifest::parse(json.as_bytes()).unwrap()));
    app.refresh_catalog();
    let _ = app.update(Message::AddProduct(code("hs_beta")));
    app.selected = Choice { code: code("hs_beta"), label: "Hearthstone".into() };

    let _ = app.update(Message::OwnLoginAccept);
    assert_eq!(app.selected.code, code("hsb"));
    assert_eq!(app.kind_of(&app.selected.code), Kind::Standalone);
    assert!(app.choices.iter().any(|c| c.code == code("hsb")) && !app.choices.iter().any(|c| c.code == code("hs_beta")));
    assert!(app.catalog.get(&code("hsb")).is_some() && app.catalog.get(&code("hs_beta")).is_none());
    assert_eq!(app.catalog.line_of(&code("hsb")), code("hsb").line(), "the tile's icon is looked up by its line");
}

#[test]
fn warcraft_1_does_not_start_signed_out() {
    let (mut app, _scratch) = signed_in_app();
    let _ = app.update(Message::AddProduct(w1r()));
    app.selected = Choice { code: w1r(), label: "Warcraft I: Remastered".into() };
    app.account = Account::SignedOut;
    let _ = app.preflight(Launch::Game);
    assert!(!app.busy);
    assert!(app.error.as_ref().unwrap().message.contains("sign in under Settings"));

    app.account = Account::SignedIn;
    assert!(matches!(app.sign_in_for(&w1r()), Ok(Some(tasks::Login::Standalone))));
}

#[test]
fn warcraft_1_installs_beside_world_of_warcraft_not_into_it() {
    let (app, _scratch) = signed_in_app();
    let targets = app.install_targets(&w1r());
    assert!(targets.iter().all(|t| t.install.ends_with("Warcraft I Remastered") && !t.shares));
}

#[tokio::test]
async fn giving_up_or_removing_a_standalone_game_leaves_world_of_warcraft_alone() {
    let (app, _scratch) = signed_in_app();
    let wow = app.layout.wow_install(&ProductCode::Retail).join("Data/data/data.000");
    for (code, remove) in [(w1r(), true), (w1r(), false), (osi(), true), (osi(), false)] {
        let ours = app.layout.game_exe(&code);
        for file in [&wow, &ours] {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, b"1234").unwrap();
        }
        let (config, layout) = (app.config.clone(), app.layout.clone());
        let freed = match remove {
            true => tasks::uninstall(config, None, layout, code, Arc::default()).await.unwrap(),
            false => tasks::discard_download(config, None, layout, code, Default::default()).await.unwrap(),
        };
        assert_eq!(freed, 4);
        assert!(!ours.exists() && wow.exists());
    }
}

#[test]
fn a_drive_with_warcraft_1_on_it_is_not_dropped() {
    let (mut app, _scratch) = signed_in_app();
    let mut second = app.config.libraries[0].clone();
    second.id = "second".into();
    second.is_default = false;
    second.games = app.layout.root().join("second");
    std::fs::create_dir_all(second.games.join("Warcraft I Remastered")).unwrap();
    app.config.libraries.push(second);
    assert!(app.remove_drive("second").unwrap_err().contains("Warcraft I Remastered"));
}

#[test]
fn warcraft_1s_page_menu_and_settings_draw() {
    let (mut app, _scratch) = signed_in_app();
    app.selected = Choice { code: w1r(), label: "Warcraft I: Remastered".into() };
    app.local = Local { version: Some("1.0.0.2762".into()), standalone: true, ..Local::default() };
    let _ = app.update(Message::OpenGameSettings);
    let _ = app.dashboard();
    let _ = app.gear_menu();
    let _ = app.game_settings_card(app.game_settings.as_ref().unwrap());
}

#[tokio::test]
async fn a_deep_scan_of_diablo_2_reads_its_own_store() {
    let (app, _scratch) = signed_in_app();
    let (tx, _rx) = tokio::sync::watch::channel(Default::default());
    let error = tasks::deep_scan(app.layout.clone(), osi(), Cancel::new(), tx).await.unwrap_err();
    assert!(error.contains("Diablo II Resurrected"), "{error}");
}

#[test]
fn scan_and_repair_reads_diablo_2s_store_and_only_downloads_warcraft_1() {
    let (mut app, _scratch) = signed_in_app();
    app.selected = Choice { code: osi(), label: "Diablo II: Resurrected".into() };
    let _ = app.update(Message::ScanAndRepair);
    assert!(app.scanning && app.queue.is_empty());

    let (mut app, _scratch) = signed_in_app();
    app.selected = Choice { code: w1r(), label: "Warcraft I: Remastered".into() };
    let _ = app.update(Message::ScanAndRepair);
    assert!(!app.scanning && app.queue.len() == 1);
}

fn art_named(name: &str) -> Art {
    let asset = |slot: &str| lightforge_core::assets::Asset { path: format!("/cache/{name}-{slot}").into(), fetched: false, height: None };
    Art {
        branding: lightforge_core::assets::Branding {
            label: name.to_owned(),
            logo: asset("logo"),
            background: asset("background"),
            icon: None,
        },
        logo: art::placeholder(),
        logo_aspect: 1.0,
        logo_ink: 1.0,
        background: art::placeholder(),
    }
}

/// The app on Retail with its art up, and Classic Era to switch to.
fn app_with_two_games() -> (Lightforge, tempfile::TempDir, Choice, Choice) {
    let (mut app, scratch) = test_app();
    let choice = |code: &str| Choice { code: ProductCode::from(code.to_owned()), label: code.to_owned() };
    let (retail, era) = (choice("wow"), choice("wow_classic_era"));
    app.choices = vec![retail.clone(), era.clone()];
    app.selected = retail.clone();
    app.branding = Some(art_named("retail"));
    (app, scratch, retail, era)
}

#[test]
fn the_old_art_stays_until_the_next_games_is_read() {
    let (mut app, _scratch, _, era) = app_with_two_games();
    let _ = app.select(era.clone());
    let fade = app.art_fade.as_ref().unwrap();
    assert_eq!(fade.from.as_ref().unwrap().branding.label, "retail");
    assert!(fade.began.is_none());

    let themed = tasks::Themed { branding: Some(art_named("era")), ..Default::default() };
    let _ = app.update(Message::CachedTheme(era.code, Box::new(themed)));
    let fade = app.art_fade.as_ref().unwrap();
    assert_eq!(fade.from.as_ref().unwrap().branding.label, "retail");
    assert!(fade.began.is_some());
    assert_eq!(app.branding.as_ref().unwrap().branding.label, "era");
}

#[test]
fn a_finished_fade_lets_go_of_the_old_art() {
    let (mut app, _scratch, _, _) = app_with_two_games();
    app.show_art(Some(art_named("era")));
    let _ = app.update(Message::ArtFrame);
    assert!(app.art_fade.is_some());
    app.art_fade.as_mut().unwrap().began = Instant::now().checked_sub(ART_FADE);
    let _ = app.update(Message::ArtFrame);
    assert!(app.art_fade.is_none());
}

#[test]
fn an_unreachable_catalogue_keeps_the_cached_art() {
    let (mut app, _scratch, retail, _) = app_with_two_games();
    let _ = app.update(Message::Themed(retail.code, Box::default()));
    assert!(app.branding.is_some());
}

#[test]
fn returning_to_a_game_shows_its_last_state_at_once() {
    let (mut app, _scratch, retail, era) = app_with_two_games();
    let refreshed = tasks::Refreshed {
        local: lightforge_core::state::Local { version: Some("11.2.7.65000".to_owned()), ..Default::default() },
        remote: None,
        bgdl: None,
        offline: None,
    };
    let _ = app.update(Message::Refreshed(retail.code.clone(), app.refreshes, Box::new(refreshed)));
    let _ = app.select(era);
    assert_eq!(app.local.version, None);
    let _ = app.select(retail);
    assert_eq!(app.local.version.as_deref(), Some("11.2.7.65000"));
}

#[test]
fn a_version_check_does_not_talk_over_a_launch() {
    let (mut app, _scratch, retail, _) = app_with_two_games();
    app.launching = Some(retail.code.clone());
    app.status = "pre-flight…".to_owned();
    let refreshed = tasks::Refreshed {
        local: lightforge_core::state::Local::default(),
        remote: None,
        bgdl: None,
        offline: Some("no route".to_owned()),
    };
    let _ = app.update(Message::Refreshed(retail.code, app.refreshes, Box::new(refreshed)));
    assert_eq!(app.status, "pre-flight…");
}

#[test]
fn signing_out_leaves_the_filter_that_goes_with_it() {
    let (mut app, _scratch) = test_app();
    app.games_filter = GamesFilter::Mine;
    let _ = app.update(Message::AccountSignOut);
    assert!(app.games_filter == GamesFilter::All);
}

#[test]
fn versions_sharing_their_art_do_not_fade() {
    let (mut app, _scratch, _, era) = app_with_two_games();
    let _ = app.select(era);
    app.show_art(Some(art_named("retail")));
    assert!(app.art_fade.is_none() && app.branding.is_some());
}
