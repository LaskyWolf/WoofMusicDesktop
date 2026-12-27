//! `App::new`: the app as it starts, with the saved queue and the dev aids.

use crate::*;

impl App {
    pub(crate) fn new() -> (Self, Task<Message>) {
        let services = Services::new();
        let settings = settings::State::new(&services);
        let stack = start_stack(&settings);
        let mut app = Self::fresh(&services, settings, stack);
        if let Some(path) = BlockList::default_path() {
            BlockList::set_shared(BlockList::load(&path));
        }
        app.restore_queue();
        app.player.queue.is_repeat_on = app.defaults.repeat;
        app.open_dev_cards();
        app.board = board::Board::saved(app.defaults.board.as_deref());
        app.start_dev_look();
        app.speed.show_rates = app.defaults.podcast_speeds.clone();
        let time_bent = app.note_time_bent();
        if let Some(player) = &services.player {
            player.set_volume(app.defaults.volume);
            player.set_equalizer(app.defaults.equalizer());
        }
        let search = app.start_search();
        let enter = app.enter();
        let restored = app.song_changed();
        let panel = app.start_panel();
        let panel = app.show_panel(panel);
        let popover = app.start_popover();
        let popover = app.show_popover(popover);
        if std::env::var("WOOF_PANEL").is_ok_and(|panel| panel == "edit") {
            let _ = app.update_board(board::Msg::Edit);
        }
        let saved = downloads::downloads::load(&services);
        let stats = app.settings.stats(&services);
        let menu = app.dev_menu_later();
        (
            app,
            Task::batch([
                // Home loads once the saved session is back, so it is the account's Home.
                Task::perform(services.clone().restore(), Message::SessionReady),
                Task::future(services.trim_covers()).discard(),
                enter,
                restored,
                time_bent,
                panel,
                popover,
                search,
                dev_scroll(),
                snapshot_task(),
                media_controls::attach(),
                saved,
                settings::load(),
                settings::check_update(true),
                sync::sync::load_code(),
                stats,
                recap::dev_open(),
                backdrop::apply(),
                menu,
                iced::system::theme().map(Message::SystemTheme),
            ]),
        )
    }

    /// Every part of the app at its start, before anything saved is restored.
    fn fresh(services: &Arc<Services>, settings: settings::State, stack: Vec<Entry>) -> Self {
        Self {
            profiles: Registry::load(),
            switching: false,
            panels: dock::Panels::default(),
            popovers: popover::Popovers::default(),
            view: player::View::default(),
            board: board::Board::default(),
            tabs: Glide::at(dock::tab_index(&stack[0].route).unwrap_or(0) as f32),
            tab_pop: None,
            pages_slide: false,
            heard_first: None,
            heard_moved: None,
            speed_dial: None,
            services: services.clone(),
            maximized: false,
            zoom: 1.0,
            stack,
            home: home::Home::default(),
            crate_dig: crate_dig::Game::default(),
            videos: videos::Videos::default(),
            offline_title: Glide::at(0.0),
            explore: None,
            releases: releases::State::default(),
            // Dev aid: WOOF_FAMILY=Pop opens Explore with that family chosen.
            explore_family: std::env::var("WOOF_FAMILY").ok(),
            details: HashMap::new(),
            search: search::State::default(),
            covers: HashMap::new(),
            missing_covers: HashSet::new(),
            loading_covers: HashSet::new(),
            library: None,
            library_filter: None,
            shelves: library::State::new(),
            syncing: false,
            player: Player::default(),
            // Dev aid: WOOF_NOW_PLAYING=1 opens the full player once a song plays.
            now_playing: std::env::var("WOOF_NOW_PLAYING").is_ok(),
            lyrics: None,
            queue_list: virtual_list::State::default(),
            queue_drag: None,
            artwork: None,
            colors: now_playing::Colors::default(),
            wash: wash::Wash::default(),
            song_fonts: Default::default(),
            page_cover: Default::default(),
            animated: Default::default(),
            platter: None,
            touch: crate::dock::Touch::REST,
            plays: PlaybackStateService::default(),
            report: None,
            feeds: feeds::Feeds::default(),
            profile: recap::Profile::default(),
            studio: None,
            together: together::Room::default(),
            comments: comments::comments::Comments::default(),
            transitions: services
                .player
                .clone()
                .map(|player| Transitions::new(player, transition_settings())),
            // Dev aid: WOOF_SIGNED_IN=1 shows the signed-in pages without a session.
            sessions: 0,
            session: if std::env::var("WOOF_SIGNED_IN").is_ok() {
                Session::SignedIn(None)
            } else {
                Session::Guest
            },
            sign_in_error: None,
            cookie_header: String::new(),
            downloads: downloads::downloads::Downloads::default(),
            menu: None,
            right_click: Point::ORIGIN,
            press: Point::ORIGIN,
            window: dev_size().unwrap_or(WINDOW_SIZE),
            liked: HashSet::new(),
            notice: None,
            defaults: PlayerDefaults::default_path()
                .map(|path| PlayerDefaults::load(&path))
                .unwrap_or_default(),
            speed: PlaybackSpeed::default(),
            sleep: SleepTimer::default(),
            song_end: None,
            skip: skip_glyph::Skip::default(),
            looks: looks::Looks::default(),
            sponsor: SponsorBlock::default(),
            saved_queue: SavedQueue::default(),
            episodes: EpisodePlaybackStore::default_path()
                .map(|path| EpisodePlaybackStore::load(&path))
                .unwrap_or_default(),
            playlist_edit: playlist_edit::State::default(),
            collections: collections::State::default(),
            link_request: 0,
            lyrics_extras: lyrics::State::new(services),
            stream_volume: None,
            muted_from: None,
            settings,
            sync: sync::sync::State::load(),
            devices: devices::Devices::new(base_dir().map(|dir| dir.join("device_id"))),
            welcome: welcome::Welcome::first(),
        }
    }

