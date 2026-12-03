//! History and Activity: their state and messages. They show in the dock's
//! Recent panel and the bell's card (`popover`);
//! `trop::history` and `trop::activity` do the reading and merging.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::Task;
use trop::activity::activity_store::{self, ActivityItem, SeenIds};
use trop::activity::release_feed::ReleaseFeed;
use trop::database::database_service::{DatabaseService, HistoryEntry};
use trop::history::history_view_model::{HistoryViewModel, RemoteSection};
use trop::networking::models::yt_item::SongItem;

use crate::services::Services;
use crate::{Message, Route};

/// Activity's last load is reused for this long when the page opens again.
const FRESH_FOR: Duration = Duration::from_secs(60 * 60);
/// Swift `GlyphScript.bellRing`: seconds, then the bell's angle in degrees.
const RING: [(f32, f32); 7] = [
    (0.0, 0.0),
    (0.12, 24.0),
    (0.26, -20.0),
    (0.4, 14.0),
    (0.54, -9.0),
    (0.68, 4.0),
    (0.86, 0.0),
];

#[derive(Default)]
pub struct Feeds {
    pub history: HistoryViewModel,
    /// The history's search field.
    pub query: String,
    /// The new releases; `None` until the first load ends.
    pub activity: Option<Vec<ActivityItem>>,
    /// Counts Activity loads, so one started before a sign-out is dropped.
    load: u64,
    loading: bool,
    loaded_at: Option<Instant>,
    /// Activity is on screen.
    viewing: bool,
    /// Already seen, so they're off the badge. They keep their dot until it closes.
    new_on_page: HashSet<String>,
    /// Seen and played since this session began. A load that started earlier
    /// doesn't know them, and their files are written off the UI thread.
    seen: HashSet<String>,
    heard: HashSet<String>,
    /// When a load last found unread entries that weren't there before.
    rang_at: Option<Instant>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    LocalLoaded(Result<Vec<HistoryEntry>, String>),
    /// Tagged with the session's load count, so an answer for a previous session is dropped.
    RemoteLoaded(u64, Result<Vec<RemoteSection>, String>),
    Query(String),
    /// The next page of older plays from this app.
    More,
    /// Removes a play from this app's history.
    Delete(Vec<i64>),
    ActivityLoaded(u64, Option<Vec<ActivityItem>>),
    /// Opens a release's album and marks it seen.
    Open(String, String),
}

impl Feeds {
    /// History opened: plays from this app, then YouTube Music's own history when signed in.
    pub fn enter_history(&mut self, services: &Arc<Services>, signed_in: bool) -> Task<Message> {
        let remote = if signed_in {
            let load = self.load;
            Task::perform(
                HistoryViewModel::read_remote(services.client.clone()),
                move |result| Message::Feeds(Msg::RemoteLoaded(load, result)),
            )
        } else {
            Task::none()
        };
        Task::batch([self.read_local(services), remote])
    }

