//! Settings sync with WoofMusic on iPhone: which settings sync, what their
//! values look like and how changes from both sides are merged. Both apps
//! follow `docs/settings-sync.md` in the WoofMusic repository.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::player::crossfade::TransitionSettings;
use crate::player::lyrics::lyrics_manager::LyricsProviderRegistry;
use crate::player::lyrics::providers::youtube_music_provider::YouTubeMusicLyricsProvider;
use crate::player::lyrics::translator;
use crate::player::now_playing::PlayerDefaults;
use crate::settings::settings_store::{
    COUNTRIES, SettingsStore, load_keeping_valid_keys, write_whole,
};

const AUTO_MIX: &str = "settings.autoMixEnabled";
const CROSSFADE: &str = "settings.crossfadeEnabled";
const SKIP_NON_MUSIC: &str = "settings.skipNonMusic";
const TIME_BENDER: &str = "settings.timeBender";
const TRANSLATE_TO: &str = "settings.translateLanguage";
const LYRICS_OFF: &str = "settings.disabledLyricsProviders";
const LYRICS_ORDER: &str = "lyricsProviderOrder";

/// The synced keys this app has a setting for. It keeps the other ones
/// (Wi-Fi Only downloads, the Appearance settings older versions
/// synced...) as they are.
const KEYS: [&str; 32] = [
    "settings.lyricsOffsetSeconds",
    "settings.showIntervalIndicator",
    "settings.romanizeCurrentTrack",
    "settings.translateLyrics",
    TRANSLATE_TO,
    "settings.audioQuality",
    "settings.audioNormalization",
    "settings.persistentPlayPause",
    "settings.gaplessPlayback",
    "settings.autoplaySimilar",
    "settings.infiniteRadio",
    "settings.fadeOnSwitch",
    CROSSFADE,
    "settings.crossfadeSeconds",
    AUTO_MIX,
    "settings.transitionEffects",
    "settings.persistQueue",
    SKIP_NON_MUSIC,
    "settings.hideVideos",
    "settings.hideExplicit",
    "settings.showQuickPicks",
    "settings.quickPicksSize",
    "settings.contentCountry",
    "settings.addSongsToTop",
    LYRICS_OFF,
    "settings.downloadQuality",
    "settings.autoDownloadOnLike",
    "settings.autoDownloadNewEpisodes",
    "settings.trackSearchHistory",
    "settings.trackPlayHistory",
    TIME_BENDER,
    LYRICS_ORDER,
];

type Values = BTreeMap<String, Value>;
pub type Entries = BTreeMap<String, Entry>;

/// A value and when it changed, in milliseconds since 1970.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub v: Value,
    pub t: i64,
}

impl PartialEq for Entry {
    fn eq(&self, other: &Self) -> bool {
        self.t == other.t && same(&self.v, &other.v)
    }
}

/// Numbers are compared by value: 6 equals 6.0. `true` never equals 1.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) if x.is_f64() || y.is_f64() => {
            x.as_f64() == y.as_f64()
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(key, x)| y.get(key).is_some_and(|y| same(x, y)))
        }
        _ => a == b,
    }
}

/// Records this device's changes: `local` holds the values it has.
fn capture(local: &Values, entries: Option<&Entries>, now: i64) -> Entries {
    let mut result = entries.cloned().unwrap_or_default();
    for (key, value) in local {
        let t = match (entries, result.get(key)) {
            (None, _) => 0,
            (_, None) => now,
            (_, Some(entry)) if same(&entry.v, value) => continue,
            (_, Some(entry)) => now.max(entry.t.saturating_add(1)),
        };
        result.insert(
            key.clone(),
            Entry {
                v: value.clone(),
                t,
            },
        );
    }
    result
}

/// For each key, the entry with the higher time; `remote` when they are equal.
pub fn merge(entries: &Entries, remote: &Entries) -> Entries {
    let mut result = remote.clone();
    for (key, entry) in entries {
        if remote.get(key).is_none_or(|remote| entry.t > remote.t) {
            result.insert(key.clone(), entry.clone());
        }
    }
    result
}

