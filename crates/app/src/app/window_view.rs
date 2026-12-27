//! `App::view` and `App::page`: the window's layers and the page on screen.

use iced::widget::Stack;

use crate::*;

impl App {
    pub(crate) fn view(&self) -> Element<'_, Message> {
        // Every glass surface built below catches the press's light.
        glass::set_glow(self.glow());
        // How much of the window the player fills. It covers the page once
        // it's all of it.
        let grown = if self.player.song().is_some() {
            self.view.grown()
        } else {
            0.0
        };
        let covered = self.player_covers();
        // Bottom to top: the page, its bar, the panels, the player, the
        // dock, the window's buttons.
        let mut layers = stack![Space::new().width(Length::Fill).height(Length::Fill)];
        if !covered {
            layers = self.page_layers(layers);
        }
        let dock = self.dock();
        // One layer each, empty when unused: a layer coming or going below
        // the dock would move it in the stack, and iced would forget the
        // search field's focus.
        let panels = (!self.player_alone()).then(|| self.panel_layers());
        layers = layers.push(
            iced::widget::Stack::with_children(panels.unwrap_or_default())
                .width(Length::Fill)
                .height(Length::Fill),
        );
        layers = layers.push(frame::kept(self.unfolded()));
        let below = self.window.height - dock.bar.y;
        if !covered {
            layers = layers.push(self.dock_view(grown * below));
        }
        if let Some((_, notice)) = &self.notice {
            layers = layers.push(notice_view(notice, below + NOTICE_GAP));
        }
        layers = layers.push(self.welcome_layer());
        // Over the player the bar is dark, as the player is.
        layers = layers.push(if grown > 0.5 {
            theme::dark(|| self.window_bar())
        } else {
            self.window_bar()
        });
        if covered {
            layers = layers.extend(self.sky_layer());
        }
        layers = layers.extend(self.cover_layer());
        layers = layers.extend(self.menu_layer());
        layers = self.overlay_layers(layers);
        layers = layers.extend(dock::left_behind(self.glow()));
        crate::design::focus::root(
            self.focus_keys(),
            crate::design::press::press(
                glass::under,
                Message::GlassPress,
                kinetic::kinetic(song_menu::root(self.edge_layers(layers))),
            ),
        )
    }

    /// The page, its fade under the top bar, and the top bar.
    fn page_layers<'a>(&'a self, layers: Stack<'a, Message>) -> Stack<'a, Message> {
        // The page scrolls up under the bar: gone by the title's
        // middle, back in just past the filters.
        let scrolled = self.stack.last().is_some_and(|entry| entry.offset > 0.0);
        layers
            .push(fade::under(self.wash_look()))
            .push(frame::kept(self.page_cover_layer()))
            .push(self.page_or_slide())
            .push(frame::kept(scrolled.then(|| {
                fade::layer(
                    title_bar::HEIGHT + FADE_PAST,
                    title_bar::HEIGHT / 2.0,
                    self.wash_look(),
                )
            })))
            .push(self.top_bar())
    }

    /// The night sky or another look over the full player, when it has one.
    fn sky_layer(&self) -> Option<Element<'_, Message>> {
        self.looks.overlay(
            Instant::now(),
            &looks::Scene {
                window: self.window,
                cover: self.window_face().cover,
                covers: &self.covers,
                sleep_left: self.sleep_left(Instant::now()),
            },
        )
    }

    /// The open song menu.
    fn menu_layer(&self) -> Option<Element<'_, Message>> {
        let menu = self.menu.as_ref()?;
        let playing = self
            .player
            .song()
            .is_some_and(|song| song.video_id == menu.song.video_id);
        let context = song_menu::Context {
            liked: self.liked.contains(&menu.song.video_id),
            downloaded: self.downloads.saved.contains(&menu.song.video_id),
            downloading: self.downloads.downloading(&menu.song.video_id),
            account: matches!(self.session, Session::SignedIn(_)),
            playing,
            covers: &self.covers,
            video: self.video_choice(),
            sleep: &self.sleep,
            sleep_minutes: self.defaults.sleep_minutes,
            sleep_session: self.player.queue.is_sleep,
            together: &self.together,
            prefs: &self.settings.prefs,
            profile: self.account_info(),
            lyrics: matches!(&self.lyrics, Some((id, Load::Loaded(_))) if *id == menu.song.video_id),
            pinned: self
                .home
                .pins
                .iter()
                .any(|song| song.video_id == menu.song.video_id),
            window: self.window,
        };
        Some(song_menu::view(menu, context))
    }

    /// The cards and dialogs over everything: collections, the lyric
    /// composer, the top bar's cards, the cover crop, the profile and the
    /// share card studio.
    fn overlay_layers<'a>(&'a self, layers: Stack<'a, Message>) -> Stack<'a, Message> {
        let composer = self
            .lyrics_extras
            .overlay(&self.settings.prefs)
            .filter(|_| self.studio.is_none());
        layers
            .extend(collections::overlay(&self.collections, self.window))
            .extend(composer)
            .extend(self.popover_layers())
            .extend(self.playlist_edit.crop.as_ref().map(|crop| crop.view()))
            .extend(self.profile.overlay(&self.covers, self.window))
            .extend(self.studio_layer())
    }

    /// The share card studio, on a dimmed window.
    fn studio_layer(&self) -> Option<Element<'_, Message>> {
        let studio = self.studio.as_ref()?;
        Some(opaque(
            container(opaque(studio.view()))
                .center(Length::Fill)
                .style(|_| container::Style {
                    background: Some(Background::Color(Color {
                        a: 0.6,
                        ..Color::BLACK
                    })),
                    ..container::Style::default()
                }),
        ))
    }

    /// The window's resize edges and round corners, unless it's maximized.
    fn edge_layers<'a>(&'a self, layers: Stack<'a, Message>) -> Stack<'a, Message> {
        if self.maximized {
            return layers;
        }
        let layers = layers.push(title_bar::resize_edges().map(Message::TitleBar));
        if cfg!(target_os = "linux") && backdrop::transparent() {
            return layers.push(corners::layer());
        }
        layers
    }

    pub(crate) fn page(&self) -> Element<'_, Message> {
        match self.route() {
            Route::Home => home::view(self),
            Route::Library => self.library_page(),
            Route::SettingsTab(_) => self.settings.view(self),
            Route::Equalizer => equalizer::view(&self.defaults),
            Route::History => self.history_page(),
            Route::Search => self.search_page(),
            Route::Profile => self.profile_page(),
            Route::Explore => self.explore_page(),
            route => self.detail_page(route),
        }
    }

    /// The account's profile, centered.
    fn profile_page(&self) -> Element<'_, Message> {
        ui::scroll_page(vec![
            container(
                container(self.profile.view(
                    &self.covers,
                    &self.session,
                    self.settings.prefs.track_play_history,
                    &self.profiles,
                    self.changing_account(),
                    &self.sync,
                ))
                .max_width(560),
            )
            .center_x(Length::Fill)
            .into(),
        ])
    }

    /// An album, artist, playlist, show, mood or song list, once loaded.
    fn detail_page<'a>(&'a self, route: &'a Route) -> Element<'a, Message> {
        match route.key().and_then(|key| self.details.get(&key)) {
            Some(Load::Loaded(detail)) => theme::page(self.page_style(route, detail), || {
                self.loaded_detail(route, detail)
            }),
            Some(Load::Failed(error)) => ui::status(Some(error), Message::Retry),
            _ => ui::status(None, Message::Retry),
        }
    }

    /// What a collection page passes on: selection, saved state, account, likes.
    fn page_cx(&self, saved: Option<bool>) -> collections::Ctx<'_> {
        collections::Ctx {
            state: &self.collections,
            saved,
            account: matches!(self.session, Session::SignedIn(_)),
            likes: self.likes(),
        }
    }

    fn loaded_detail<'a>(&'a self, route: &'a Route, detail: &'a Detail) -> Element<'a, Message> {
        let covers = &self.covers;
        let playing = self.player.song().map(|song| song.video_id.as_str());
        match detail {
            Detail::Album { info, songs } => pages::album(
                covers,
                info,
                songs,
                playing,
                self.page_cx(self.saved(route)),
            ),
            Detail::Artist {
                info,
                songs,
                shelves,
            } => pages::artist(
                covers,
                info,
                songs,
                shelves,
                playing,
                self.page_cx(self.saved(route)),
                self.settings.prefs.hide_videos,
            ),
            Detail::Playlist { info, songs } => self.playlist_page(info, songs),
            Detail::Podcast { info, songs } => pages::podcast(
                covers,
                info,
                songs,
                playing,
                self.page_cx(self.saved(route)),
                &self.episodes,
                home::episode_card(self, info, songs),
            ),
            Detail::Mood(sections) => self.mood_page(route, sections),
            Detail::Songs(songs) if *route == Route::Downloads => {
                downloads::downloads::page(covers, songs, &self.downloads, playing)
            }
            Detail::Songs(songs) => {
                let order = self.services.song_order();
                pages::songs(covers, route, songs, playing, order, self.page_cx(None))
            }
        }
    }

    /// A playlist; editable when it's the account's own.
    fn playlist_page<'a>(
        &'a self,
        info: &'a PlaylistDetailInfo,
        songs: &'a Arc<Vec<SongItem>>,
    ) -> Element<'a, Message> {
        let in_library = matches!(&self.library, Some(Load::Loaded(library))
            if library.playlists.iter().any(|(item, _)| item.id() == info.playlist_id));
        let owned = self.owns(info);
        pages::playlist(
            &self.covers,
            info,
            songs,
            self.player.song().map(|song| song.video_id.as_str()),
            &self.playlist_edit,
            (owned || in_library).then_some(owned),
            self.page_cx(None),
        )
    }

    /// A mood or genre's sections, with its path chips.
    fn mood_page<'a>(
        &'a self,
        route: &'a Route,
        sections: &'a [ExploreSection],
    ) -> Element<'a, Message> {
        pages::explore(
            &self.covers,
            sections,
            self.player.song().map(|song| song.video_id.as_str()),
            self.likes(),
            None,
            match route {
                Route::Mood(mood) => pages::mood_path(mood),
                _ => None,
            },
            self.settings.prefs.hide_videos,
            None,
        )
    }
}
