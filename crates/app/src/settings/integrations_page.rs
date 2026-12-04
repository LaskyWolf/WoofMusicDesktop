//! The Integrations section: Last.fm, ListenBrainz, Discord and Odesli.

use iced::widget::column;

use super::*;

impl State {
    pub(super) fn update_last_fm_connect(&mut self, message: Message) -> Task<crate::Message> {
        match message {
            Message::LastFmConnect => {
                if self.last_fm_waiting {
                    return Task::none();
                }
                self.last_fm_waiting = true;
                self.last_fm_error = None;
                ask(Action::LastFmSignIn, Message::LastFmDone)
            }
            Message::LastFmDone(result) => {
                self.last_fm_waiting = false;
                match result {
                    Ok(status) => self.status = Some(status),
                    Err(error) => self.last_fm_error = Some(error),
                }
                Task::none()
            }
            Message::LastFmDisconnect => ask(Action::LastFmSignOut, Message::Loaded),
            Message::TokenInput(token) => {
                self.token = token;
                Task::none()
            }
            Message::ListenBrainzConnect => {
                let token = self.token.trim().to_owned();
                if token.is_empty() || self.listen_brainz_connecting {
                    return Task::none();
                }
                self.listen_brainz_connecting = true;
                self.listen_brainz_error = None;
                ask(
                    Action::ListenBrainzConnect(token),
                    Message::ListenBrainzDone,
                )
            }
            Message::ListenBrainzDone(result) => {
                self.listen_brainz_connecting = false;
                match result {
                    Ok(status) => {
                        self.status = Some(status);
                        self.token.clear();
                    }
                    Err(error) => self.listen_brainz_error = Some(error),
                }
                Task::none()
            }
            Message::ListenBrainzDisconnect => ask(Action::ListenBrainzDisconnect, Message::Loaded),
            Message::OdesliKeyInput(key) => {
                self.odesli_key = key;
                Task::none()
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }

    pub(super) fn update_odesli_connect(&mut self, message: Message) -> Task<crate::Message> {
        match message {
            Message::OdesliConnect => {
                let key = self.odesli_key.trim().to_owned();
                if key.is_empty() || self.odesli_connecting {
                    return Task::none();
                }
                self.odesli_connecting = true;
                self.odesli_error = None;
                ask(Action::OdesliConnect(key), Message::OdesliDone)
            }
            Message::OdesliDone(result) => {
                self.odesli_connecting = false;
                match result {
                    Ok(status) => {
                        self.status = Some(status);
                        self.odesli_key.clear();
                    }
                    Err(error) => self.odesli_error = Some(error),
                }
                Task::none()
            }
            Message::OdesliDisconnect => ask(Action::OdesliDisconnect, Message::Loaded),
            _ => unreachable!("`update` sends only these here"),
        }
    }

    pub(super) fn integrations<'a>(
        &'a self,
        song: Option<&SongItem>,
    ) -> Element<'a, crate::Message> {
        let Some(status) = &self.status else {
            return ui::status(
                self.error.as_deref(),
                crate::Message::Settings(Message::Load),
            );
        };
        let mut page = column![
            caption("Share what you play with other services."),
            Space::new().height(14),
            group(vec![
                self.discord(status),
                self.last_fm(status),
                self.listen_brainz(status),
                self.odesli_key(status),
            ]),
            Space::new().height(32),
            self.discord_options(status, song),
        ];
        if status.last_fm_user.is_some() {
            page = page
                .push(Space::new().height(32))
                .push(self.last_fm_options(status));
        }
        if let Some(error) = &self.error {
            page = page.push(Space::new().height(10)).push(error_text(error));
        }
        page.into()
    }