/// The settings that sync, as this app holds them.
#[derive(Clone, Debug, PartialEq)]
pub struct SyncedSettings {
    pub prefs: SettingsStore,
    pub transitions: TransitionSettings,
    pub skip_non_music: bool,
}

impl Default for SyncedSettings {
    fn default() -> Self {
        Self {
            prefs: SettingsStore::default(),
            transitions: TransitionSettings::default(),
            skip_non_music: PlayerDefaults::default().skip_non_music,
        }
    }
}

impl SyncedSettings {
    /// Every key of `KEYS`. `TIME_BENDER` only when it's true: it never turns
    /// false again on the account.
    fn values(&self) -> Values {
        let mut all = fields(&self.prefs);
        all.extend(fields(&self.transitions));
        all.insert(SKIP_NON_MUSIC.into(), self.skip_non_music.into());
        if !self.prefs.time_bender {
            all.remove(TIME_BENDER);
        }
        for key in [LYRICS_ORDER, LYRICS_OFF] {
            if let Some(Value::Array(ids)) = all.get_mut(key) {
                ids.retain(is_synced_provider);
            }
        }
        KEYS.iter()
            .filter_map(|key| Some(((*key).to_owned(), all.remove(*key)?)))
            .collect()
    }

    /// `ids` from another device, with YouTube Music where it is here.
    fn with_own_provider(&self, key: &str, ids: &Value) -> Value {
        let mut ids = ids.as_array().cloned().unwrap_or_default();
        let own = YouTubeMusicLyricsProvider::ID;
        let here = match key {
            LYRICS_OFF => self.prefs.disabled_lyrics_providers.clone(),
            // An empty list is the default order.
            _ if ids.is_empty() => Vec::new(),
            _ => self.prefs.lyrics_settings().provider_order,
        };
        if let Some(at) = here.iter().position(|id| id == own) {
            ids.insert(at.min(ids.len()), own.into());
        }
        ids.into()
    }

    /// Takes a value from another device; leaves the settings alone when its
    /// type is wrong or this app doesn't offer it.
    fn apply(&mut self, key: &str, value: &Value) {
        if !KEYS.contains(&key) || !is_offered(key, value) {
            return;
        }
        let merged = [LYRICS_ORDER, LYRICS_OFF]
            .contains(&key)
            .then(|| self.with_own_provider(key, value));
        let value = merged.as_ref().unwrap_or(value);
        if key == SKIP_NON_MUSIC {
            self.skip_non_music = value.as_bool().unwrap_or(self.skip_non_music);
        } else if let Some(prefs) = with_field(&self.prefs, key, value) {
            self.prefs = prefs;
        } else if let Some(transitions) = with_field(&self.transitions, key, value) {
            self.transitions = transitions;
        }
    }
}

fn fields(settings: &impl Serialize) -> serde_json::Map<String, Value> {
    match serde_json::to_value(settings) {
        Ok(Value::Object(fields)) => fields,
        _ => Default::default(),
    }
}

/// `settings` with one field changed; `None` when it has no such field or
/// `value` isn't exactly what the field holds.
fn with_field<T: Serialize + DeserializeOwned>(
    settings: &T,
    key: &str,
    value: &Value,
) -> Option<T> {
    let mut all = fields(settings);
    // A whole number may come as 2.0.
    *all.get_mut(key)? = match value.as_f64() {
        Some(number) if number == f64::from(number as i32) => (number as i32).into(),
        _ => value.clone(),
    };
    let changed = serde_json::from_value(all.into()).ok()?;
    same(fields(&changed).get(key)?, value).then_some(changed)
}

/// WoofMusic Desktop 2.2.1 and older reject a list with YouTube Music in it,
/// so each device keeps that provider's place to itself.
fn is_synced_provider(id: &Value) -> bool {
    id != YouTubeMusicLyricsProvider::ID
}

