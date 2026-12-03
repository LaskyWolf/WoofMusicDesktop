//! `Trop/Profile/BadgeTally.swift` and `Shared/BadgeKind.swift`: the badges,
//! worked out from the play history, with no table of their own, so deleting
//! history can lock them again.

use std::collections::{HashMap, HashSet};

use jiff::Timestamp;
use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;

pub const STREAK_DAYS: i64 = 7;
/// Listening this long makes a day count for Good Habit.
const HABIT_MINUTES: i64 = 30;
/// This many plays makes an artist count for Pack Leader.
const PACK_PLAYS: i64 = 50;
const SHORT_MINUTES: i64 = 2;
const LONG_MINUTES: i64 = 8;
/// Shares need this much listening first, so one late song can't make a Night Owl.
const SHARE_MINUTES: i64 = 120;
const MINUTE_MS: i64 = 60_000;
const HOUR_MS: i64 = 60 * MINUTE_MS;

/// One play, as Woof Recap counts it.
#[derive(Clone, Debug, Default)]
pub struct RecapPlay {
    pub song_id: String,
    pub time: Timestamp,
    pub ms: i64,
    pub artist: Option<String>,
    pub is_episode: bool,
    /// The podcast an episode is from.
    pub show: Option<String>,
    /// How many seconds the whole song is, or 0 when that isn't known.
    pub length: i64,
    /// Added from this computer's files.
    pub is_own_file: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecapBadge {
    pub kind: BadgeKind,
    pub is_unlocked: bool,
    /// When its rule was first met. It stays earned after that. Time Bender has
    /// no date, because a show's speed is saved without one.
    pub earned_on: Option<Timestamp>,
    /// 0...1 toward unlocking.
    pub progress: f64,
    /// "4/7 days".
    pub progress_text: String,
}

/// The newest earned first, then the closest to being earned.
pub fn newest_first(badges: &mut [RecapBadge]) {
    badges.sort_by(|a, b| {
        (b.is_unlocked.cmp(&a.is_unlocked)).then_with(|| match a.is_unlocked {
            // `None` is the oldest.
            true => b.earned_on.cmp(&a.earned_on),
            false => b.progress.total_cmp(&a.progress),
        })
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BadgeKind {
    NightOwl,
    EarlyBird,
    LoyalPup,
    Streak,
    Explorer,
    PodcastSage,
    TimeBender,
    FirstSteps,
    ThousandClub,
    HundredHours,
    Marathon,
    WeekendWarrior,
    LunchBreak,
    Insomniac,
    IronPaw,
    OldFriend,
    OnRepeat,
    Superfan,
    DeepDiver,
    Collector,
    VarietyPack,
    PodcastPup,
    BingeListener,
    PrimeTime,
    AroundTheClock,
    MondayMood,
    BlackCat,
    SpookyPup,
    NewYearPup,
    MusicDay,
    AllSeasons,
    DiamondPaw,
    DogYear,
    Boomerang,
    GoodHabit,
    HighFive,
    TopDog,
    Summit,
    LongStory,
    FullBowl,
    ShortAndSweet,
    Globetrotter,
    BestBuddy,
    PackLeader,
    ComfortSong,
    Throwback,
    ShowHopper,
    Takeover,
    LongJam,
    HomeTapes,
}

pub enum Rule {
    /// A part of all the listening time, and what to call it.
    Share(f64, &'static str),
    /// A number to reach, and its unit.
    Count(i64, &'static str),
}

impl BadgeKind {
    pub const ALL: [Self; 50] = [
        Self::NightOwl,
        Self::EarlyBird,
        Self::LoyalPup,
        Self::Streak,
        Self::Explorer,
        Self::PodcastSage,
        Self::TimeBender,
        Self::FirstSteps,
        Self::ThousandClub,
        Self::HundredHours,
        Self::Marathon,
        Self::WeekendWarrior,
        Self::LunchBreak,
        Self::Insomniac,
        Self::IronPaw,
        Self::OldFriend,
        Self::OnRepeat,
        Self::Superfan,
        Self::DeepDiver,
        Self::Collector,
        Self::VarietyPack,
        Self::PodcastPup,
        Self::BingeListener,
        Self::PrimeTime,
        Self::AroundTheClock,
        Self::MondayMood,
        Self::BlackCat,
        Self::SpookyPup,
        Self::NewYearPup,
        Self::MusicDay,
        Self::AllSeasons,
        Self::DiamondPaw,
        Self::DogYear,
        Self::Boomerang,
        Self::GoodHabit,
        Self::HighFive,
        Self::TopDog,
        Self::Summit,
        Self::LongStory,
        Self::FullBowl,
        Self::ShortAndSweet,
        Self::Globetrotter,
        Self::BestBuddy,
        Self::PackLeader,
        Self::ComfortSong,
        Self::Throwback,
        Self::ShowHopper,
        Self::Takeover,
        Self::LongJam,
        Self::HomeTapes,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::NightOwl => "Night Owl",
            Self::EarlyBird => "Early Bird",
            Self::LoyalPup => "Loyal Pup",
            Self::Streak => "Streak Dragon",
            Self::Explorer => "Explorer",
            Self::PodcastSage => "Podcast Sage",
            Self::TimeBender => "Time Bender",
            Self::FirstSteps => "First Steps",
            Self::ThousandClub => "Thousand Club",
            Self::HundredHours => "Hundred Hours",
            Self::Marathon => "Marathon",
            Self::WeekendWarrior => "Weekend Warrior",
            Self::LunchBreak => "Lunch Break",
            Self::Insomniac => "Insomniac",
            Self::IronPaw => "Iron Paw",
            Self::OldFriend => "Old Friend",
            Self::OnRepeat => "On Repeat",
            Self::Superfan => "Superfan",
            Self::DeepDiver => "Deep Diver",
            Self::Collector => "Collector",
            Self::VarietyPack => "Variety Pack",
            Self::PodcastPup => "Podcast Pup",
            Self::BingeListener => "Binge Listener",
            Self::PrimeTime => "Prime Time",
            Self::AroundTheClock => "Around the Clock",
            Self::MondayMood => "Monday Mood",
            Self::BlackCat => "Black Cat",
            Self::SpookyPup => "Spooky Pup",
            Self::NewYearPup => "New Year Pup",
            Self::MusicDay => "Music Day",
            Self::AllSeasons => "All Seasons",
            Self::DiamondPaw => "Diamond Paw",
            Self::DogYear => "Dog Year",
            Self::Boomerang => "Boomerang",
            Self::GoodHabit => "Good Habit",
            Self::HighFive => "High Five",
            Self::TopDog => "Top Dog",
            Self::Summit => "Summit",
            Self::LongStory => "Long Story",
            Self::FullBowl => "Full Bowl",
            Self::ShortAndSweet => "Short and Sweet",
            Self::Globetrotter => "Globetrotter",
            Self::BestBuddy => "Best Buddy",
            Self::PackLeader => "Pack Leader",
            Self::ComfortSong => "Comfort Song",
            Self::Throwback => "Throwback",
            Self::ShowHopper => "Show Hopper",
            Self::Takeover => "Takeover",
            Self::LongJam => "Long Jam",
            Self::HomeTapes => "Home Tapes",
        }
    }

    pub fn rule(self) -> Rule {
        match self {
            Self::NightOwl => Rule::Share(0.4, "after midnight"),
            Self::EarlyBird => Rule::Share(0.3, "before 9 am"),
            Self::LoyalPup => Rule::Count(50, "plays"),
            Self::Streak => Rule::Count(STREAK_DAYS, "days"),
            Self::Explorer => Rule::Count(50, "artists"),
            Self::PodcastSage => Rule::Count(10, "h"),
            Self::TimeBender => Rule::Count(1, "shows"),
            Self::FirstSteps => Rule::Count(10, "plays"),
            Self::ThousandClub => Rule::Count(1000, "plays"),
            Self::HundredHours => Rule::Count(100, "h"),
            Self::Marathon => Rule::Count(180, "min in a day"),
            Self::WeekendWarrior => Rule::Share(0.4, "on weekends"),
            Self::LunchBreak => Rule::Share(0.25, "at lunch"),
            Self::Insomniac => Rule::Count(10, "nights"),
            Self::IronPaw => Rule::Count(30, "days"),
            Self::OldFriend => Rule::Count(100, "days"),
            Self::OnRepeat => Rule::Count(10, "plays in a day"),
            Self::Superfan => Rule::Count(300, "plays"),
            Self::DeepDiver => Rule::Count(25, "songs"),
            Self::Collector => Rule::Count(500, "songs"),
            Self::VarietyPack => Rule::Count(15, "artists in a day"),
            Self::PodcastPup => Rule::Count(60, "min"),
            Self::BingeListener => Rule::Count(5, "episodes in a day"),
            Self::PrimeTime => Rule::Share(0.4, "in the evening"),
            Self::AroundTheClock => Rule::Count(24, "hours"),
            Self::MondayMood => Rule::Count(10, "Mondays"),
            Self::BlackCat => Rule::Count(1, "day"),
            Self::SpookyPup => Rule::Count(1, "day"),
            Self::NewYearPup => Rule::Count(1, "day"),
            Self::MusicDay => Rule::Count(1, "day"),
            Self::AllSeasons => Rule::Count(12, "months"),
            Self::DiamondPaw => Rule::Count(100, "days"),
            Self::DogYear => Rule::Count(365, "days"),
            Self::Boomerang => Rule::Count(7, "days away"),
            Self::GoodHabit => Rule::Count(30, "days"),
            Self::HighFive => Rule::Count(100, "plays"),
            Self::TopDog => Rule::Count(5000, "plays"),
            Self::Summit => Rule::Count(500, "h"),
            Self::LongStory => Rule::Count(90, "min in a day"),
            Self::FullBowl => Rule::Count(40, "songs in a day"),
            Self::ShortAndSweet => Rule::Count(10, "songs"),
            Self::Globetrotter => Rule::Count(200, "artists"),
            Self::BestBuddy => Rule::Count(30, "days"),
            Self::PackLeader => Rule::Count(10, "artists"),
            Self::ComfortSong => Rule::Count(20, "days"),
            Self::Throwback => Rule::Count(180, "days"),
            Self::ShowHopper => Rule::Count(10, "shows"),
            Self::Takeover => Rule::Count(25, "plays in a day"),
            Self::LongJam => Rule::Count(10, "songs"),
            Self::HomeTapes => Rule::Count(5, "songs"),
        }
    }

    pub fn summary(self) -> String {
        match self.rule() {
            Rule::Share(needed, _) => {
                let when = match self {
                    Self::NightOwl => "between midnight and 5 am",
                    Self::EarlyBird => "between 5 and 9 am",
                    Self::LunchBreak => "between noon and 2 pm",
                    Self::PrimeTime => "between 8 pm and midnight",
                    _ => "on weekends",
                };
                let percent = (needed * 100.0).round();
                format!("{percent}% of your listening {when}")
            }
            Rule::Count(goal, _) => self.count_summary(goal),
        }
    }

    fn count_summary(self, goal: i64) -> String {
        match self {
            Self::LoyalPup => format!("Played one song {goal} times"),
            Self::Streak | Self::IronPaw | Self::DiamondPaw => {
                format!("Listened {goal} days in a row")
            }
            Self::Explorer | Self::Globetrotter => {
                format!("Played songs by {goal} different artists")
            }
            Self::PodcastSage => format!("Listened to {goal} hours of episodes"),
            Self::TimeBender => "Played a show at a speed other than 1×".into(),
            Self::FirstSteps => format!("Played your first {goal} songs"),
            Self::HundredHours | Self::Summit => format!("Listened for {goal} hours"),
            Self::Marathon => format!("Listened for {} hours in a single day", goal / 60),
            Self::Insomniac => format!("Listened between 3 and 5 am on {goal} nights"),
            Self::OldFriend | Self::DogYear => format!("Listened on {goal} different days"),
            Self::OnRepeat => format!("Played one song {goal} times in a single day"),
            Self::Superfan => format!("Played one artist {goal} times"),
            Self::DeepDiver => format!("Played {goal} different songs by one artist"),
            Self::Collector => format!("Played {goal} different songs"),
            Self::VarietyPack => format!("Played {goal} different artists in a single day"),
            Self::PodcastPup => "Listened to your first hour of episodes".into(),
            Self::BingeListener => format!("Played {goal} episodes in a single day"),
            Self::AroundTheClock => "Listened at every hour of the day".into(),
            Self::MondayMood => format!("Listened on {goal} Mondays"),
            Self::BlackCat => "Listened on a Friday the 13th".into(),
            Self::SpookyPup => "Listened on Halloween".into(),
            Self::NewYearPup => "Listened on New Year’s Day".into(),
            Self::MusicDay => "Listened on World Music Day, June 21".into(),
            Self::AllSeasons => format!("Listened in all {goal} months of the year"),
            Self::Boomerang => format!("Came back after {goal} days away"),
            Self::GoodHabit => {
                format!("Listened for {HABIT_MINUTES} minutes on {goal} different days")
            }
            Self::LongStory => {
                format!("Listened to one episode for {goal} minutes in a single day")
            }
            Self::FullBowl => format!("Played {goal} different songs in a single day"),
            Self::ShortAndSweet => {
                format!("Played {goal} different songs under {SHORT_MINUTES} minutes long")
            }
            Self::LongJam => {
                format!("Played {goal} different songs over {LONG_MINUTES} minutes long")
            }
            Self::BestBuddy => format!("Played one artist on {goal} different days"),
            Self::PackLeader => format!("Played {goal} artists {PACK_PLAYS} times each"),
            Self::ComfortSong => format!("Played one song on {goal} different days"),
            Self::Throwback => format!("Played a song again after {goal} days"),
            Self::ShowHopper => format!("Played episodes of {goal} different shows"),
            Self::Takeover => format!("Played one artist {goal} times in a single day"),
            Self::HomeTapes => format!("Played {goal} songs you added from Files"),
            _ => format!("Played {} songs", grouped(goal)),
        }
    }
}

/// 5000 → "5,000".
pub fn grouped(number: i64) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// Adds up the plays one at a time, oldest first, so each badge gets the day
/// it was earned.
#[derive(Default)]
struct BadgeTally<'a> {
    earned: HashMap<BadgeKind, Timestamp>,
    /// The most any one song, artist or day has reached.
    best: HashMap<BadgeKind, i64>,
    changed_speed: bool,

    plays: i64,
    ms: i64,
    episode_ms: i64,
    share_ms: HashMap<BadgeKind, i64>,
    days: i64,
    run: i64,
    mondays: i64,
    habit_days: i64,
    pack_artists: i64,
    hours: HashSet<i8>,
    months: HashSet<i8>,
    late_nights: HashSet<Date>,
    shows: HashSet<&'a str>,
    short_songs: HashSet<&'a str>,
    long_songs: HashSet<&'a str>,
    own_files: HashSet<&'a str>,
    song_plays: HashMap<&'a str, i64>,
    song_days: HashMap<&'a str, i64>,
    last_played: HashMap<&'a str, Date>,
    artist_plays: HashMap<&'a str, i64>,
    artist_days: HashMap<&'a str, i64>,
    artist_songs: HashMap<&'a str, HashSet<&'a str>>,

    // The day being added up.
    day: Option<Date>,
    day_ms: i64,
    day_songs: HashMap<&'a str, i64>,
    day_artists: HashMap<&'a str, i64>,
    day_episodes: HashMap<&'a str, i64>,
}

/// Every badge. `plays` are oldest first, and `changed_speed` is whether any
/// show has a speed other than 1×.
pub fn badges(plays: &[RecapPlay], changed_speed: bool, tz: &TimeZone) -> Vec<RecapBadge> {
    let mut tally = BadgeTally::default();
    for play in plays {
        tally.add(play, tz);
    }
    // After the plays, so none of them gives Time Bender its date.
    tally.changed_speed = changed_speed;
    BadgeKind::ALL.map(|kind| tally.badge(kind)).into()
}

/// Adds one, and returns how many there are now.
fn count_one<'a>(counts: &mut HashMap<&'a str, i64>, key: &'a str) -> i64 {
    let count = counts.entry(key).or_default();
    *count += 1;
    *count
}

fn days_between(from: Date, to: Date) -> i64 {
    from.until(to).map_or(0, |span| i64::from(span.get_days()))
}

impl<'a> BadgeTally<'a> {
    fn add(&mut self, play: &'a RecapPlay, tz: &TimeZone) {
        let clock = play.time.to_zoned(tz.clone());
        let today = clock.date();
        self.start_day(today);

        self.plays += 1;
        self.ms += play.ms;
        let habit = HABIT_MINUTES * MINUTE_MS;
        if self.day_ms < habit && self.day_ms + play.ms >= habit {
            self.habit_days += 1;
        }
        self.day_ms += play.ms;
        self.raise(BadgeKind::Marathon, self.day_ms / MINUTE_MS);
        self.add_hour(clock.hour(), today, play.ms);
        if play.is_episode {
            self.add_episode(play);
        } else {
            self.add_song(play, today);
        }

        for kind in BadgeKind::ALL {
            if !self.earned.contains_key(&kind) && self.is_met(kind) {
                self.earned.insert(kind, play.time);
            }
        }
    }

    fn start_day(&mut self, today: Date) {
        if self.day == Some(today) {
            return;
        }
        let gap = self.day.map(|day| days_between(day, today));
        if let Some(gap) = gap {
            self.raise(BadgeKind::Boomerang, gap - 1);
        }
        self.run = if gap == Some(1) { self.run + 1 } else { 1 };
        self.raise(BadgeKind::Streak, self.run);
        self.day = Some(today);
        self.days += 1;
        self.day_ms = 0;
        self.day_songs.clear();
        self.day_artists.clear();
        self.day_episodes.clear();

        self.months.insert(today.month());
        if today.weekday() == Weekday::Monday {
            self.mondays += 1;
        }
        let special = match (today.month(), today.day()) {
            (10, 31) => Some(BadgeKind::SpookyPup),
            (1, 1) => Some(BadgeKind::NewYearPup),
            (6, 21) => Some(BadgeKind::MusicDay),
            (_, 13) if today.weekday() == Weekday::Friday => Some(BadgeKind::BlackCat),
            _ => None,
        };
        if let Some(kind) = special {
            self.raise(kind, 1);
        }
    }

    fn add_hour(&mut self, hour: i8, today: Date, ms: i64) {
        self.hours.insert(hour);
        // ponytail: Saturday and Sunday; on the iPhone the weekend follows its region.
        let is_weekend = matches!(today.weekday(), Weekday::Saturday | Weekday::Sunday);
        for (kind, counts) in [
            (BadgeKind::NightOwl, hour < 5),
            (BadgeKind::EarlyBird, (5..9).contains(&hour)),
            (BadgeKind::LunchBreak, (12..14).contains(&hour)),
            (BadgeKind::PrimeTime, hour >= 20),
            (BadgeKind::WeekendWarrior, is_weekend),
        ] {
            if counts {
                *self.share_ms.entry(kind).or_default() += ms;
            }
        }
        if (3..5).contains(&hour) {
            self.late_nights.insert(today);
        }
    }

    fn add_episode(&mut self, play: &'a RecapPlay) {
        self.episode_ms += play.ms;
        let listened = self.day_episodes.entry(&play.song_id).or_default();
        *listened += play.ms;
        let minutes = *listened / MINUTE_MS;
        self.raise(BadgeKind::LongStory, minutes);
        self.raise(BadgeKind::BingeListener, self.day_episodes.len() as i64);
        self.shows.extend(play.show.as_deref());
    }

    fn add_song(&mut self, play: &'a RecapPlay, today: Date) {
        let song = play.song_id.as_str();
        let plays = count_one(&mut self.song_plays, song);
        let plays_today = count_one(&mut self.day_songs, song);
        if plays_today == 1 {
            let days = count_one(&mut self.song_days, song);
            self.raise(BadgeKind::ComfortSong, days);
        }
        self.raise(BadgeKind::LoyalPup, plays);
        self.raise(BadgeKind::OnRepeat, plays_today);
        self.raise(BadgeKind::FullBowl, self.day_songs.len() as i64);
        if let Some(last) = self.last_played.insert(song, today) {
            self.raise(BadgeKind::Throwback, days_between(last, today));
        }
        self.sort_song(play);
        if let Some(artist) = play.artist.as_deref() {
            self.add_artist(artist, song);
        }
    }

    /// Files `play`'s song under short, long and own files.
    fn sort_song(&mut self, play: &'a RecapPlay) {
        let song = play.song_id.as_str();
        if play.length > 0 && play.length < SHORT_MINUTES * 60 {
            self.short_songs.insert(song);
        }
        if play.length > LONG_MINUTES * 60 {
            self.long_songs.insert(song);
        }
        if play.is_own_file {
            self.own_files.insert(song);
        }
    }

    fn add_artist(&mut self, artist: &'a str, song: &'a str) {
        let plays = count_one(&mut self.artist_plays, artist);
        if plays == PACK_PLAYS {
            self.pack_artists += 1;
        }
        let plays_today = count_one(&mut self.day_artists, artist);
        if plays_today == 1 {
            let days = count_one(&mut self.artist_days, artist);
            self.raise(BadgeKind::BestBuddy, days);
        }
        let songs = self.artist_songs.entry(artist).or_default();
        songs.insert(song);
        let songs = songs.len() as i64;
        self.raise(BadgeKind::Superfan, plays);
        self.raise(BadgeKind::Takeover, plays_today);
        self.raise(BadgeKind::VarietyPack, self.day_artists.len() as i64);
        self.raise(BadgeKind::DeepDiver, songs);
    }

    fn raise(&mut self, kind: BadgeKind, value: i64) {
        let best = self.best.entry(kind).or_default();
        *best = value.max(*best);
    }

    fn count(&self, kind: BadgeKind) -> i64 {
        use BadgeKind::*;
        let best = |kind| self.best.get(&kind).copied().unwrap_or(0);
        match kind {
            IronPaw | DiamondPaw => best(Streak),
            Explorer | Globetrotter => self.artist_plays.len() as i64,
            PodcastSage => self.episode_ms / HOUR_MS,
            PodcastPup => self.episode_ms / MINUTE_MS,
            TimeBender => i64::from(self.changed_speed),
            FirstSteps | HighFive | ThousandClub | TopDog => self.plays,
            HundredHours | Summit => self.ms / HOUR_MS,
            Insomniac => self.late_nights.len() as i64,
            OldFriend | DogYear => self.days,
            Collector => self.song_plays.len() as i64,
            AroundTheClock => self.hours.len() as i64,
            MondayMood => self.mondays,
            AllSeasons => self.months.len() as i64,
            GoodHabit => self.habit_days,
            PackLeader => self.pack_artists,
            ShortAndSweet => self.short_songs.len() as i64,
            LongJam => self.long_songs.len() as i64,
            ShowHopper => self.shows.len() as i64,
            HomeTapes => self.own_files.len() as i64,
            _ => best(kind),
        }
    }

    fn share(&self, kind: BadgeKind) -> f64 {
        let ms = self.share_ms.get(&kind).copied().unwrap_or(0);
        ms as f64 / self.ms.max(1) as f64
    }

    fn is_met(&self, kind: BadgeKind) -> bool {
        match kind.rule() {
            Rule::Share(needed, _) => {
                self.ms >= SHARE_MINUTES * MINUTE_MS && self.share(kind) >= needed
            }
            Rule::Count(goal, _) => self.count(kind) >= goal,
        }
    }

    fn badge(&self, kind: BadgeKind) -> RecapBadge {
        let (progress, progress_text) = match kind.rule() {
            Rule::Share(needed, label) => {
                let minutes = self.ms / MINUTE_MS;
                let share = self.share(kind);
                let enough = (minutes as f64 / SHARE_MINUTES as f64).min(1.0);
                let text = if minutes >= SHARE_MINUTES {
                    format!("{}% {label}", (share * 100.0) as i64)
                } else {
                    format!("{minutes}/{SHARE_MINUTES} min listened")
                };
                (share / needed * enough, text)
            }
            Rule::Count(goal, unit) => {
                let value = self.count(kind);
                let text = format!("{}/{} {unit}", grouped(value.min(goal)), grouped(goal));
                (value as f64 / goal as f64, text)
            }
        };
        let earned_on = self.earned.get(&kind).copied();
        RecapBadge {
            kind,
            is_unlocked: earned_on.is_some() || self.is_met(kind),
            earned_on,
            progress: progress.clamp(0.0, 1.0),
            progress_text,
        }
    }
}

/// The badge cases of the mobile app's scripts/check_rules.py.
#[cfg(test)]
mod tests {
    use super::BadgeKind::*;
    use super::*;

    const HOUR: i64 = 3600;

    /// Two hours ahead of GMT.
    fn zone() -> TimeZone {
        TimeZone::fixed(jiff::tz::offset(2))
    }

    /// Day 20,000 after 1970 is a Friday.
    fn at(day: i64, hour: i64) -> RecapPlay {
        RecapPlay {
            song_id: "a".into(),
            time: Timestamp::from_second(day * 24 * HOUR + (hour - 2) * HOUR).unwrap(),
            ms: MINUTE_MS,
            artist: Some("A".into()),
            ..RecapPlay::default()
        }
    }

    fn day(day: i64) -> RecapPlay {
        at(day, 20)
    }

    fn song(play: RecapPlay, id: i64) -> RecapPlay {
        RecapPlay {
            song_id: id.to_string(),
            ..play
        }
    }

    fn by(play: RecapPlay, artist: i64) -> RecapPlay {
        RecapPlay {
            artist: Some(artist.to_string()),
            ..play
        }
    }

    fn minutes(play: RecapPlay, minutes: i64) -> RecapPlay {
        RecapPlay {
            ms: minutes * MINUTE_MS,
            ..play
        }
    }

    fn episode(play: RecapPlay, show: &str) -> RecapPlay {
        RecapPlay {
            is_episode: true,
            show: Some(show.into()),
            ..play
        }
    }

    fn earned(plays: impl IntoIterator<Item = RecapPlay>) -> HashSet<BadgeKind> {
        let plays: Vec<_> = plays.into_iter().collect();
        let badges = badges(&plays, false, &zone());
        let unlocked = badges.iter().filter(|badge| badge.is_unlocked);
        unlocked.map(|badge| badge.kind).collect()
    }

    #[track_caller]
    fn check(plays: impl IntoIterator<Item = RecapPlay>, expected: &[BadgeKind]) {
        assert_eq!(earned(plays), expected.iter().copied().collect());
    }

    #[test]
    fn every_badge_has_its_own_name() {
        let names: HashSet<_> = BadgeKind::ALL.iter().map(|kind| kind.name()).collect();
        assert_eq!(names.len(), 50);
        assert_eq!(TopDog.summary(), "Played 5,000 songs");
        assert_eq!(Marathon.summary(), "Listened for 3 hours in a single day");
        check([], &[]);
    }

    #[test]
    fn shares_need_enough_listening() {
        assert!(earned((0..2).map(|n| minutes(at(20_000 + n, 0), 60))).contains(&NightOwl));
        assert!(!earned([minutes(at(20_000, 0), 119)]).contains(&NightOwl));
        check([minutes(day(20_000), 120)], &[PrimeTime]);
    }

    #[test]
    fn days_streaks_and_special_dates() {
        check((0..7).map(|n| song(day(20_000 + n), n)), &[Streak]);
        check([0, 1, 2, 3, 5, 6, 7].map(|n| song(day(20_000 + n), n)), &[]);
        // Halloween, a Friday the 13th, New Year's Day and June 21, with more
        // than a week between them.
        check(
            [20_027, 20_070, 20_089, 20_260].map(|n| song(day(n), n)),
            &[SpookyPup, BlackCat, NewYearPup, MusicDay, Boomerang],
        );
        check([day(20_000), day(20_180)], &[Boomerang, Throwback]);
        check([day(20_000), day(20_007)], &[]);
        assert!(earned((0..24).map(|hour| at(20_000, hour))).contains(&AroundTheClock));
        let month = earned((0..30).map(|n| minutes(day(20_000 + n), 30)));
        assert!(month.is_superset(&HashSet::from([IronPaw, GoodHabit, BestBuddy])));
    }

    #[test]
    fn songs_and_artists() {
        check((0..10).map(|_| day(20_000)), &[FirstSteps, OnRepeat]);
        let forty = (0..40).map(|n| by(song(day(20_000), n), n % 2));
        check(forty, &[FirstSteps, FullBowl]);
        let takeover = (0..25).map(|n| song(day(20_000), n % 5));
        check(takeover, &[FirstSteps, Takeover]);
        let comfort = (0..20).map(|n| day(20_000 + n * 2));
        check(comfort, &[FirstSteps, ComfortSong]);
        let pack = |plays| (0..plays).map(|n| by(song(day(20_000 + n / 20), n), n % 10));
        assert!(earned(pack(500)).contains(&PackLeader));
        assert!(!earned(pack(499)).contains(&PackLeader));
    }

    #[test]
    fn episodes() {
        let story = (20..22).map(|hour| episode(minutes(at(20_000, hour), 45), "S"));
        check(story, &[PodcastPup, LongStory]);
        let shows = (0..10).map(|n| episode(song(day(20_000 + n * 2), n), &n.to_string()));
        check(shows, &[FirstSteps, ShowHopper]);
    }

    #[test]
    fn lengths_and_own_files() {
        let ten = |length, is_own_file| {
            let plays = (0..10).map(|n| RecapPlay {
                length,
                is_own_file,
                ..song(day(20_000), n)
            });
            let mut found = earned(plays);
            found.remove(&FirstSteps);
            found
        };
        for length in [0, 120, 480] {
            assert!(ten(length, false).is_empty());
        }
        assert_eq!(ten(119, false), HashSet::from([ShortAndSweet]));
        assert_eq!(ten(481, false), HashSet::from([LongJam]));
        assert_eq!(ten(0, true), HashSet::from([HomeTapes]));
    }

    #[test]
    fn a_share_that_drops_keeps_its_badge_and_day() {
        let plays = [minutes(at(20_000, 1), 130), minutes(at(20_001, 10), 900)];
        let owl = &badges(&plays, false, &zone())[0];
        assert_eq!((owl.kind, owl.earned_on), (NightOwl, Some(plays[0].time)));
        assert!(owl.is_unlocked && owl.progress < 1.0);
    }

    /// Time Bender has no date, so it comes after the badges that have one,
    /// and before the ones still to earn.
    #[test]
    fn the_newest_badges_come_first() {
        let mut shelf = badges(&[day(20_000), day(20_180)], true, &zone());
        newest_first(&mut shelf);
        let first: HashSet<_> = shelf[..2].iter().map(|badge| badge.kind).collect();
        assert_eq!(first, HashSet::from([Boomerang, Throwback]));
        assert_eq!((shelf[2].kind, shelf[2].earned_on), (TimeBender, None));
        assert!(shelf[3..].iter().all(|badge| !badge.is_unlocked));
        assert!(shelf[3].progress >= shelf[49].progress);
    }
}
