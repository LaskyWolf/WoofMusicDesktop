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
                    "Applies to buttons, highlights and the app icon."
                } else {
                    "Applies to buttons and highlights."
                },
                group(vec![self.accents()]),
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

    /// One round swatch per accent colour, the chosen one ticked.
    pub(super) fn accents(&self) -> Element<'_, crate::Message> {
        let swatches = theme::ACCENTS.iter().map(|&(name, color)| {
            // An unknown saved name shows the default as chosen, as it is applied.
            let chosen = theme::accent() == color;
            let mark: Element<'_, crate::Message> = if chosen {
                ui::icon(CHECK, 16.0).into()
            } else {
                Space::new().into()
            };
            button(container(mark).center(34))
                .padding(0)
                .on_press(self.set(|p| p.accent_name = name.to_owned()))
                .style(move |_, status| button::Style {
                    background: Some(Background::Color(color)),
                    border: Border::default()
                        .rounded(crate::theme::PILL)
                        .width(2)
                        .color(if status == button::Status::Hovered {
                            theme::text()
                        } else {
                            Color::TRANSPARENT
                        }),
                    ..button::Style::default()
                })
                .into()
        });
        container(
            iced::widget::Row::with_children(swatches)
                .spacing(14)
                .wrap()
                .vertical_spacing(14),
        )
        .padding([16, 18])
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
