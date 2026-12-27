//! The Appearance section.

use super::*;

impl State {
    pub(super) fn appearance(&self) -> Element<'_, crate::Message> {
        sections(vec![
            (
                "Theme",
                "Choose how the app follows your device appearance.",
                self.theme_group(),
            ),
            (
                "Accent Color",
                if cfg!(target_os = "linux") {
                    "Applies to buttons, highlights and the app icon. Match Artwork takes the colour from the playing song's cover; the app icon keeps yours."
                } else {
                    "Applies to buttons and highlights. Match Artwork takes the colour from the playing song's cover."
                },
                group(vec![
                    self.accents(),
                    plain(
                        "Match Artwork",
                        self.toggle(self.prefs.match_artwork, |p, on| p.match_artwork = on),
                    ),
                ]),
            ),
            (
                "Covers",
                "Albums, playlists, artists, podcasts and Downloads take their colours from the cover. Title Fonts gives each page a font that fits its title and its music, and the playing song's title and lyrics too. Animated covers come from Apple Music, for albums that have one. Each is a download of about 8 MB.",
                group(vec![
                    plain(
                        "Cover Colors on Pages",
                        self.toggle(self.prefs.cover_pages, |p, on| p.cover_pages = on),
                    ),
                    plain(
                        "Title Fonts",
                        self.toggle(self.prefs.title_fonts, |p, on| p.title_fonts = on),
                    ),
                    plain(
                        "Animated Covers",
                        self.toggle(self.prefs.animated_covers, |p, on| p.animated_covers = on),
                    ),
                ]),
            ),
            (
                "Glass",
                "Clear shows more of what's behind the glass. Tinted makes it frostier and easier to read.",
                group(vec![self.glass_frost()]),
            ),
            (
                "Player",
                "Immersive spreads the cover behind the controls. Card shows it as a square on one colour from the cover.",
                self.player_style_group(),
            ),
            ("Library", "", self.library_group()),
            ("Lyrics", "", self.lyrics_group()),
            ("General", "", self.start_page_group()),
        ])
    }

    /// The light, dark or system theme switch.
    pub(super) fn theme_group(&self) -> Element<'_, crate::Message> {
        let prefs = &self.prefs;
        group(vec![plain(
            "Theme Mode",
            segmented(ThemeMode::ALL.map(|mode| {
                (
                    mode.display_name(),
                    prefs.theme_mode == mode,
                    self.set(|p| p.theme_mode = mode),
                )
            })),
        )])
    }

    /// The accent families, with the chosen one open.
    pub(super) fn accents(&self) -> Element<'_, crate::Message> {
        container(ui::accent_picker(
            theme::accent_named(&self.prefs.accent_name),
            theme::ACCENT_FAMILIES.len(),
            |name| self.set(move |p| p.accent_name = name.to_owned()),
        ))
        .padding([16, 18])
        .width(Length::Fill)
        .into()
    }

    /// Apple's Clear and Tinted Liquid Glass, with every step between. The
    /// slider settles on its middle, which a mark shows.
    fn glass_frost(&self) -> Element<'_, crate::Message> {
        let name = |label, align| {
            text(label)
                .size(13)
                .color(theme::secondary())
                .width(Length::Fill)
                .align_x(align)
        };
        let mark = container(Space::new().width(3).height(12)).style(|_| container::Style {
            background: Some(Background::Color(theme::secondary())),
            border: Border::default().rounded(1.5),
            ..container::Style::default()
        });
        let slider = crate::design::focus::slides(
            5,
            None,
            slider(0.0..=1.0, self.prefs.glass_frost, |frost| {
                self.set(move |p| p.glass_frost = settled(frost))
            })
            .step(0.01)
            .style(crate::seek_style),
        );
        iced::widget::column![
            iced::widget::stack![slider].push_under(container(mark).center(Length::Fill)),
            row![
                name("Clear", Alignment::Start),
                name("Regular", Alignment::Center),
                name("Tinted", Alignment::End),
            ],
        ]
        .spacing(8)
        .padding([14, 18])
        .into()
    }

    /// The player style and player background switches.
    pub(super) fn player_style_group(&self) -> Element<'_, crate::Message> {
        let prefs = &self.prefs;
        group(vec![
            plain(
                "Player Style",
                segmented(PlayerStyle::ALL.map(|style| {
                    (
                        style.display_name(),
                        prefs.player_style == style,
                        self.set(|p| p.player_style = style),
                    )
                })),
            ),
            plain(
                "Player Background",
                segmented(PlayerBackgroundStyle::ALL.map(|style| {
                    (
                        style.display_name(),
                        prefs.player_background_style == style,
                        self.set(|p| p.player_background_style = style),
                    )
                })),
            ),
        ])
    }

    /// The library layout switch.
    pub(super) fn library_group(&self) -> Element<'_, crate::Message> {
        let prefs = &self.prefs;
        group(vec![plain(
            "Library Layout",
            segmented(LibraryLayout::ALL.map(|layout| {
                (
                    layout.display_name(),
                    prefs.library_layout == layout,
                    self.set(|p| p.library_layout = layout),
                )
            })),
        )])
    }

    /// The lyrics alignment switch.
    pub(super) fn lyrics_group(&self) -> Element<'_, crate::Message> {
        let prefs = &self.prefs;
        group(vec![plain(
            "Lyrics Alignment",
            segmented(LyricsAlignment::ALL.map(|alignment| {
                (
                    alignment.display_name(),
                    prefs.lyrics_alignment == alignment,
                    self.set(|p| p.lyrics_alignment = alignment),
                )
            })),
        )])
    }

    /// The page the app opens on.
    pub(super) fn start_page_group(&self) -> Element<'_, crate::Message> {
        let prefs = &self.prefs;
        group(vec![setting(
            "Start Page",
            caption("The page WoofMusic opens on."),
            Some(segmented(DEFAULT_TABS.iter().enumerate().map(
                |(index, label)| {
                    (
                        *label,
                        prefs.default_tab == index,
                        self.set(|p| p.default_tab = index),
                    )
                },
            ))),
        )])
    }
}

/// Where the Glass slider lands at `frost`: near its middle, on the middle.
fn settled(frost: f64) -> f64 {
    if (frost - 0.5).abs() < 0.035 {
        0.5
    } else {
        frost
    }
}

#[cfg(test)]
mod tests {
    use super::settled;

    #[test]
    fn the_glass_slider_settles_on_its_middle() {
        assert_eq!([0.47, 0.5, 0.53].map(settled), [0.5; 3]);
        assert_eq!([0.0, 0.45, 0.55, 1.0].map(settled), [0.0, 0.45, 0.55, 1.0]);
    }
}