    /// Swift `LastFMSettingsView`'s Options and Scrobble Configuration.
    pub(super) fn last_fm_options<'a>(&self, status: &Status) -> Element<'a, crate::Message> {
        let options = status.last_fm_options.clone();
        let flag = |on: bool, change: fn(&mut LastFMSettings, bool)| {
            let options = options.clone();
            toggle(on, move |on| {
                let mut options = options.clone();
                change(&mut options, on);
                crate::Message::Settings(Message::LastFmOptions(Box::new(options)))
            })
        };
        let number =
            |label: String, range, value: f64, step, change: fn(&mut LastFMSettings, f64)| {
                let options = options.clone();
                slider_row(label, range, value, step, move |value| {
                    let mut options = options.clone();
                    change(&mut options, value);
                    crate::Message::Settings(Message::LastFmOptions(Box::new(options)))
                })
            };
        let percent = (options.scrobble_delay_percent * 100.0).round();
        let rows = vec![
            plain(
                "Now Playing",
                flag(options.use_now_playing, |o, on| o.use_now_playing = on),
            ),
            plain(
                "Sync Likes",
                flag(options.use_send_likes, |o, on| o.use_send_likes = on),
            ),
            number(
                format!("Scrobble at {percent} %"),
                30.0..=95.0,
                f64::from(percent),
                1.0,
                |o, v| o.scrobble_delay_percent = (v / 100.0) as f32,
            ),
            number(
                format!("Delay limit {} s", options.scrobble_delay_seconds),
                30.0..=360.0,
                options.scrobble_delay_seconds as f64,
                10.0,
                |o, v| o.scrobble_delay_seconds = v as i64,
            ),
            number(
                format!("Minimum length {} s", options.scrobble_min_duration),
                10.0..=60.0,
                options.scrobble_min_duration as f64,
                1.0,
                |o, v| o.scrobble_min_duration = v as i64,
            ),
        ];
        sections(vec![(
            "Last.fm Options",
            "A song is scrobbled at the percent or the delay limit, whichever comes first.",
            group(rows),
        )])
    }