    /// Reads this app's own plays, for the history and the dock.
    pub fn read_local(&self, services: &Arc<Services>) -> Task<Message> {
        let db = services.db.clone();
        let limit = self.history.local_limit();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || HistoryViewModel::read_local(&db, limit))
                    .await
                    .map_err(|error| error.to_string())?
                    .map_err(|error| error.to_string())
            },
            |result| Message::Feeds(Msg::LocalLoaded(result)),
        )
    }

    /// Activity opened: loads unless the last load is under an hour old.
    pub fn enter_activity(&mut self, services: &Arc<Services>) -> Task<Message> {
        if self.loaded_at.is_some_and(|at| at.elapsed() < FRESH_FOR) {
            return Task::none();
        }
        self.refresh_activity(services)
    }

    /// Swift `ActivityStore.refresh`. A load already running is not started twice.
    pub fn refresh_activity(&mut self, services: &Arc<Services>) -> Task<Message> {
        if self.loading {
            return Task::none();
        }
        self.loading = true;
        let load = self.load;
        let (client, db) = (services.client.clone(), services.db.clone());
        Task::perform(
            async move {
                let reader = db.clone();
                let (saved, seen) = tokio::task::spawn_blocking(move || {
                    let seen = SeenIds::default_path()
                        .map(|path| SeenIds::load(&path))
                        .unwrap_or_default();
                    (ReleaseFeed::saved_artists(&reader), seen)
                })
                .await
                .ok()?;
                let items = ReleaseFeed::items(client, saved, seen.into_iter().collect()).await?;
                // Off the UI thread: it compares every entry with hundreds of plays.
                tokio::task::spawn_blocking(move || without_heard(&db, items))
                    .await
                    .ok()
            },
            move |items| Message::Feeds(Msg::ActivityLoaded(load, items)),
        )
    }

    /// Signed out or another account: forgets both lists.
    pub fn reset(&mut self) {
        let query = std::mem::take(&mut self.query);
        *self = Self {
            load: self.load + 1,
            query,
            viewing: self.viewing,
            ..Self::default()
        };
    }

    /// Unread releases, for the dot on the bell.
    pub fn unseen(&self) -> usize {
        self.activity
            .as_deref()
            .map_or(0, trop::activity::activity_store::unseen)
    }

    /// Activity opened or closed: opening it clears the badge.
    pub fn show_activity(&mut self, open: bool) {
        self.viewing = open;
        if open {
            self.show_new();
        } else {
            self.new_on_page.clear();
        }
    }

    /// The unread entries become seen, and keep their dot while it's open.
    fn show_new(&mut self) {
        let ids = self.unread();
        self.new_on_page.extend(ids.iter().cloned());
        self.mark_seen(ids);
    }

    fn unread(&self) -> HashSet<String> {
        let items = self.activity.iter().flatten();
        let unread = items.filter(|item| !item.is_read);
        unread.map(|item| item.id.clone()).collect()
    }

    /// This entry shows a dot.
    pub fn is_new(&self, id: &str) -> bool {
        self.new_on_page.contains(id)
    }

    /// Takes the releases this song belongs to off the list and the badge.
    pub fn mark_heard(&mut self, song: &SongItem) {
        let Some(items) = &mut self.activity else {
            return;
        };
        let heard = activity_store::heard(items, song);
        if heard.is_empty() {
            return;
        }
        items.retain(|item| !heard.contains(&item.id));
        self.heard.extend(heard.iter().cloned());
        if let Some(path) = SeenIds::heard_path() {
            std::thread::spawn(move || SeenIds::save(&path, &heard));
        }
    }

    /// The bell's angle in degrees; 0 at rest.
    pub fn bell_angle(&self) -> f32 {
        (self.rang_at).map_or(0.0, |at| ring_angle(at.elapsed().as_secs_f32()))
    }

    pub fn ringing(&self) -> bool {
        let end = RING[RING.len() - 1].0;
        (self.rang_at).is_some_and(|at| at.elapsed().as_secs_f32() < end)
    }

    fn mark_seen(&mut self, ids: HashSet<String>) {
        if ids.is_empty() {
            return;
        }
        for item in self.activity.iter_mut().flatten() {
            item.is_read |= ids.contains(&item.id);
        }
        self.seen.extend(ids.iter().cloned());
        if let Some(path) = SeenIds::default_path() {
            // A small file write: off the UI thread, nothing waits for it.
            std::thread::spawn(move || SeenIds::save(&path, &ids));
        }
    }

    /// Covers of both lists' rows.
    pub fn cover_urls(&self) -> Vec<String> {
        let history = self.history.days.iter().flat_map(|day| &day.rows);
        history
            .filter_map(|row| row.song.thumbnail_url.clone())
            .chain(
                self.activity
                    .iter()
                    .flatten()
                    .filter_map(|item| item.thumbnail.clone()),
            )
            .take(crate::MAX_ROW_COVERS)
            .collect()
    }

    pub fn update(&mut self, message: Msg, services: &Arc<Services>) -> Task<Message> {
        match message {
            message @ (Msg::LocalLoaded(..)
            | Msg::RemoteLoaded(..)
            | Msg::Query(..)
            | Msg::More
            | Msg::Delete(..)) => self.update_local_loaded(message, services),
            message @ (Msg::ActivityLoaded(..) | Msg::Open(..)) => {
                self.update_activity_loaded(message)
            }
        }
    }

    fn update_local_loaded(&mut self, message: Msg, services: &Arc<Services>) -> Task<Message> {
        match message {
            Msg::LocalLoaded(Ok(entries)) => {
                self.history.set_local(entries);
                Task::none()
            }
            Msg::LocalLoaded(Err(error)) => {
                eprintln!("History could not be read: {error}");
                self.history.is_loading = false;
                Task::none()
            }
            Msg::RemoteLoaded(load, _) if load != self.load => Task::none(),
            Msg::RemoteLoaded(_, Ok(sections)) => {
                self.history.set_remote(sections);
                Task::none()
            }
            // Signed out or offline: the list stays local.
            Msg::RemoteLoaded(_, Err(error)) => {
                log::info!("YouTube Music history not loaded: {error}");
                Task::none()
            }
            Msg::Query(query) => {
                self.query = query;
                // A search looks through every play, not only those shown.
                if self.query.trim().is_empty() || self.history.load_all_local().is_none() {
                    return Task::none();
                }
                self.read_local(services)
            }
            Msg::More => match self.history.load_more_local() {
                Some(_) => self.read_local(services),
                None => Task::none(),
            },
            Msg::Delete(ids) => {
                let db = services.db.clone();
                let delete = Task::future(tokio::task::spawn_blocking(move || {
                    if let Err(error) = HistoryViewModel::delete_events(&db, &ids) {
                        eprintln!("Could not delete the play: {error}");
                    }
                }))
                .discard();
                delete.chain(self.read_local(services))
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }

    fn update_activity_loaded(&mut self, message: Msg) -> Task<Message> {
        match message {
            Msg::ActivityLoaded(load, items) => {
                if load != self.load {
                    return Task::none();
                }
                self.loading = false;
                match items {
                    Some(mut items) => {
                        items.retain(|item| !self.heard.contains(&item.id));
                        for item in &mut items {
                            item.is_read |= self.seen.contains(&item.id);
                        }
                        let known = self.unread();
                        self.activity = Some(items);
                        self.loaded_at = Some(Instant::now());
                        if !self.unread().is_subset(&known) {
                            self.rang_at = Some(Instant::now());
                        }
                        if self.viewing {
                            self.show_new();
                        }
                    }
                    // Failed (offline, signed out): keep what is shown; the next visit tries again.
                    None => {
                        self.activity.get_or_insert_default();
                    }
                }
                Task::none()
            }
            Msg::Open(id, album) => {
                self.new_on_page.remove(&id);
                self.mark_seen(HashSet::from([id]));
                Task::done(Message::Navigate(Route::Album(album)))
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }
}

/// The entries without those already played, in the history or before. Blocking.
fn without_heard(db: &DatabaseService, mut items: Vec<ActivityItem>) -> Vec<ActivityItem> {
    let history = db
        .fetch_history(Some(activity_store::HISTORY_LIMIT))
        .unwrap_or_default();
    let songs: Vec<_> = history.into_iter().filter_map(|entry| entry.song).collect();
    let mut heard = activity_store::heard_in_history(&items, &songs);
    if let Some(path) = SeenIds::heard_path() {
        SeenIds::save(&path, &heard);
        heard.extend(SeenIds::load(&path));
    }
    items.retain(|item| !heard.contains(&item.id));
    items
}

/// The bell's angle `time` seconds after it rang.
fn ring_angle(time: f32) -> f32 {
    crate::glide::through(&RING, time)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(id: &str, title: &str) -> ActivityItem {
        ActivityItem {
            id: id.into(),
            message: title.into(),
            time: None,
            thumbnail: None,
            album_id: Some(id.into()),
            release: trop::activity::release_match::ReleaseMatch {
                artist: "Mira Vale".into(),
                title: title.into(),
                album_id: id.into(),
            },
            is_read: false,
        }
    }

    /// No saved files here: `show_new` and `mark_heard` write them.
    #[test]
    fn played_and_seen_releases_stay_away_when_an_older_load_ends() {
        let services = Services::for_test();
        let mut feeds = Feeds {
            heard: HashSet::from(["played".into()]),
            seen: HashSet::from(["seen".into()]),
            ..Feeds::default()
        };
        let items = vec![
            release("played", "A"),
            release("seen", "B"),
            release("new", "C"),
        ];
        let load = |feeds: &mut Feeds, items: &[ActivityItem]| {
            let msg = Msg::ActivityLoaded(feeds.load, Some(items.to_vec()));
            let _ = feeds.update(msg, &services);
        };
        load(&mut feeds, &items);
        let ids: Vec<_> = feeds.activity.iter().flatten().map(|i| &*i.id).collect();
        assert_eq!(ids, ["seen", "new"]);
        assert_eq!(feeds.unseen(), 1);
        assert!(feeds.ringing());
        // The same unread entry doesn't ring again.
        feeds.rang_at = None;
        load(&mut feeds, &items);
        assert!(!feeds.ringing());
    }

    #[test]
    fn the_bell_swings_and_rests() {
        assert_eq!(ring_angle(0.0), 0.0);
        assert!((ring_angle(0.1199) - 24.0).abs() < 0.1);
        assert!(ring_angle(0.26) < -19.0);
        assert_eq!(ring_angle(0.86), 0.0);
        assert_eq!(ring_angle(9.0), 0.0);
    }

    #[test]
    fn history_of_a_previous_session_is_dropped_after_sign_out() {
        let services = Services::for_test();
        let mut feeds = Feeds::default();
        // A remote history read starts, then the session changes before it answers.
        let old_load = feeds.load;
        feeds.reset();
        let song = trop::networking::models::yt_item::SongItem {
            video_id: "old".into(),
            ..Default::default()
        };
        let _ = feeds.update(
            Msg::RemoteLoaded(old_load, Ok(vec![("Today".into(), vec![song])])),
            &services,
        );
        let rows: usize = feeds.history.days.iter().map(|day| day.rows.len()).sum();
        assert_eq!(rows, 0);
    }
}