/// Whether Settings can show `value`. Its type is checked when it's applied.
fn is_offered(key: &str, value: &Value) -> bool {
    let within = |low, high| value.as_f64().is_some_and(|n| (low..=high).contains(&n));
    match key {
        "settings.lyricsOffsetSeconds" => within(-10.0, 10.0),
        "settings.crossfadeSeconds" => within(1.0, 12.0),
        "settings.transitionEffects" => within(0.0, 1.0),
        TIME_BENDER => *value == Value::Bool(true),
        "settings.contentCountry" => value.as_str().is_some_and(|c| COUNTRIES.contains(&c)),
        // Empty is the device's language.
        TRANSLATE_TO => value.as_str().is_some_and(|id| {
            id.is_empty() || translator::LANGUAGES.iter().any(|(it, _)| *it == id)
        }),
        LYRICS_OFF | LYRICS_ORDER => value.as_array().is_some_and(|ids| {
            ids.iter().enumerate().all(|(at, id)| {
                is_synced_provider(id)
                    && id
                        .as_str()
                        .is_some_and(|id| LyricsProviderRegistry::DEFAULT_ORDER.contains(&id))
                    && !ids[..at].contains(id)
            })
        }),
        _ => true,
    }
}

/// What sync remembers between launches. It belongs to one code.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncState {
    /// This device's copy of the account's values; `None` until the first capture.
    pub entries: Option<Entries>,
    /// Each setting's value when it was last compared with `entries`. Only a
    /// setting that is different now was changed here. Comparing with
    /// `entries` instead would overwrite the values this app can't apply and
    /// those saved before it had the setting.
    seen: Values,
    /// When the last sync finished, in milliseconds since 1970.
    pub last_sync: Option<i64>,
    /// Woof Cloud no longer has the account: nothing syncs on its own.
    pub stopped: bool,
}

impl SyncState {
    /// `settings_sync.json` next to the settings.
    pub fn default_path() -> Option<PathBuf> {
        SettingsStore::default_path().map(|path| path.with_file_name("settings_sync.json"))
    }

    /// A missing or unreadable file reads as a device that joins the account:
    /// the account's values win.
    pub fn load(path: &Path) -> Self {
        load_keeping_valid_keys(path)
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        write_whole(path, &serde_json::to_vec(self)?)
    }

    /// Records what changed here and returns the entries to sync.
    pub fn capture(&mut self, settings: &SyncedSettings, now: i64) -> &Entries {
        let defaults = SyncedSettings::default().values();
        let mut local = settings.values();
        local.retain(|key, value| {
            let entry = self.entries.as_ref().and_then(|entries| entries.get(key));
            let before = match (entry, self.seen.get(key)) {
                (None, _) => defaults.get(key),
                // Saved before this app had the setting: `finish` applies it.
                (Some(_), None) => return false,
                (Some(_), seen) => seen,
            };
            let changed = before.is_none_or(|before| !same(before, value));
            self.seen.insert(key.clone(), value.clone());
            changed
        });
        let entries = capture(&local, self.entries.as_ref(), now);
        self.entries.insert(entries)
    }

