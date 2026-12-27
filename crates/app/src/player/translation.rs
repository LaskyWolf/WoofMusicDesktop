//! Translate Lyrics (Swift `LyricsTranslationSheet` and the translation in
//! `LyricsView`): the switch and its languages, the language download that
//! comes first, and the translated lines.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::design::focus::button;
use iced::font::Weight;
use iced::widget::{Space, column, container, row, scrollable, text};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding, Task};
use trop::player::lyrics::translator::{self, Outcome, Route};
use trop::settings::settings_store::SettingsStore;

use super::lyrics::{menu_action, sheet_button, sheet_panel, switch_row};
use crate::downloads::downloads::icons;
use crate::services::{Lyrics, Services};
use crate::{App, Load, song_menu, theme, ui};

type Msg = crate::Message;

/// Seven languages and a half.
const LIST_HEIGHT: f32 = 288.0;

#[derive(Default)]
pub struct Translation {
    /// The lyrics and the language that `lines`, `need` and `error` are for.
    of: Option<(Arc<Lyrics>, &'static str)>,
    lines: Vec<Option<String>>,
    /// What has to be downloaded first.
    need: Option<Need>,
    error: Option<String>,
    download: Option<(Need, Arc<AtomicU64>)>,
    /// Downloads turned down with the ×, until the app closes.
    declined: HashSet<Route>,
    /// Of the languages on disk, read when the sheet opens.
    on_disk: u64,
}

#[derive(Clone, Copy)]
struct Need {
    route: Route,
    bytes: u64,
}

#[derive(Debug, Clone)]
pub enum Message {
    /// Opens the sheet.
    Open,
    Translated(Arc<Lyrics>, &'static str, Result<Outcome, String>),
    Download,
    Downloaded(Result<(), String>),
    Decline,
    /// Deletes the downloaded languages.
    Remove,
    /// Redraws the download's progress.
    Frame,
}

impl From<Message> for Msg {
    fn from(message: Message) -> Self {
        crate::Message::Lyrics(super::lyrics::Message::Translation(message))
    }
}

/// "Device Language" for the empty id, as on iPhone.
fn name(id: &str) -> &'static str {
    if id.is_empty() {
        "Device Language"
    } else {
        translator::name(id)
    }
}

impl App {
    /// After every message: translates the lyrics on screen, once for each
    /// song and language.
    pub(crate) fn follow_translation(&mut self) -> Task<Msg> {
        let prefs = &self.settings.prefs;
        let translation = &mut self.lyrics_extras.translation;
        if !prefs.translate_lyrics {
            translation.forget();
            return Task::none();
        }
        let to = translator::target(&prefs.translate_language);
        match &self.lyrics {
            Some((_, Load::Loaded(lyrics))) if !translation.is_for(lyrics, to) => {
                translation.forget();
                if !self.showing_lyrics() {
                    return Task::none();
                }
                let lyrics = lyrics.clone();
                self.lyrics_extras.translation.of = Some((lyrics.clone(), to));
                let work = self.services.clone().translate(lyrics.clone(), to);
                Task::perform(work, move |result| {
                    Message::Translated(lyrics.clone(), to, result).into()
                })
            }
            _ => Task::none(),
        }
    }
}

impl Translation {
    fn is_for(&self, lyrics: &Arc<Lyrics>, to: &str) -> bool {
        (self.of.as_ref()).is_some_and(|(of, language)| Arc::ptr_eq(of, lyrics) && *language == to)
    }

    /// The next `follow_translation` starts over. A download goes on.
    fn forget(&mut self) {
        self.of = None;
        self.lines.clear();
        self.need = None;
        self.error = None;
    }

    pub fn is_downloading(&self) -> bool {
        self.download.is_some()
    }

    /// The translation of line `index` of `lyrics`.
    pub fn line(&self, lyrics: &Lyrics, index: usize) -> Option<&str> {
        let (of, _) = self.of.as_ref()?;
        let is_shown = std::ptr::eq(Arc::as_ptr(of), lyrics);
        self.lines.get(index).filter(|_| is_shown)?.as_deref()
    }

