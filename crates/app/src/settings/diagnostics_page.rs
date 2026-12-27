//! The Diagnostics section and its report.

use iced::widget::column;

use super::*;

impl State {
    /// Swift `DiagnosticsView` without the iPhone parts (signing, widgets):
    /// the build, the system, the account and the settings file, and a
    /// button that copies them for a bug report.
    pub(super) fn diagnostics<'a>(&'a self, app: &crate::App) -> Element<'a, crate::Message> {
        let mut report = diagnostics(&self.prefs, &app.services, &app.session);
        report.push(("AutoMix", transitions(app)));
        if let Some(check) = &self.account_check
            && let Some((_, rows)) = report.iter_mut().find(|(title, _)| *title == "Account")
        {
            let check = check.clone().unwrap_or_else(|| "Checking…".to_owned());
            rows.push(("Account Check", check));
        }
        let (mut text_report, list) = report_groups(report);
        text_report.push("## Recent Problems".to_owned());
        text_report.extend(self.problems.iter().cloned());
        let checking = matches!(self.account_check, Some(None));
        let check = quiet_button(
            "Check Account",
            (!checking).then_some(Message::CheckAccount),
        );
        let copy = ui::accent_button(
            if self.report_copied {
                "Copied"
            } else {
                "Copy Report"
            },
            None,
            Some(crate::Message::Settings(Message::CopyReport(
                text_report.join("\n"),
            ))),
        );
        let problems = self.problems_list();
        let actions = row![
            quiet_button("Clear", Some(Message::ClearProblems)),
            quiet_button("Show Log File", Some(Message::ShowLog)),
        ]
        .spacing(8);
        column![
            ui::section_title("Updates"),
            Space::new().height(12),
            self.updates(),
            Space::new().height(32),
            caption("Paste the report into a bug report so the problem can be found."),
            Space::new().height(12),
            row![copy, check].spacing(8).align_y(Alignment::Center),
            Space::new().height(28),
            list,
            Space::new().height(32),
            ui::section_title("Recent Problems"),
            Space::new().height(12),
            problems,
            Space::new().height(12),
            actions,
        ]
        .into()
    }

    /// The lines logged as problems since the app started, newest last.
    pub(super) fn problems_list<'a>(&'a self) -> Element<'a, crate::Message> {
        if self.problems.is_empty() {
            group(vec![plain("No problems logged", Space::new().into())])
        } else {
            group(
                self.problems
                    .iter()
                    .map(|line| {
                        container(
                            text(line.as_str())
                                .size(12)
                                .font(iced::Font::MONOSPACE)
                                .color(theme::secondary()),
                        )
                        .padding([10, 18])
                        .width(Length::Fill)
                        .into()
                    })
                    .collect(),
            )
        }
    }
}

/// The report as text lines, and as sections of label and value rows, one per title.
pub(super) fn report_groups<'a>(
    report: Vec<(&'static str, Vec<(&'static str, String)>)>,
) -> (Vec<String>, Element<'a, crate::Message>) {
    let mut text_report = Vec::new();
    let mut list = Vec::new();
    for (title, rows) in report {
        text_report.push(format!("## {title}"));
        let mut cells = Vec::new();
        for (label, value) in rows {
            text_report.push(format!("{label}: {value}"));
            cells.push(diagnostic_row(label, value));
        }
        list.push((title, "", group(cells)));
    }
    (text_report, sections(list))
}

/// One label and its value.
pub(super) fn diagnostic_row<'a>(
    label: &'static str,
    value: String,
) -> Element<'a, crate::Message> {
    row![
        text(label)
            .size(14)
            .font(theme::weight(Weight::Medium))
            .width(Length::Fixed(180.0)),
        text(value)
            .size(14)
            .color(theme::secondary())
            .width(Length::Fill),
    ]
    .spacing(16)
    .padding([12, 18])
    .into()
}