    /// Swift `DiscordSettingsView`'s Options, Presence, Buttons and Preview.
    /// Every keystroke saves; the Discord worker re-sends the activity.
    pub(super) fn discord_options<'a>(
        &self,
        status: &Status,
        song: Option<&SongItem>,
    ) -> Element<'a, crate::Message> {
        let options = status.discord_options.clone();
        let advanced = plain(
            "Advanced Mode",
            discord_flag(&options, options.advanced_mode, |o, on| {
                o.advanced_mode = on
            }),
        );
        if !options.advanced_mode {
            return sections(vec![
                (
                    "Discord Options",
                    "Advanced Mode lets you change the activity, its text and its buttons.",
                    group(vec![advanced]),
                ),
                ("Preview", "", discord_preview(&options, song)),
            ]);
        }
        let mut rows = vec![advanced];
        rows.extend(discord_presence_rows(&options));
        sections(vec![
            (
                "Discord Options",
                "Templates can use {song.name}, {artist.name}, {album.name} and {song.id}.",
                group(rows),
            ),
            ("Buttons", "", group(discord_buttons(&options))),
            ("Preview", "", discord_preview(&options, song)),
        ])
    }

    pub(super) fn discord<'a>(&self, status: &Status) -> Element<'a, crate::Message> {
        let detail = match (status.discord, status.discord_connected) {
            (true, true) => "Showing the song you're playing on your Discord profile.",
            _ => "Show the song you're playing on your Discord profile while the Discord app runs.",
        };
        setting(
            "Discord",
            caption(detail),
            Some(switch(status.discord, Action::SetDiscord)),
        )
    }

    pub(super) fn last_fm<'a>(&'a self, status: &'a Status) -> Element<'a, crate::Message> {
        if !status.last_fm_available {
            return setting(
                "Last.fm",
                caption("Last.fm isn't available in this build."),
                Some(quiet_button("Connect", None)),
            );
        }
        let Some(user) = &status.last_fm_user else {
            let mut detail = column![caption(if self.last_fm_waiting {
                "Approve WoofMusic on the Last.fm page in your browser."
            } else {
                "Scrobble the songs you play to your Last.fm profile."
            })]
            .spacing(4);
            if let Some(error) = &self.last_fm_error {
                detail = detail.push(error_text(error));
            }
            return setting(
                "Last.fm",
                detail.into(),
                Some(ui::accent_button(
                    if self.last_fm_waiting {
                        "Waiting…"
                    } else {
                        "Connect"
                    },
                    None,
                    (!self.last_fm_waiting)
                        .then_some(crate::Message::Settings(Message::LastFmConnect)),
                )),
            );
        };
        let name = if user.is_empty() { "Connected" } else { user };
        column![
            setting(
                "Last.fm",
                caption(format!("Connected as {name}")),
                Some(quiet_button("Disconnect", Some(Message::LastFmDisconnect))),
            ),
            divider(),
            setting(
                "Scrobble to Last.fm",
                caption("A song counts once half of it, or 3 minutes, has played."),
                Some(switch(status.scrobbling, Action::SetScrobbling)),
            ),
        ]
        .into()
    }

    pub(super) fn listen_brainz<'a>(&'a self, status: &'a Status) -> Element<'a, crate::Message> {
        if let Some(user) = &status.listen_brainz_user {
            return setting(
                "ListenBrainz",
                caption(format!(
                    "Connected as {user}. Songs count once half of them, or 4 minutes, has played."
                )),
                Some(quiet_button(
                    "Disconnect",
                    Some(Message::ListenBrainzDisconnect),
                )),
            );
        }
        let connecting = self.listen_brainz_connecting;
        let can_connect = !connecting && !self.token.trim().is_empty();
        let mut field = text_input("User token", &self.token)
            .secure(true)
            .size(14)
            .padding([8, 14])
            .style(ui::field_style);
        if !connecting {
            field = field
                .on_input(|token| crate::Message::Settings(Message::TokenInput(token)))
                .on_submit(crate::Message::Settings(Message::ListenBrainzConnect));
        }
        let mut detail = column![
            caption("Copy your user token from listenbrainz.org/settings."),
            row![
                field,
                ui::accent_button(
                    if connecting {
                        "Connecting…"
                    } else {
                        "Connect"
                    },
                    None,
                    can_connect.then_some(crate::Message::Settings(Message::ListenBrainzConnect)),
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(10);
        if let Some(error) = &self.listen_brainz_error {
            detail = detail.push(error_text(error));
        }
        setting("ListenBrainz", detail.into(), None)
    }

    /// Swift `OdesliSettingsView`: the key that opens Spotify and Apple Music links.
    pub(super) fn odesli_key<'a>(&'a self, status: &'a Status) -> Element<'a, crate::Message> {
        if status.odesli_connected {
            return setting(
                "Odesli API key",
                caption("Connected. Each Spotify or Apple Music link you open is sent to Odesli."),
                Some(quiet_button("Disconnect", Some(Message::OdesliDisconnect))),
            );
        }
        let connecting = self.odesli_connecting;
        let can_connect = !connecting && !self.odesli_key.trim().is_empty();
        let mut field = text_input("API key", &self.odesli_key)
            .secure(true)
            .size(14)
            .padding([8, 14])
            .style(ui::field_style);
        if !connecting {
            field = field
                .on_input(|key| crate::Message::Settings(Message::OdesliKeyInput(key)))
                .on_submit(crate::Message::Settings(Message::OdesliConnect));
        }
        let mut detail = column![
            caption(
                "Opens Spotify and Apple Music links pasted in Search on YouTube Music. Ask for a key at developers@song.link."
            ),
            row![
                field,
                ui::accent_button(
                    if connecting { "Connecting…" } else { "Connect" },
                    None,
                    can_connect.then_some(crate::Message::Settings(Message::OdesliConnect)),
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(10);
        if let Some(error) = &self.odesli_error {
            detail = detail.push(error_text(error));
        }
        setting("Odesli API key", detail.into(), None)
    }
}

/// The message that saves `options` with one change.
pub(super) fn discord_change(
    options: &DiscordSettings,
    change: impl FnOnce(&mut DiscordSettings),
) -> crate::Message {
    let mut options = options.clone();
    change(&mut options);
    crate::Message::Settings(Message::DiscordOptions(Box::new(options)))
}

/// A switch that saves one Discord flag.
pub(super) fn discord_flag<'a>(
    options: &DiscordSettings,
    on: bool,
    change: fn(&mut DiscordSettings, bool),
) -> Element<'a, crate::Message> {
    let options = options.clone();
    toggle(on, move |on| discord_change(&options, |o| change(o, on)))
}

/// A text field that saves one Discord text on every keystroke.
pub(super) fn discord_field<'a>(
    options: &DiscordSettings,
    hint: &'static str,
    value: &str,
    change: fn(&mut DiscordSettings, String),
) -> Element<'a, crate::Message> {
    let options = options.clone();
    text_input(hint, value)
        .on_input(move |value| discord_change(&options, |o| change(o, value)))
        .size(14)
        .padding([8, 12])
        .width(Length::Fixed(300.0))
        .style(ui::field_style)
        .into()
}

/// The activity type, its name and the two text templates.
pub(super) fn discord_presence_rows<'a>(
    options: &DiscordSettings,
) -> Vec<Element<'a, crate::Message>> {
    let kinds = [
        ("Playing", "0"),
        ("Listening", "2"),
        ("Watching", "3"),
        ("Competing", "5"),
    ];
    vec![
        plain(
            "Activity Type",
            segmented(kinds.map(|(label, value)| {
                (
                    label,
                    options.activity_type == value,
                    discord_change(options, |o| o.activity_type = value.into()),
                )
            })),
        ),
        plain(
            "Activity Name",
            discord_field(options, "Artist name", &options.activity_name, |o, v| {
                o.activity_name = v
            }),
        ),
        plain(
            "State Template",
            discord_field(options, "{artist.name}", &options.state_template, |o, v| {
                o.state_template = v
            }),
        ),
        plain(
            "Details Template",
            discord_field(options, "{song.name}", &options.details_template, |o, v| {
                o.details_template = v
            }),
        ),
    ]
}