    pub fn update(&mut self, message: Message, services: &Arc<Services>) -> Task<Msg> {
        match message {
            Message::Open => self.on_disk = translator::size_on_disk(),
            // Another song or language may have come since.
            Message::Translated(lyrics, to, result) if self.is_for(&lyrics, to) => match result {
                Ok(Outcome::Nothing) => {}
                Ok(Outcome::Missing { route, bytes }) => self.need = Some(Need { route, bytes }),
                Ok(Outcome::Lines(lines)) => self.lines = lines,
                Err(error) => self.error = Some(error),
            },
            Message::Translated(..) | Message::Frame => {}
            Message::Download => {
                self.error = None;
                let Some(need) = self.need.filter(|_| self.download.is_none()) else {
                    // Translating failed, not downloading.
                    self.of = None;
                    return Task::none();
                };
                let done = Arc::new(AtomicU64::new(0));
                self.download = Some((need, done.clone()));
                let work = services.clone().download_languages(need.route, done);
                return Task::perform(work, |result| Message::Downloaded(result).into());
            }
            Message::Downloaded(result) => {
                self.download = None;
                self.on_disk = translator::size_on_disk();
                match result {
                    Ok(()) => self.forget(),
                    Err(error) => self.error = Some(error),
                }
            }
            Message::Decline => {
                self.error = None;
                self.declined.extend(self.need.map(|need| need.route));
            }
            Message::Remove => {
                translator::remove_downloads();
                self.on_disk = translator::size_on_disk();
            }
        }
        Task::none()
    }

    /// What stands between the lyrics and their translation, and the button
    /// that goes on from there.
    fn status(&self) -> Option<(String, Option<&'static str>)> {
        let names = |route: Route| {
            let [from, to] = [route.from, route.to].map(translator::name);
            format!("{from} to {to}")
        };
        if let Some((need, done)) = &self.download {
            let done = done.load(Ordering::Relaxed).min(need.bytes);
            let percent = done * 100 / need.bytes.max(1);
            let text = format!("Downloading {}: {percent}%", names(need.route));
            return Some((text, None));
        }
        if let Some(error) = &self.error {
            return Some((error.clone(), Some("Try Again")));
        }
        let need = self.need?;
        // Kept on one line.
        let size = ui::format_bytes(need.bytes).replace(' ', "\u{a0}");
        let text = format!("{} needs a {size} download", names(need.route));
        Some((text, Some("Download")))
    }