    /// Step 5 of a sync, with what `WoofCloud::sync` returned: applies the
    /// newer values to `settings`. `true` when this device has changes the
    /// account doesn't: sync again.
    pub fn finish(&mut self, settings: &mut SyncedSettings, merged: &Entries, now: i64) -> bool {
        let before = self.capture(settings, now).clone();
        let result = merge(&before, merged);
        for (key, entry) in &result {
            let known = self.seen.contains_key(key);
            if !known || before.get(key).is_none_or(|old| !same(&old.v, &entry.v)) {
                settings.apply(key, &entry.v);
            }
        }
        self.seen = settings.values();
        if settings.transitions.auto_mix_enabled && settings.transitions.crossfade_enabled {
            let time = |key| result.get(key).map_or(0, |entry| entry.t);
            let crossfade = time(CROSSFADE) > time(AUTO_MIX);
            settings.transitions.auto_mix_enabled = !crossfade;
            settings.transitions.crossfade_enabled = crossfade;
        }
        self.entries = Some(result);
        // The one turned off is a change made here.
        self.capture(settings, now) != merged
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use swiftytube::streaming::playback_quality::AudioQuality;

    use super::*;
    use crate::settings::settings_store::{QuickPicksSize, ThemeMode};

    fn entries(value: Value) -> Entries {
        serde_json::from_value(value).unwrap()
    }

    /// The shared cases of WoofMusic's `scripts/settings_sync_cases.json`.
    #[test]
    fn the_cases_shared_with_the_iphone_pass() {
        #[derive(Deserialize)]
        struct Cases {
            capture: Vec<CaptureCase>,
            merge: Vec<MergeCase>,
        }
        #[derive(Deserialize)]
        struct CaptureCase {
            name: String,
            local: Values,
            entries: Option<Entries>,
            now: i64,
            result: Entries,
        }
        #[derive(Deserialize)]
        struct MergeCase {
            name: String,
            entries: Entries,
            remote: Entries,
            result: Entries,
        }
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../fixtures/trop/settings_sync_cases.json"
        );
        let cases: Cases = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert!(!cases.capture.is_empty() && !cases.merge.is_empty());
        for case in cases.capture {
            let result = capture(&case.local, case.entries.as_ref(), case.now);
            assert_eq!(result, case.result, "{}", case.name);
        }
        for case in cases.merge {
            let result = merge(&case.entries, &case.remote);
            assert_eq!(result, case.result, "{}", case.name);
        }
    }

    #[test]
    fn every_synced_key_has_a_setting_and_private_ones_and_looks_stay_here() {
        let mut settings = SyncedSettings::default();
        assert!(!settings.values().contains_key(TIME_BENDER));
        settings.prefs.time_bender = true;
        settings.apply(TIME_BENDER, &false.into());
        let values = settings.values();
        assert_eq!(values.len(), KEYS.len());
        for private in [
            "settings.themeMode",
            "settings.accentName",
            "settings.playerStyle",
            "settings.playerBackgroundStyle",
            "settings.libraryLayout",
            "settings.librarySort",
            "settings.lyricsAlignment",
            "settings.defaultTab",
            "settings.isIncognito",
            "Search.history",
            "settings.equalizerEnabled",
            "settings.listenTogetherServerURL",
            "settings.listenTogetherUsername",
            "settings.lastRadioStyle",
            "settings.syncSongs",
        ] {
            assert!(!values.contains_key(private), "{private}");
        }
    }

    #[test]
    fn only_settings_changed_from_their_default_start_a_new_account() {
        let mut settings = SyncedSettings::default();
        let mut state = SyncState::default();
        assert!(state.capture(&settings, 100).is_empty());
        settings.prefs.quick_picks_size = QuickPicksSize::Grid3x2;
        settings.prefs.theme_mode = ThemeMode::Dark;
        settings.prefs.is_incognito = true;
        settings.skip_non_music = false;
        let expected = json!({
            "settings.quickPicksSize": {"v": "3x2", "t": 200},
            "settings.skipNonMusic": {"v": false, "t": 200},
        });
        assert_eq!(*state.capture(&settings, 200), entries(expected));
        // Back to the default: the entry is there, so this is a change too.
        settings.prefs.quick_picks_size = QuickPicksSize::Grid3x3;
        let size = &state.capture(&settings, 300)["settings.quickPicksSize"];
        assert_eq!(
            *size,
            Entry {
                v: json!("3x3"),
                t: 300
            }
        );

        let first = SyncState::default().capture(&settings, 400).clone();
        assert_eq!(
            first,
            entries(json!({"settings.skipNonMusic": {"v": false, "t": 0}}))
        );
    }