/// The two profile buttons, each with its label and URL while it is on.
pub(super) fn discord_buttons<'a>(options: &DiscordSettings) -> Vec<Element<'a, crate::Message>> {
    let mut buttons = vec![plain(
        "Button 1",
        discord_flag(options, options.button1_enabled, |o, on| {
            o.button1_enabled = on
        }),
    )];
    if options.button1_enabled {
        buttons.push(plain(
            "Label",
            discord_field(options, "Label", &options.button1_label, |o, v| {
                o.button1_label = v
            }),
        ));
        buttons.push(plain(
            "URL",
            discord_field(options, "URL", &options.button1_url, |o, v| {
                o.button1_url = v
            }),
        ));
    }
    buttons.push(plain(
        "Button 2",
        discord_flag(options, options.button2_enabled, |o, on| {
            o.button2_enabled = on
        }),
    ));
    if options.button2_enabled {
        buttons.push(plain(
            "Label",
            discord_field(options, "Label", &options.button2_label, |o, v| {
                o.button2_label = v
            }),
        ));
        buttons.push(plain(
            "URL",
            discord_field(options, "URL", &options.button2_url, |o, v| {
                o.button2_url = v
            }),
        ));
    }
    buttons
}

/// Swift `RichPresencePreview`: what Discord would show for the song playing,
/// or for a sample one.
pub(super) fn discord_preview<'a>(
    options: &DiscordSettings,
    song: Option<&SongItem>,
) -> Element<'a, crate::Message> {
    let sample = SongItem {
        video_id: "xxxx".to_owned(),
        title: "Song Title".to_owned(),
        album: Some("Album".to_owned()),
        ..SongItem::default()
    };
    let (song, artist) = match song {
        Some(song) => (song, ui::artists(&song.artists)),
        None => (&sample, "Artist Name".to_owned()),
    };
    let artist = match artist.as_str() {
        "" => DiscordDefaults::UNKNOWN_ARTIST,
        name => name,
    };
    let album = song.album.as_deref();
    let shown = DiscordActivityBuilder::build(song, artist, album, None, 0, None, options);
    let verb = match shown.activity_type {
        ActivityType::Playing => "Playing",
        ActivityType::Watching => "Watching",
        ActivityType::Competing => "Competing in",
        _ => "Listening to",
    };
    let mut card = column![
        text(format!("{verb} {}", shown.name.unwrap_or_default()))
            .size(12)
            .color(theme::secondary()),
        text(shown.details.unwrap_or_default())
            .size(15)
            .font(theme::weight(Weight::Medium)),
        text(shown.state).size(13).color(theme::secondary()),
    ]
    .spacing(4);
    let labels: Vec<_> = (shown.button1_label.into_iter())
        .chain(shown.button2_label)
        .collect();
    if !labels.is_empty() {
        let buttons = labels.into_iter().map(|label| {
            container(text(label).size(13))
                .padding([6, 14])
                .style(|_| container::Style {
                    background: Some(Background::Color(theme::hover())),
                    border: Border::default().rounded(8),
                    ..container::Style::default()
                })
                .into()
        });
        card = card
            .push(Space::new().height(6))
            .push(row(buttons).spacing(8));
    }
    container(card)
        .padding(18)
        .width(Length::Fill)
        .style(|_| container::Style {
            background: Some(Background::Color(theme::placeholder())),
            border: Border::default().rounded(16),
            ..container::Style::default()
        })
        .into()
}