    /// The status over the lyrics, until its × is pressed.
    pub fn banner(&self) -> Option<Element<'_, Msg>> {
        let is_declined = |need: &Need| self.declined.contains(&need.route);
        if self.download.is_none()
            && self.error.is_none()
            && self.need.as_ref().is_some_and(is_declined)
        {
            return None;
        }
        let (status, action) = self.status()?;
        let label = text(status).size(13).color(Color::WHITE);
        let mut content = row![container(label).max_width(220)]
            .spacing(10)
            .align_y(Alignment::Center);
        if let Some(action) = action {
            let close = button(ui::icon(icons::CLOSE, 14.0))
                .padding(7)
                .on_press(Message::Decline.into())
                .style(|_, status| button::Style {
                    background: (status == button::Status::Hovered)
                        .then_some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.16))),
                    border: Border::default().rounded(theme::PILL),
                    ..button::Style::default()
                });
            content = content
                .push(sheet_button(action, Some(Message::Download), true))
                .push(close);
        }
        let content = container(content)
            .padding(
                Padding::from([8, 8])
                    .left(16)
                    .right(if action.is_some() { 8 } else { 16 }),
            )
            .style(|_| container::Style {
                // Solid, like Re-sync: the lines are under it.
                background: Some(Background::Color(Color::from_rgb(0.26, 0.26, 0.28))),
                border: Border::default().rounded(22),
                ..container::Style::default()
            });
        Some(content.into())
    }

    /// The menu's row: what the lines are translated into, or "Off".
    pub fn menu_row<'a>(prefs: &SettingsStore) -> Element<'a, Msg> {
        let state = if prefs.translate_lyrics {
            name(&prefs.translate_language)
        } else {
            "Off"
        };
        menu_action("Translate Lyrics…", Some(state), Some(Message::Open))
    }

    pub fn sheet<'a>(&'a self, prefs: &'a SettingsStore) -> Element<'a, Msg> {
        let is_on = prefs.translate_lyrics;
        let change = |prefs| crate::Message::Settings(crate::settings::Message::Change(prefs));
        let switch = switch_row("Translate Lyrics", None, is_on, move |on| {
            change(SettingsStore {
                translate_lyrics: on,
                ..prefs.clone()
            })
        });
        let note = "Each line is translated on this computer and shown in place of the \
            romanized line. A language is downloaded once, from Mozilla.";
        let small = |words: String| text(words).size(13).color(theme::secondary());
        let ids = std::iter::once("").chain(translator::LANGUAGES.iter().map(|(id, _)| *id));
        let languages = ids.map(|id| {
            let label = if id.is_empty() {
                let own = translator::name(translator::target(""));
                format!("{} ({own})", name(id))
            } else {
                name(id).to_owned()
            };
            let color = Color {
                a: if is_on { 1.0 } else { 0.4 },
                ..theme::text()
            };
            let check: Element<'_, Msg> = if prefs.translate_language == id {
                ui::icon(song_menu::icons::CHECK, 18.0).into()
            } else {
                Space::new().height(18).into()
            };
            let pick = is_on.then(|| {
                change(SettingsStore {
                    translate_language: id.to_owned(),
                    ..prefs.clone()
                })
            });
            let label = text(label).size(14).color(color).width(Length::Fill);
            ui::clickable(row![label, check].align_y(Alignment::Center), pick, 10.0)
        });
        let languages = scrollable(column(languages).padding([0, 4]))
            // Half a row at the end shows that there are more.
            .height(LIST_HEIGHT)
            .direction(theme::no_scrollbar());
        let title = text("Translate to")
            .size(14)
            .font(theme::weight(Weight::Semibold))
            .width(Length::Fill);
        let picked = small(name(&prefs.translate_language).to_owned());
        let title = row![title, picked]
            .padding([0, 14])
            .align_y(Alignment::Center);
        let line = |words: String, button: Option<Element<'a, Msg>>| {
            row![small(words).width(Length::Fill)]
                .push(button)
                .spacing(12)
                .padding([0, 14])
                .align_y(Alignment::Center)
        };
        let status = self.status().map(|(status, action)| {
            let button = action.map(|it| sheet_button(it, Some(Message::Download), true));
            line(status, button)
        });
        let on_disk = (self.on_disk > 0).then(|| {
            let size = ui::format_bytes(self.on_disk);
            let remove = (!self.is_downloading()).then_some(Message::Remove);
            line(
                format!("Downloaded languages: {size}"),
                Some(sheet_button("Remove", remove, false)),
            )
        });
        let body = column![
            column![switch, container(small(note.to_owned())).padding([0, 14])].spacing(2),
            status,
            column![title, languages].spacing(6),
            on_disk,
        ]
        .spacing(18);
        let done = Some(super::lyrics::Message::CloseSheet);
        sheet_panel(
            "Translate Lyrics",
            sheet_button("Done", done, true),
            body.into(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use trop::player::lyrics::lyrics_service::LyricLine;

    #[test]
    fn a_translation_shows_only_under_its_own_song() {
        let services = Services::for_test();
        let song = |line: &str| {
            Arc::new(Lyrics {
                lines: vec![LyricLine::new(line, None)],
                romanized: vec![None],
                provider: None,
                gaps: Vec::new(),
            })
        };
        let (one, two) = (song("uno"), song("due"));
        let mut translation = Translation {
            of: Some((one.clone(), "en")),
            ..Translation::default()
        };
        let mut arrive = |lyrics: &Arc<Lyrics>, line: &str| {
            let lines = Ok(Outcome::Lines(vec![Some(line.to_owned())]));
            let message = Message::Translated(lyrics.clone(), "en", lines);
            let _ = translation.update(message, &services);
            [&one, &two].map(|it| translation.line(it, 0).map(str::to_owned))
        };
        assert_eq!(arrive(&one, "one"), [Some("one".to_owned()), None]);
        // The song before this one was still being translated.
        assert_eq!(arrive(&two, "two"), [Some("one".to_owned()), None]);
    }
}