    #[test]
    fn a_device_that_joins_takes_the_accounts_settings() {
        let mut settings = SyncedSettings::default();
        settings.prefs.theme_mode = ThemeMode::Light;
        settings.prefs.audio_quality = AudioQuality::High;
        settings.prefs.hide_explicit = true;
        let mut state = SyncState::default();
        let remote = entries(json!({
            // An older version's: kept in the account, never applied.
            "settings.themeMode": {"v": "dark", "t": 900},
            "settings.audioQuality": {"v": "low", "t": 0},
            "settings.crossfadeEnabled": {"v": true, "t": 5},
            "settings.crossfadeSeconds": {"v": 4, "t": 5},
            "settings.lyricsOffsetSeconds": {"v": -1, "t": 5},
            "lyricsProviderOrder": {"v": ["genius", "lrclib"], "t": 5},
            "settings.translateLyrics": {"v": true, "t": 7},
            "settings.translateLanguage": {"v": "pt-BR", "t": 7},
            "settings.wifiOnlyDownloads": {"v": true, "t": 7},
        }));
        let merged = merge(state.capture(&settings, 100), &remote);
        assert!(!state.finish(&mut settings, &merged, 100));
        assert_eq!(settings.prefs.theme_mode, ThemeMode::Light);
        assert_eq!(settings.prefs.audio_quality, AudioQuality::Low);
        assert!(settings.prefs.hide_explicit);
        assert!(settings.transitions.crossfade_enabled);
        assert_eq!(settings.transitions.crossfade_seconds, 4.0);
        assert_eq!(settings.prefs.lyrics_offset_seconds, -1.0);
        assert_eq!(
            settings.prefs.lyrics_provider_order,
            ["genius", "youtubemusic", "lrclib"]
        );
        assert_eq!(
            settings.values()["lyricsProviderOrder"],
            json!(["genius", "lrclib"])
        );
        assert_eq!(*state.capture(&settings, 200), merged);
        assert!(settings.prefs.translate_lyrics);
        assert_eq!(settings.prefs.translate_language, "pt-BR");
        assert_eq!(
            merged["settings.wifiOnlyDownloads"],
            remote["settings.wifiOnlyDownloads"]
        );
    }

    #[test]
    fn values_of_the_wrong_type_or_not_offered_are_kept_but_not_applied() {
        let wrong = [
            ("settings.audioQuality", json!("loud")),
            ("settings.audioQuality", json!({"low": null})),
            ("settings.hideExplicit", json!(1)),
            ("settings.hideExplicit", json!("true")),
            ("settings.hideExplicit", json!(null)),
            ("settings.skipNonMusic", json!(0)),
            ("settings.crossfadeSeconds", json!(true)),
            ("settings.crossfadeSeconds", json!(0)),
            ("settings.crossfadeSeconds", json!(13)),
            ("settings.transitionEffects", json!(1.5)),
            ("settings.lyricsOffsetSeconds", json!(11)),
            ("settings.contentCountry", json!("XX")),
            ("settings.translateLanguage", json!("tlh")),
            ("settings.quickPicksSize", json!("9x9")),
            ("settings.disabledLyricsProviders", json!("lrclib")),
            ("settings.disabledLyricsProviders", json!(["lrclib", 1])),
            ("lyricsProviderOrder", json!(["lrclib", "lrclib"])),
            ("lyricsProviderOrder", json!(["apple"])),
            // Not synced, even if the account has them.
            ("settings.themeMode", json!("dark")),
            ("settings.accentName", json!("Pink")),
            ("settings.defaultTab", json!(2)),
            ("settings.isIncognito", json!(true)),
            ("Search.history", json!(["wolves"])),
        ];
        for (key, value) in wrong {
            let name = format!("{key}: {value}");
            let mut settings = SyncedSettings::default();
            settings.prefs.accent_name = "Red".into();
            settings.prefs.default_tab = 3;
            let before = settings.clone();
            let mut state = SyncState::default();
            let remote = entries(json!({key: {"v": value, "t": 50}}));
            let merged = merge(state.capture(&settings, 100), &remote);
            assert!(!state.finish(&mut settings, &merged, 100), "{name}");
            assert_eq!(settings, before, "{name}");
            // Nor does the next capture, after a restart, send this app's own value.
            let mut state: SyncState =
                serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
            assert_eq!(*state.capture(&settings, 200), merged, "{name}");
            assert_eq!(merged[key], remote[key], "{name}");
        }
    }