    /// Swift `restoreQueueIfNeeded`: back on the last song, not playing.
    /// WOOF_MENU restores it too, for the menu on a profile without network.
    fn restore_queue(&mut self) {
        if (self.settings.prefs.persist_queue || std::env::var("WOOF_MENU").is_ok())
            && let Some(saved) = SavedQueue::default_path().map(|path| SavedQueue::load(&path))
            && let Some(queue) = Queue::restored(&saved)
        {
            self.player.queue = queue;
            self.saved_queue = saved;
        }
    }

    /// Dev aids: WOOF_NOW_PLAYING=1 opens the full player; WOOF_LYRICS=1 and
    /// WOOF_COMMENTS=1 open that card.
    fn open_dev_cards(&mut self) {
        if self.now_playing {
            self.view = player::View::open();
        }
        for (name, card) in [
            ("WOOF_LYRICS", player::Card::Lyrics),
            ("WOOF_COMMENTS", player::Card::Comments),
        ] {
            if std::env::var(name).is_ok() {
                self.view.card = card;
                self.view.open_top(true);
            }
        }
    }

    /// Dev aid: WOOF_LOOK=cover|bloom|sleep starts that player look;
    /// sleep:5 starts the night sky 5 s in, sleep:-12 12 s before the end.
    fn start_dev_look(&mut self) {
        match std::env::var("WOOF_LOOK").as_deref() {
            // cover:0.4 is 0.4 s into the opening when the snapshot is taken.
            Ok(look) if look.starts_with("cover") => self.looks.open_cover(dev_cover_opened(look)),
            Ok("bloom") => self.looks.bloom_start(Instant::now()),
            Ok(look) if look.starts_with("sleep:-") => {
                let left: f32 = look["sleep:-".len()..].parse().unwrap_or(5.0);
                let now = Instant::now();
                self.sleep
                    .start(1, now - Duration::from_secs_f32(60.0 - left));
            }
            Ok(look) if look.starts_with("sleep") => {
                let into = look.strip_prefix("sleep:").and_then(|s| s.parse().ok());
                let ended = Instant::now() - Duration::from_secs_f32(into.unwrap_or(0.0));
                self.looks.slept(ended, "Sweet dreams");
            }
            _ => {}
        }
    }

    /// Dev aid: WOOF_SEARCH=query searches at start; WOOF_TYPE=query only
    /// types it. Otherwise the link the app was opened with, if any.
    fn start_search(&mut self) -> Task<Message> {
        match (std::env::var("WOOF_SEARCH"), std::env::var("WOOF_TYPE")) {
            (Ok(query), _) => {
                self.search.query = query;
                Task::done(Message::Search(search::Msg::Submit))
            }
            (_, Ok(query)) => Task::done(Message::Search(search::Msg::Input(query))),
            _ => links::launched().map_or(Task::none(), |opened| {
                Task::done(Message::OpenLink(opened.link))
            }),
        }
    }

    /// Dev aid: WOOF_MENU opens the playing song's menu once the window is
    /// up and the session back.
    fn dev_menu_later(&self) -> Task<Message> {
        if self.player.song().is_some() && std::env::var("WOOF_MENU").is_ok() {
            Task::future(tokio::time::sleep(Duration::from_secs(2))).then(|_| dev_menu())
        } else {
            Task::none()
        }
    }
}

/// The start page, and the dev route over it or in its place.
fn start_stack(settings: &settings::State) -> Vec<Entry> {
    let mut stack = vec![Entry {
        route: settings.start_route(),
        offset: 0.0,
    }];
    match dev_route() {
        Some(route) if route.key().is_none() => stack[0].route = route,
        Some(route) => stack.push(Entry { route, offset: 0.0 }),
        None => {}
    }
    stack
}

/// When the cover look opened, for WOOF_LOOK=cover:0.4 with a snapshot delay.
fn dev_cover_opened(look: &str) -> Instant {
    let into = look.strip_prefix("cover:").and_then(|s| s.parse().ok());
    let shot = std::env::var("WOOF_SNAPSHOT_DELAY")
        .ok()
        .and_then(|ms| ms.parse().ok())
        .map(Duration::from_millis);
    match (into, shot) {
        (Some(into), Some(shot)) => Instant::now() + shot - Duration::from_secs_f32(into),
        _ => Instant::now(),
    }
}

/// Dev aid: WOOF_SCROLL=px scrolls the page once it has loaded.
fn dev_scroll() -> Task<Message> {
    match std::env::var("WOOF_SCROLL")
        .ok()
        .and_then(|v| v.parse().ok())
    {
        Some(offset) => {
            Task::future(tokio::time::sleep(Duration::from_secs(10))).then(move |_| {
                // scroll_to moves the page without its on_scroll: report it too.
                Task::batch([
                    scroll_page_to(offset),
                    Task::done(Message::PageScrolled(offset)),
                ])
            })
        }
        None => Task::none(),
    }
}