/// The last AutoMix transitions: what was planned and how each ended.
pub(super) fn transitions(app: &crate::App) -> Vec<(&'static str, String)> {
    let history = app.transitions.as_ref().map(Transitions::history);
    match history.filter(|history| !history.is_empty()) {
        None => vec![("Transitions", "No transitions yet".to_owned())],
        Some(history) => history
            .into_iter()
            .map(|it| {
                let outcome = it.outcome.as_deref().unwrap_or("running");
                let at = crate::dock::played_at(it.at, false);
                ("Transition", format!("{at} · {}\n{outcome}", it.plan))
            })
            .collect(),
    }
}

/// The Diagnostics groups: title, then label and value rows.
pub(super) fn diagnostics(
    prefs: &SettingsStore,
    services: &Services,
    session: &Session,
) -> Vec<(&'static str, Vec<(&'static str, String)>)> {
    vec![
        ("App", app_report()),
        ("Playback", playback_report(prefs, services)),
        ("Account", account_report(prefs, session)),
        ("Lyrics", lyrics_report(prefs, services)),
    ]
}

pub(super) fn on_off(on: bool) -> String {
    if on { "On" } else { "Off" }.to_owned()
}

/// The version, system, language and settings file.
pub(super) fn app_report() -> Vec<(&'static str, String)> {
    vec![
        ("Version", env!("CARGO_PKG_VERSION").to_owned()),
        (
            "System",
            format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        ),
        (
            "Language",
            std::env::var("LANG").unwrap_or_else(|_| "Unknown".to_owned()),
        ),
        (
            "Settings File",
            prefs_path().map_or("None (no data folder)".to_owned(), |path| {
                path.display().to_string()
            }),
        ),
    ]
}

/// Whether the player started, and the audio quality.
pub(super) fn playback_report(
    prefs: &SettingsStore,
    services: &Services,
) -> Vec<(&'static str, String)> {
    vec![
        (
            "libmpv",
            if services.player.is_some() {
                "Running"
            } else {
                "Did not start"
            }
            .to_owned(),
        ),
        (
            "Audio Quality",
            AUDIO_QUALITIES
                .iter()
                .find(|(quality, _)| *quality == prefs.audio_quality)
                .map_or("Auto", |(_, label)| label)
                .to_owned(),
        ),
    ]
}

/// Who is signed in and how plays are recorded.
pub(super) fn account_report(
    prefs: &SettingsStore,
    session: &Session,
) -> Vec<(&'static str, String)> {
    let (signed_in, name) = match session {
        Session::SignedIn(Some(Ok(info))) => ("Yes", info.name.clone()),
        Session::SignedIn(Some(Err(error))) => ("Yes", format!("Not loaded: {error}")),
        Session::SignedIn(None) => ("Yes", "Loading".to_owned()),
        Session::Guest | Session::SigningIn => ("No", "–".to_owned()),
    };
    vec![
        ("Signed In", signed_in.to_owned()),
        ("Name", name),
        ("Play History", on_off(prefs.track_play_history)),
        (
            "YouTube History",
            match YouTubeHistoryReport::last() {
                None => "No play sent yet".to_owned(),
                Some((at, result)) => {
                    let at = crate::dock::played_at(at, false);
                    match result {
                        Ok(()) => format!("{at} · Sent"),
                        Err(problem) => format!("{at} · Not sent: {problem}"),
                    }
                }
            },
        ),
    ]
}

/// The lyrics sources in use, karaoke and the offset.
pub(super) fn lyrics_report(
    prefs: &SettingsStore,
    services: &Services,
) -> Vec<(&'static str, String)> {
    let lyrics = prefs.lyrics_settings();
    let providers = LyricsProviderRegistry::all(None);
    let sources: Vec<&str> = lyrics
        .provider_order
        .iter()
        .filter(|id| !lyrics.disabled_providers.contains(*id))
        .filter_map(|id| providers.iter().find(|p| p.id() == id).map(|p| p.name()))
        .collect();
    vec![
        (
            "Sources",
            if sources.is_empty() {
                "None".to_owned()
            } else {
                sources.join(", ")
            },
        ),
        ("Karaoke", on_off(services.karaoke_enabled())),
        ("Offset", prefs.offset_description()),
    ]
}