    #[test]
    fn a_change_made_here_replaces_a_value_this_app_cannot_use() {
        let mut settings = SyncedSettings::default();
        let mut state = SyncState::default();
        let remote = entries(json!({"settings.quickPicksSize": {"v": "9x9", "t": 500}}));
        state.finish(&mut settings, &remote, 100);
        let mut change = |size, now| {
            settings.prefs.quick_picks_size = size;
            state.capture(&settings, now)["settings.quickPicksSize"].clone()
        };
        let v = json!("3x2");
        assert_eq!(change(QuickPicksSize::Grid3x2, 200), Entry { v, t: 501 });
        let v = json!("3x3");
        assert_eq!(change(QuickPicksSize::Grid3x3, 900), Entry { v, t: 900 });
    }

    #[test]
    fn a_setting_this_app_gets_in_an_update_takes_the_accounts_value() {
        let mut settings = SyncedSettings::default();
        let mut state = SyncState::default();
        let remote = entries(json!({"settings.audioQuality": {"v": "low", "t": 50}}));
        state.entries = Some(remote.clone());
        // Saved by a version without the setting: its value here was never compared.
        assert_eq!(*state.capture(&settings, 100), remote);
        assert!(!state.finish(&mut settings, &remote, 100));
        assert_eq!(settings.prefs.audio_quality, AudioQuality::Low);
        assert_eq!(*state.capture(&settings, 200), remote);
    }

    #[test]
    fn auto_mix_and_crossfade_are_never_both_on() {
        for (auto_mix, crossfade, auto_mix_stays) in
            [(20, 10, true), (10, 20, false), (10, 10, true)]
        {
            let mut settings = SyncedSettings::default();
            let mut state = SyncState::default();
            let remote = entries(json!({
                AUTO_MIX: {"v": true, "t": auto_mix},
                CROSSFADE: {"v": true, "t": crossfade},
            }));
            assert!(state.finish(&mut settings, &remote, 100));
            assert_eq!(settings.transitions.auto_mix_enabled, auto_mix_stays);
            assert_eq!(settings.transitions.crossfade_enabled, !auto_mix_stays);
            // The other one is off for every device.
            let off = if auto_mix_stays { CROSSFADE } else { AUTO_MIX };
            let result = state.capture(&settings, 200).clone();
            assert_eq!(
                result[off],
                Entry {
                    v: json!(false),
                    t: 100
                }
            );
            assert!(!state.finish(&mut settings, &result, 300));
        }
    }

    #[test]
    fn a_change_during_a_sync_stays_and_syncs_again() {
        let mut settings = SyncedSettings::default();
        let mut state = SyncState::default();
        let remote = entries(json!({"settings.audioQuality": {"v": "low", "t": 50}}));
        let merged = merge(state.capture(&settings, 100), &remote);
        settings.prefs.audio_quality = AudioQuality::High;
        assert!(state.finish(&mut settings, &merged, 200));
        assert_eq!(settings.prefs.audio_quality, AudioQuality::High);
    }

    #[test]
    fn the_state_survives_a_restart_and_a_broken_file_joins_again() {
        let dir = std::env::temp_dir().join(format!("woof-sync-state-{}", std::process::id()));
        let path = dir.join("settings_sync.json");
        assert_eq!(SyncState::load(&path), SyncState::default());
        let mut settings = SyncedSettings::default();
        settings.transitions.transition_effects = 0.15000000000000002;
        let mut state = SyncState::default();
        state.capture(&settings, 100);
        state.stopped = true;
        state.save(&path).unwrap();
        assert_eq!(SyncState::load(&path), state);
        std::fs::write(&path, r#"{"entries":{"a":1}}"#).unwrap();
        assert_eq!(SyncState::load(&path), SyncState::default());
        let _ = std::fs::remove_dir_all(dir);
    }
}
