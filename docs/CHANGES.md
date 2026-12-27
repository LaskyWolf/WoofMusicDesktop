# Changes

Every change to the app, newest first. Each entry says whether WoofMusic (iOS) needs the same change. The section **To port to WoofMusic** lists the ones it still needs.

Entry format:

```
### YYYY-MM-DD · Component
- What changed, for the user.
- Desktop: the files.
- iOS: `port` (+ the Swift files to change), `desktop only` (+ why), or `ported` (+ commit).
```

## To port to WoofMusic

One line per change, grouped by component. Tick it and add the iOS commit once it's ported.

### Playback

- [x] 2026-12-13: Audio Normalization reads YouTube's loudness as relative to its target: only louder songs are turned down, by the difference (`min(0, -loudness)`); quieter ones play as they are. Swift file: `Trop/Audio/PlayerController/PlayerController.swift` (use SwiftyTube `VolumeNormalization.gainDb`). Ported, in iOS as of `4ab2b9c`.
- [x] 2026-12-22: Set `failuresInARow` to 0 once the player has loaded the song, not when `resolveAndPlay` returns: a link that YouTube refuses fails after that, so the three-song limit never applied. Swift file: `Trop/Core/Player/NowPlaying.swift` (`playCurrentSong`). Ported in iOS `8368c86`.
- [x] 2026-12-23: Double tap cuts the fade between songs. A second pick within 0.5 s of the first: the same song again ends the running fade at once and doesn't start the song over; another song (Next or Previous twice) loads without a fade. Swift files: `Trop/Core/Player/PlayerController.swift` (`beginSwitchFade`), `Trop/Core/Player/SwitchFade.swift` (`end`, `skip`), `Trop/Core/Player/PlaybackQueue.swift`, `Trop/Core/Player/NowPlaying.swift`. Ported in iOS `95087f4`.

### Music videos

- [x] 2026-12-03: Reject a video whose audio doesn't line up with its song's. Swift files: `Trop/Utilities/VideoMatch.swift`, `Trop/Audio/MusicVideos.swift`, `Trop/Audio/TrackAnalyzer.swift`. Ported, in iOS as of `4ab2b9c`.

### AutoMix

- [x] AutoMix styles Swap, Riser and Tape Stop. Swap hands the highs, then the mids, then the bass to the incoming song, as on a DJ mixer. Riser thins the outgoing song, swells a reverb, then drops it on the halfway bar. Tape Stop slows the outgoing song to a stop, and the incoming song starts on the halfway bar. Every other mix follows the music; the rest rotate through every style that fits. Swift files: `Trop/Audio/MixPlanner.swift` (`Style`), `Trop/Audio/Crossfade.swift`. Ported in iOS `300c970`.
- [x] Half and double tempo: the incoming BPM is halved or doubled when that's closer to the outgoing one, so a 70 BPM song mixes into a 140 BPM one. Swift file: `Trop/Audio/MixPlanner.swift` (desktop `matching_bpm`). Ported in iOS `300c970`.
- [x] Timed AutoMix: songs whose beats don't match still get a style, run by the clock over 16 steps of the fade, choosing one that hides two tempos (desktop `timed_style`, `TIMED_BEATS`). Swift files: `Trop/Audio/MixPlanner.swift`, `Trop/Audio/Crossfade.swift`. Ported in iOS `300c970`.
- [x] 2026-12-03: AutoMix doesn't reuse a style for the next 3 mixes while another fits, even when the music asks for it again. Ported in iOS `f21796e`.
- [x] 2026-12-23: With AutoMix on, a song ends normally when the next one is too hard to mix: their beats can't be matched within 8 % and something else clashes too (tempos more than 20 % apart, keys that clash, or both songs singing). At most 2 songs in a row end this way; the third is mixed with a timed effect. A mix starts the count over, a skipped song doesn't count, and another next song is planned again. Smart Crossfade always fades. Swift files: `Trop/Core/Player/MixPlanner.swift` (desktop `too_hard`, `tempo_gap`), `Trop/Core/Player/Crossfade+Planning.swift`, `Trop/Core/Player/Crossfade.swift` (desktop `count_ending`, `end_normally`). Ported in iOS `95087f4`.
- [x] Diagnostics lists the last 5 transitions: what was planned and how each ended. Swift files: `Trop/Audio/Crossfade.swift`, `Trop/Settings/DiagnosticsView.swift`. Ported, in iOS as of `4ab2b9c`.

### Explore

- [x] 2026-12-16: In light mode, New albums & singles cards are pale shades of their cover (cover colours mixed 80% and 60% toward white) with black text, and the bottom shade lightens instead of darkening. Swift file: `Trop/Explore/NewReleasesSection.swift` (desktop `card_colors`, `ink`). Ported, in iOS as of `4ab2b9c`.

### Album, playlist and artist pages

- [x] 2026-12-24: 89 title fonts and 11 more for lyrics, 64 of them in several weights, picked from data on the device by a score of the title, the artists, the song titles and the cover. Copy `crates/trop/assets/title_fonts.json` (words, artists, fonts, weights and the lyrics font of each title font) and `crates/fixtures/trop/title_font_cases.json` (34 pages with the font and weight each must get), and port `crates/trop/src/detail/title_font.rs` (`TitleStyle::pick` and `lyrics`) and `page_fonts.rs`. The playing song's title and its lyrics have these fonts too: `crates/app/src/player/song_fonts.rs`. The font files and their licences are in `crates/app/assets/fonts/`. Swift files: `Trop/Core/Detail/TitleFont.swift`, `Trop/UI/Detail/CoverPageStyle.swift` (`load`), `Trop/Core/Detail/ArtistKindService.swift`, `Trop/UI/Player/FullPlayerView.swift`, `Trop/UI/Player/MarqueeText.swift`, `Trop/UI/Player/Lyrics/LyricsLineView.swift`. Ported in iOS `8368c86`.

### Playlists

- [x] 2026-11-30: Keep the page's order when a song is moved in a sorted playlist. Came from iOS `3bcd03d`; on desktop since 2026-12-03.
- [x] 2026-12-26: Settings → Content → Add Songs to Top (`settings.addSongsToTop`, off by default, synced). Songs added to a playlist in manual order go above the others, in the order they were picked, here and on YouTube Music. A playlist that YouTube Music shows sorted keeps its order. Port `add`, `add_all`, `raise` and `first_manual_row` of `crates/trop/src/library/playlist_song_edits.rs`. Swift files: `Trop/Core/Library/PlaylistSongEdits.swift`, `Trop/Core/Library/TropLibraryStore.swift` (`appendToPlaylist`), `Trop/Core/Settings/SettingsStore.swift`, `Trop/Core/Sync/SyncedSetting.swift`, `Trop/UI/Settings/ContentSettingsView.swift`, and the key in `docs/settings-sync.md`. Ported in iOS `dc418ef`.

### Queue

- [x] 2026-11-19 (`730ffeb`): A song removed from the queue while shuffled must stay removed when shuffle turns off. `removeQueueSong(at:)` must also remove it from `originalQueue`. Swift file: `Trop/Audio/NowPlaying.swift`. Ported, in iOS as of `4ab2b9c`.

### Liked Songs

- [x] 2026-12-23: A new like goes to the top of Liked Songs: when a song turns liked, set its `create_date` to now, not the date it was first played. SwiftyTube's `likeSong` keeps the old date, so do it when saving. Swift file: `Trop/Core/Library/TropLibraryStore.swift` (`saveSong`). Ported in iOS `8368c86`.

### Search

- [x] 2026-11-19 (`cf5d6fc`): Library search must treat `%` and `_` as plain characters. Escape `\`, `%` and `_` in the pattern and add `ESCAPE '\'` to the 5 `LIKE` clauses of `localSearch`. Swift file: `Trop/Search/SearchService.swift`. Ported, in iOS as of `4ab2b9c`.
- [x] 2026-11-19 (`8b74837`): Songs under the artist top-result card get that artist when their own artist list is empty. Swift file: `Trop/Search/SearchParser.swift` (`musicCardShelfRenderer`). Ported, in iOS as of `4ab2b9c`.
- [x] 2026-11-19 (`aac9e5f`): Incognito must stop suggestion requests already waiting. Check incognito again after the 250 ms wait and before setting `suggestions`, and clear them when incognito turns on. Swift files: `Trop/Search/SearchViewModel.swift` (`loadSuggestions`), `Trop/Search/SearchView.swift`. Ported, in iOS as of `4ab2b9c`.

### Albums

- [x] 2026-12-23: A track that comes without an artist gets the album's artists. Swift file: `Trop/Core/Detail/AlbumPageParser.swift` (`songs`). Ported in iOS `8368c86`.

### Song menu

- [x] 2026-11-19 (`0c5cbbf`): Go to Artist must not open the artist after the user has moved to another page. Swift file: `Trop/Components/SongActionsMenu.swift` (`resolveArtistByName`). Ported, in iOS as of `4ab2b9c`.
- [x] 2026-11-19 (`0a8b88c`): Go to Artist must drop repeated names (case-insensitive, trimmed) and blank names before showing the picker. Swift file: `Trop/Components/SongActionsMenu.swift` (`handleViewArtist`). Ported, in iOS as of `4ab2b9c`.

### Home

- [x] 2026-11-19 (`7246822`): After signing out of the last account, late Home answers must not refill its sections: bump `loadGeneration` in `handleLogout()` and check it in `loadPhase2Sections()` and `loadMoreIfNeeded`. A mix's radio must not add the same song twice. Swift files: `Trop/Home/HomeViewModel.swift`, `Trop/Home/MixesRow.swift`. Ported, in iOS as of `4ab2b9c`.

### Stickers

- [x] 2026-12-15: Like is the heart sticker everywhere but the song menu: a grey heart shape when off; when liked, the coloured heart springs in from small and tilted (WoofPlay `VoteSticker`: 0.3 → 1 scale, -20° → 0°, `.spring(duration: 0.45, bounce: 0.55)`; off fades in 0.2 s). Swift files: `Shared/Stickers.swift` (add `VoteSticker` from WoofPlay `app/WoofPlay/UI/Design/Stickers.swift`), `Trop/UI/Design/SongRowView.swift` (`RowHeartButton`), `Trop/UI/Player/FullPlayerView.swift` (`PlayerLikeButton`). Ported, in iOS as of `4ab2b9c`.
- [x] 2026-12-15: Save on New albums & singles is a gold bookmark sticker (`BOOKMARK` art in desktop `stickers.rs`), off as a white shape at 60 %. Swift files: `Shared/Stickers.swift` (`StickerArt.bookmark`), `Trop/UI/Explore/NewReleasesSection.swift`. Ported, in iOS as of `4ab2b9c`.

### Accent colours

- [x] 2026-12-15: The accent picker shows one colour per family (Teal, Blue, Purple, Pink, Red, Orange, Yellow, Green, Neutral). The family of the chosen accent opens under them with all its shades and their names. Families: desktop `theme::ACCENT_FAMILIES`. Swift file: `Trop/UI/Settings/AppearanceSettingsView.swift`. Ported, in iOS as of `4ab2b9c`.

- [x] 2026-12-16: 12 accent families of 5 shades each (60 colours): the 29 existing ones plus Seafoam, Lagoon, Aqua, Ice, Ocean, Denim, Periwinkle, Iris, Midnight, Orchid, Plum, Bubblegum, Blush, Cherry, Ruby, Tangerine, Apricot, Rust, Lemon, Honey, Mustard, Forest, Sage, Caramel, Mocha, Sand, Chestnut, Graphite, Silver, Steel, Charcoal. Families and hex values: desktop `theme::ACCENTS`, `theme::ACCENT_FAMILIES`. The picker fills its section: the 12 families share one row, the 5 shades share the panel under it. Until iOS has the new names, an accent picked from them shows as the default on iPhone. Swift files: `Trop/Settings/SettingsStore.swift` (`AccentPreset.all`), `Trop/Settings/AppearanceSettingsView.swift`. Ported, in iOS as of `4ab2b9c`.

### Share card

- [x] 2026-12-15: Stickers are the stickers of the badges the account has earned, not emoji; with none earned, the tray says to earn badges in Profile. The colour palettes are 5 mixes of the accent's shades (deep, dark, accent, light, pale), not the cover's colours. Swift files: `Trop/UI/Player/Lyrics/ShareCard.swift`, `Trop/UI/Player/Lyrics/ShareCardStudio.swift`, `Trop/UI/Player/Lyrics/ShareCardLayers.swift`. Ported, in iOS as of `4ab2b9c`.
- [x] 2026-12-15: The studio's options sit in tabs (Look, Frame, Text, Colours, Stickers, Extras) in a bottom sheet under the card; Look and Frame show small cards instead of words. Colours picks the card's own colour (family, then shade, then one of the 5 mixes), starting on the accent and not saved. The bar is Copy ▾ (Image, Link), Save ▾ (Image, Video) and Done; ✕ in the header cancels. Swift file: `Trop/UI/Player/Lyrics/ShareCardStudio.swift`. Ported, in iOS as of `4ab2b9c`.
- [x] 2026-12-15: Paws is a pattern of paw stickers (white edge, shadow) in a light shade of the card colour, tilted left and right by row. The footer's 🐾 is the paw sticker. The cassette is a tape: corner screws, the cover as its label with the title on a paper strip and side "A", a window with tape on two turning reels, and the notch at the bottom. Swift files: `Shared/Stickers.swift` (`StickerArt.paw`), `Trop/UI/Player/Lyrics/ShareCardLayers.swift`. Ported, in iOS as of `4ab2b9c`.

### Tab bar

- [x] 2026-12-15: Tapping a tab plays its icon's motion: Home squashes and its chimney puffs, Library's two lines drop onto the album, Explore's flame tips curl (a custom `Shape`, as SF Symbol effects can't bend it), Search swings. The motions and their SF Symbol effects are in the message sent to the iOS rebuild. Swift file: `Trop/UI/App/ContentView.swift`. Ported, in iOS as of `4ab2b9c`.

### Recap

- [x] 2026-11-19 (`35ca981`): Clamp each play's `ms` to 0…24 h in `fetchPlays`. A corrupt row makes the `Int64` sum overflow and crash. Swift file: `Trop/Profile/RecapService.swift`. Ported, in iOS as of `4ab2b9c`.

- [x] 2026-12-03: The shared Recap case `crates/fixtures/trop/recap_cases.json` (WoofMusic Desktop repo) gives the same numbers on iPhone: load its week blobs as play sync does, compute November 2026 in UTC, and expect its `expected` block. Copy it next to `scripts/settings_sync_cases.json` and check it in `scripts/check_rules.py` or a unit test. Desktop test: `synced_plays_give_the_recap_of_the_shared_case` in `crates/trop/src/settings/play_sync.rs`. Ported, in iOS as of `4ab2b9c`.

### Last.fm

- [x] 2026-11-19 (`e5d6817`): Log Out must stay logged out even if deleting the Keychain key fails: set `cachedSessionKey` and `cachedUsername` to `""` in `clear()`, not `nil`. Swift file: `Trop/LastFM/LastFMTokenStore.swift`. Ported, in iOS as of `4ab2b9c`.

### Library sync

- [x] 2026-12-13: Songs saved without details get their title, artist, artwork and length again, and subscribing to a podcast saves it on YouTube Music too. Update the SwiftyTube package from 0.0.9 (`81d42f7`) to 0.1.7 or later: its `MutationService` reads song details from `/player` (`YouTubeMusicWatchParser`) and rates the show's `PL…` playlist for podcast subscribe. Files: `Package.resolved`, `Trop.xcodeproj/project.xcworkspace/xcshareddata/swiftpm/Package.resolved`. Ported in iOS `8c38c9d`.

## Log

### 2026-12-26 · Playlists
- Settings → Content → Add Songs to Top puts the songs you add to a playlist above the others, here and on YouTube Music. Several songs added at once keep their order. It's off by default and syncs with WoofMusic on iPhone.
- A playlist that YouTube Music shows sorted, such as newest first, keeps its order.
- When YouTube Music doesn't accept the move, the song stays at the end of the playlist.
- Desktop: `crates/trop/src/library/playlist_song_edits.rs` (`raise`, `first_manual_row`), `crates/trop/src/library/trop_library_store.rs` (`prepend_to_playlist`), `crates/trop/src/settings/settings_store.rs`, `crates/trop/src/sync/settings_sync.rs`, `crates/app/src/settings/mod.rs`, `crates/app/src/library/playlist_edit.rs`, `crates/app/src/app/services.rs`.
- iOS: `ported` in `dc418ef`.

### 2026-12-25 · Keyboard in the full player
- In the full player, → plays the next song, ← the previous one, and ↑ and ↓ change the volume. Space plays or pauses, as everywhere. Tab moves between the controls, and on a slider with the focus ← and → move it.
- On the other pages, and in a card or menu over the player, the arrows still go from one control to the next.
- F opens and closes the full-screen cover, as F11 does.
- A click anywhere takes the cursor out of a text field. After a click on the mini player, Space went on typing in the search field.
- ↑ and ↓ no longer move a slider that is only under the pointer.
- Desktop: `crates/app/src/app/shortcuts.rs`, `crates/app/src/design/focus.rs`, `crates/app/src/app/window_view.rs`.
- iOS: `desktop only`: it's for a computer's keyboard.

### 2026-12-25 · Lyrics translation
- Lyrics ⋯ → Translate Lyrics shows each line translated, in place of the romanized one. It's off at first. It translates between the 20 languages of the iPhone app.
- The lines are translated on the computer, by the engine and models of Firefox's translator. The lyrics aren't sent anywhere.
- A language is downloaded once, 12 to 68 MB for a pair of languages. The lyrics show the size, and nothing is downloaded before Download is pressed. The sheet has a button that removes the downloaded languages.
- The song's language is read from its first 30 lines. Lines that come out the same show no translation. A song in the chosen language already isn't translated.
- Settings Sync shares the switch and the language with the iPhone.
- Translating takes a few seconds for a song. Windows uses a slower version of the engine, which gives the same translations.
- The models come from Mozilla's server. `HOST` in `translator.rs` is its address, and `packaging/lyrics_models.py` updates their list or downloads them all to serve from another one.
- Desktop: `crates/trop/src/player/lyrics/translator.rs`, `crates/trop/assets/lyrics_models.json`, `packaging/lyrics_models.py`, `crates/app/src/player/translation.rs`, `crates/app/src/player/lyrics.rs`, `crates/app/src/player/now_playing.rs`, `crates/trop/src/sync/settings_sync.rs`.
- iOS: `ported` (it came from iOS `6ce3905`, which translates with Apple's Translation framework).

### 2026-12-24 · Play links
- `woofmusic://play?q=<text>` plays the album or playlist with that name, albums first. The title must have the text's words and no others, except words such as "Original" or "Edition"; a text that says "soundtrack" needs a title that says it too. If nothing matches, or it can't be loaded, Search opens with the text. A text over 200 characters or with control characters is ignored.
- A search link stops an earlier link that is still loading.
- Desktop: `crates/trop/src/utilities/music_link.rs` (`play_text`), `crates/trop/src/search/search_view_model.rs` (`named_collection`), `crates/app/src/app/links.rs`, `crates/app/src/app/services.rs` (`play_named`), `crates/app/src/search/links.rs`.
- iOS: `desktop only`: the link comes from desktop apps.

### 2026-12-24 · Covers
- Album and artist pages have a big cover at the top, with the title and buttons centred below. It fades as the page scrolls. Cover Colors on Pages turns it off too.
- Playlists, Liked Songs, My Top 100 and Uploaded Songs keep the small cover beside the title, with the cover's colours and the title font.
- The cover is square, in the middle of the window, and melts into the page at the sides and the bottom. On iOS it fills the screen's width.
- Albums with an official animated cover on Apple Music show it on their page and in the player. Other covers stay still. The Immersive player uses the 3:4 version, the Card player and the page the square one.
- Animated covers are matched by artist and album. Each is a download of about 8 MB. The app keeps up to 300 MB and deletes the least recently used first. An album without one is looked up again after 14 days.
- They pause when they're scrolled away, covered or not being drawn. Settings → Appearance → Animated Covers turns them off.
- iOS also pauses them with Reduce Motion and Low Power Mode, and downloads them only over Wi-Fi. The desktop app has no such checks.
- They come from Apple's public web pages, not an official API, and stop working if Apple changes those pages. No account or key is used.
- Desktop: `crates/trop/src/covers/`, `crates/trop/src/player/music_video_picture.rs` (`looping`), `crates/app/src/design/page_cover.rs`, `crates/app/src/player/bleed.rs`, `crates/app/src/design/ui.rs` (`header_with`).
- iOS: `ported` (it came from iOS `f627580`, and the small cover on playlists from `4ab2b9c`).

### 2026-12-24 · Album, playlist and artist pages
- These pages take their colours from the cover: the whole page, the text and the buttons. Settings → Appearance → Cover Colors on Pages turns it off.
- Podcasts, Downloads, Liked Songs, My Top 100 and Uploaded Songs have the same look. Downloads, My Top 100 and Uploaded Songs use their first song's cover. Liked Songs' cover is the heart sticker on pink, also on YouTube Music's own Liked Music playlist.
- A playlist without a cover takes the colours of its first song's cover, as its picture is made of its songs' covers. On iOS it's purple with blue buttons.
- Small accent text is 4.5:1 on the page on the desktop; iOS uses 3:1.
- Desktop: `crates/trop/src/detail/page_look.rs`, `crates/app/src/design/theme.rs` (`page`), `crates/app/src/design/wash.rs`.
- iOS: `ported` (it came from iOS `6668add` and `4ab2b9c`, and Liked Songs' cover from `6d2958e`).

### 2026-12-24 · Title fonts
- The titles of these pages have a font that suits the music: one of 89. Most come in two to four weights. Light weights go with calm music, heavy ones with loud music. Settings → Appearance → Title Fonts turns them off.
- The font is there when a page first opens, and it's the same on every visit. It's picked once, from what is on the computer: the words of the title and of the song titles, all the artists, the genres looked up before, and the cover's colours if they're known by then. The app knows the style of about 800 artists itself.
- The playing song's title in the player has a font picked the same way, from its title and its artists. A song has the same font each time it plays.
- The lyrics have a second font, like the title's and easier to read. The line being sung under the song's title has it too. 11 fonts that look much like the app's own are only for lyrics.
- The fonts of up to 5000 pages and songs are saved in `page_fonts.json`, beside the library.
- The genres of up to 3 other artists of a new page or song are looked up on MusicBrainz in the background. They count for other pages and songs by those artists.
- A title with letters its font lacks keeps the app's own font. So do all the lyrics of a song when one line has such letters.
- The fonts add 13 MB to the app. Each is loaded when a title first needs it.
- Desktop: `crates/trop/assets/title_fonts.json`, `crates/trop/src/detail/title_font.rs`, `crates/trop/src/detail/page_fonts.rs`, `crates/trop/src/detail/artist_kind_service.rs`, `crates/app/assets/fonts/`, `crates/app/src/design/title_font.rs`, `crates/app/src/design/wash.rs` (`follow_font`), `crates/app/src/design/ui.rs` (`header_with`), `crates/app/src/player/song_fonts.rs`, `crates/app/src/player/mod.rs`, `crates/app/src/player/now_playing.rs`.
- iOS: `ported` (iOS `8368c86`; the switch and the first 39 fonts in `6668add`, `f627580` and `4ab2b9c`).

### 2026-12-24 · Explore
- For You, first in Explore's row of genres: songs picked from what you played and liked in this app.
- Desktop: `crates/trop/src/explore/for_you.rs`, `crates/trop/src/explore/mod.rs`.
- iOS: `ported` (it came from iOS `48321c3`).

### 2026-12-24 · Sleep timer
- Sleep Session plays calm music for the time picked, then fades out. It doesn't count in History.
- Desktop: `crates/trop/src/player/sleep_timer.rs`, `crates/app/src/design/song_menu.rs`.
- iOS: `ported` (it came from iOS `48321c3`).

### 2026-12-24 · Playback
- A Pitch slider beside the speed, from 12 semitones down to 12 up. It needs libmpv 0.39 or newer: the Flatpak has it, the AppImage says that pitch needs a newer libmpv.
- Shuffle on an album, playlist, artist or Downloads turns the player's own shuffle on, so turning it off brings the list's order back. Before, the order was lost.
- Desktop: `crates/trop/src/player/playback_speed.rs`, `crates/app/src/player/speed_dial.rs`, `crates/trop/src/player/now_playing.rs` (`set_unshuffled`), `crates/app/src/main.rs` (`play_shuffled`).
- iOS: `ported` (they came from iOS `b1f4149` and `48321c3`).

### 2026-12-24 · Blocked songs and artists
- Song menu → More blocks a song or an artist: they are left out of radios, suggestions and Home, and the queue passes over them. Picking a blocked song still plays it. Settings → Content lists them and allows them again.
- Desktop: `crates/trop/src/player/block_list.rs`, `crates/app/src/app/menu_actions.rs`, `crates/app/src/settings/mod.rs`.
- iOS: `ported` (it came from iOS `b1f4149`).

### 2026-12-24 · Uploads
- Downloads → Uploaded Songs sends your own music files to YouTube Music, plays them and deletes them.
- Desktop: `crates/swiftytube/src/networking/inner_tube_client_uploads.rs`, `crates/trop/src/library/upload_library.rs`, `crates/app/src/downloads/downloads.rs`, `crates/app/src/detail/pages.rs`.
- iOS: `ported` (it came from iOS `b1f4149` and `57b5886`).

### 2026-12-24 · Account
- TV Sign-In, under Sign Out on the account page: signs in to the YouTube TV app with a code. The app then also asks it for each song and plays its stream when it sounds better.
- Desktop: `crates/swiftytube/src/auth/tv_sign_in.rs`, `crates/swiftytube/src/streaming/stream_fallback.rs`, `crates/app/src/account/tv.rs`.
- iOS: `ported` (it came from iOS `993f1e7`).

### 2026-12-24 · Playlists
- Add to Playlist ticks the playlists that already have the song. A click on a ticked one removes it.
- Remove Cover also works on the custom cover of a playlist from your account.
- Many songs added to a playlist go in a few requests, not one for each song.
- Desktop: `crates/trop/src/library/playlist_song_edits.rs`, `crates/swiftytube/src/networking/playlist_edits.rs`, `crates/trop/src/library/playlist_cover_uploader.rs`, `crates/app/src/library/playlist_edit.rs`.
- iOS: `ported` (they came from iOS `257ba7b` and `3cb7eae`).

### 2026-12-24 · Lyrics
- YouTube Music is a lyrics provider, second in the default order. It finds lyrics by the song's id, so they can't be another song's. Its place in the order stays on each device, since older versions refuse a synced list that has it.
- Desktop: `crates/trop/src/player/lyrics/providers/youtube_music_provider.rs`, `crates/trop/src/sync/settings_sync.rs` (`with_own_provider`).
- iOS: `ported` (it came from iOS `48321c3`).

### 2026-12-24 · Downloads
- Downloads are faster: a song is saved in pieces of 1 MB, 3 at a time. A piece that fails is asked for again, up to 3 times.
- Desktop: `crates/trop/src/downloads/download_manager.rs` (`fetch`, `piece`).
- iOS: `ported` (it came from iOS `48321c3`).

### 2026-12-24 · Accent colours
- Settings → Appearance → Match Artwork takes the accent from the playing song's cover. The app icon keeps the chosen colour.
- Desktop: `crates/app/src/design/theme.rs` (`set_artwork_accent`, `accent_tone`), `crates/app/src/main.rs` (`follow_accent`).
- iOS: `ported` (it came from iOS `b1f4149`).

### 2026-12-24 · Radio
- Start Radio's options have the Infinite Radio switch. It applies to every radio and is saved on Start Radio.
- Desktop: `crates/app/src/design/song_menu.rs` (`radio_items`).
- iOS: `ported` (it came from iOS `993f1e7`).

### 2026-12-24 · Library
- A round button after the filters sorts the Library by recently saved or by name.
- Desktop: `crates/app/src/app/shell.rs` (`sort_button`).
- iOS: `ported` (it came from iOS `57b5886`).

### 2026-12-23 · Keyboard
- The whole app works from the keyboard. Tab and Shift+Tab go from one control to the next, the arrows go to the nearest one in that direction, Enter presses it, and Shift+F10 or the Menu key opens a song's menu. On a slider, the arrows change its value. A ring shows where you are.
- Shortcuts for playback (Space, Ctrl+arrows, Shift+arrows, M, S, R, L), pages (Ctrl+1/2/3, Ctrl+comma, Ctrl+K), panels (B, H, N, Y, Q) and the full-screen cover (F11). `?`, or Keyboard Shortcuts in the account card, lists them all. They don't act while you type in a field.
- Desktop: `crates/app/src/design/focus.rs`, `crates/app/src/app/shortcuts.rs`, `crates/app/src/app/window_view.rs`.
- iOS: `desktop only`: it's for a computer's keyboard.

### 2026-12-23 · Playback
- Picking another song while one plays crossfades into it for 3 seconds. Settings → Player → Fade When Switching Songs turns it off.
- A double click on a song, or Next or Previous pressed twice within half a second, switches at once without the fade.
- Desktop: `crates/trop/src/player/switch_fade.rs`, `crates/trop/src/player/player_controller.rs` (`play`), `crates/app/src/player/transport.rs`, `crates/app/src/main.rs` (`cut_to`, `picked_just_now`).
- iOS: `ported` for the fade (it came from iOS `257ba7b1`); `ported` for the double tap (see **To port**).

### 2026-12-23 · Queue
- Infinite Radio: a radio adds more songs when 5 are left. Settings → Player → Infinite Radio turns it off.
- Extend Radio, after the last song of Up Next, adds songs that go on from any queue.
- Desktop: `crates/trop/src/player/now_playing.rs` (`is_radio_ending`, `new_songs`), `crates/app/src/main.rs` (`extend_queue`), `crates/app/src/app/services.rs` (`more_songs`), `crates/app/src/player/mod.rs` (`extend_radio`).
- iOS: `ported` (it came from iOS `257ba7b1`).

### 2026-12-23 · AutoMix
- A song ends normally when the next one is too hard to mix, at most 2 songs in a row. Diagnostics says why.
- Desktop: `crates/trop/src/player/mix_planner.rs` (`too_hard`), `crates/trop/src/player/crossfade.rs` (`count_ending`, `end_normally`).
- iOS: `ported` (see **To port**).

### 2026-12-23 · Glass
- Tinted glass is solid frost: no text of the page reads through it.
- The Glass slider changes the look gradually. Before, the dock turned solid at once just past the middle. A mark shows the middle, Regular, and the slider settles on it.
- In the dark theme, the glass keeps one colour along the whole slider. Only its blur and how much of the page shows through change. Before, it went from near black to a lighter grey. In the light theme, Tinted turns white gradually.
- Menus and cards (account, notifications, song menu) blur the page under them at every Glass setting. Before, the page's text showed sharp behind their own.
- Desktop: `crates/app/src/design/glass.rs` (`frosted_by`, `menu`), `crates/app/src/design/glass.wgsl`, `crates/app/src/app/dock.rs` (`surface`), `crates/app/src/settings/appearance.rs` (`glass_frost`).
- iOS: `desktop only`: iOS draws its own glass.

### 2026-12-23 · YouTube requests
- SwiftyTube 0.1.7. A playlist that comes back empty is asked for again, then shows an error. A song YouTube refuses to add leaves the playlist again. Live streams play; downloading one says that live streams can't be downloaded. A way of reaching YouTube that keeps failing is tried last for a few minutes. The dot between artists no longer shows as an artist.
- Album songs that come without an artist show the album's.
- Desktop: `crates/swiftytube/`, `crates/trop/src/detail/album_detail_parser.rs`.
- iOS: `ported` for SwiftyTube 0.1.7 (on `release/2.2`); `ported` for the album songs (iOS `8368c86`).

### 2026-12-23 · Liked Songs
- A song you like goes to the top of Liked Songs at once. Before, it kept the date it was first played, so it could land at the bottom until the next sync.
- The Library updates its Liked Songs card after every like. Before, it waited for the next sync, except for songs from your files.
- Desktop: `crates/swiftytube/src/sync/mutation_service.rs` (`like_song`), `crates/app/src/library/likes.rs` (`like_taken`).
- iOS: `ported` for the order (iOS `8368c86`); `desktop only` for the card, which this app reloads by hand.

### 2026-12-23 · Dock
- The dock keeps the song's cover when a song opened from Search, or with Start Radio, gets its radio. Before, the cover turned into a grey square.
- The dock shows the song's cover after Hide Video.
- Desktop: `crates/app/src/main.rs` (`follow_with_radio`), `crates/app/src/player/videos.rs` (`toggle_video`).
- iOS: `desktop only`; the iOS mini player loads the cover from the song's link by itself.

### 2026-12-22 · Playback
- When YouTube answers "Sign in to confirm you're not a bot", the app stops and says that YouTube is blocking playback for now. Only a downloaded song can follow. Before, it skipped from song to song.
- After three songs in a row that can't play, the app stops instead of skipping through the whole queue. Links that YouTube refused once opened didn't count before.
- Signed in, a web stream that would stop after its first MB is rejected before it plays, as it already was signed out.
- Desktop: `crates/swiftytube/src/streaming/` (`client_health.rs`, `stream_fallback.rs`), `crates/app/src/app/services.rs`, `crates/app/src/main.rs`, `crates/app/src/player/transport.rs`.
- iOS: `ported` for the three-song limit (iOS `8368c86`); `desktop only` for the rest, which iOS playback doesn't run into.

### 2026-12-16 · Accent colours
- 12 accent families with 5 shades each: 31 new colours join the 29 there were. Settings → Appearance shows the 12 families across the whole row and the open family's 5 shades across the panel under them; the share card's Colours tab shows them 6 to a row.
- Desktop: `crates/app/src/design/theme.rs` (`ACCENTS`, `ACCENT_FAMILIES`), `crates/app/src/design/ui.rs` (`accent_picker`), `crates/app/src/settings/appearance.rs` (`accents`), `crates/app/src/player/share_card.rs` (`colours`), `crates/trop/src/settings/settings_store.rs` (`ACCENT_NAMES`).
- iOS: `ported`.

### 2026-12-16 · Search links
- `woofmusic://search?q=<text>` opens Search, runs the search and shows its Albums when it finds some. Another app (a game launcher's Soundtrack button) can send it; an open WoofMusic comes forward and searches.
- Desktop: `crates/trop/src/utilities/music_link.rs` (`search_text`), `crates/app/src/app/links.rs`, `crates/app/src/search/links.rs`, `crates/app/src/search/mod.rs` (`Msg::Linked`).
- iOS: `desktop only`: the link comes from desktop apps.

### 2026-12-16 · Glass
- With Glass set to Tinted, the dock's moving tab indicator stays clear instead of turning solid white over the tab.
- In light mode, the dock, the profile button and the menus (account, notifications, song menu) are milky white glass with black icons and text at every Glass setting; Glass sets how much of the page shows through. Over the player the dock stays dark.
- In light mode, the page behind an open panel (history, search, board) fades to white instead of grey.
- Clicking inside the share card studio, or inside a risen panel, no longer flashes the whole panel white. Only thin glass (the dock, round buttons, menus) lights up under a press.
- In light mode with the now playing panel open, the dock's round Board and Search buttons stay white glass with black icons; only the bar on the panel turns dark.
- The dock and the profile button lose the faint shadow that showed as square corners around their round ends.
- In light mode, New albums & singles cards are pale shades of their cover with black text, and the cards peeking above a playlist's cover are light grey.
- Desktop: `crates/app/src/design/glass.rs` (`shade`, `frost`), `crates/app/src/app/dock.rs` (`bar_tint`, `dock_view`), `crates/app/src/app/shell.rs` (`profile_badge`), `crates/app/src/explore/releases.rs` (`card_colors`, `ink`, `backdrop`), `crates/app/src/design/ui.rs` (`playlist_edges`).
- iOS: `desktop only` for the dock and menus: iOS draws its own tab bar. Playlist edges already follow the theme on iOS (`systemGray4`, `systemGray2`). `ported` for the release cards.

### 2026-12-15 · App icon
- In the Flatpak, the menu and taskbar icon follows the accent colour, as it already did for the AppImage and a self-built copy. The Flatpak writes its own launcher, which starts the Flatpak, and the icon to the user's data folder.
- After an accent change, the new icon shows within seconds instead of a blank one until the panel restarts. The app replaces its launcher by renaming a new file over it, which KDE notices, and deletes an old `icon-theme.cache` that hid the new icon.
- Desktop: `crates/app/src/platform/desktop_entry.rs`, `packaging/linux/com.laskywolf.woofmusic.yml` (`xdg-data/applications`, `xdg-data/icons`).
- iOS: `desktop only`: it fixes the Linux Flatpak package.

### 2026-12-15 · Stickers
- Like buttons on song cards and in the player are the heart sticker: a grey heart when off; liking springs the coloured heart in with a small twist. Save on New albums & singles is a gold bookmark sticker. The song menu keeps its heart icon.
- Desktop: `crates/app/src/design/vote.rs`, `crates/app/src/design/stickers.rs` (`BOOKMARK`, `handle`, `silhouette`), `crates/app/src/design/ui.rs` (`heart`), `crates/app/src/player/mod.rs` (`like_button`), `crates/app/src/explore/releases.rs` (`save_button`).
- iOS: `ported`.

### 2026-12-15 · Accent colours
- 16 more accent colours from WoofMusic iOS (Sky, Turquoise, Cobalt, Navy, Lavender, Violet, Magenta, Sakura, Rose, Crimson, Coral, Peach, Gold, Emerald, Mint, Slate). The picker shows one colour per family first; picking one opens its family's shades. Text on a dark accent is white.
- Desktop: `crates/app/src/design/theme.rs` (`ACCENTS`, `ACCENT_FAMILIES`, `on_accent`), `crates/app/src/settings/appearance.rs` (`accents`), `crates/trop/src/settings/settings_store.rs` (`ACCENT_NAMES`).
- iOS: `ported` for the picker; the colours are already there.

### 2026-12-15 · Glass
- Settings → Appearance → Glass sets how frosted the app's glass is, from Clear to Tinted. The middle is the look the app had before.
- Desktop: `crates/app/src/design/glass.rs` (`set_frost`), `crates/app/src/settings/appearance.rs` (`glass_frost`), `crates/trop/src/settings/settings_store.rs` (`desktop.glassFrost`, not synced).
- iOS: `desktop only`: iOS uses the system's Liquid Glass setting (Settings → Display & Brightness → Liquid Glass).

### 2026-12-15 · Share card
- Stickers are the badges the account has earned instead of emoji. Colours are shades of the card colour instead of the cover's colours.
- The studio's options are in tabs: Look and Frame show small cards, Colours picks the card's own colour (it starts on the accent), Stickers, Extras. Copy ▾ and Save ▾ open their choices above the bar; ✕ cancels.
- Paws is a pattern of paw stickers, the footer's paw is a sticker, and the cassette looks like a tape, with its label, screws, window and turning reels.
- Desktop: `crates/app/src/player/share_card.rs`, `crates/app/src/app/features.rs` (`OpenStudio`), `crates/app/src/design/stickers.rs` (`PAW`, `tinted`), `crates/app/src/design/ui.rs` (`accent_picker`, shared with Settings).
- iOS: `ported`.

### 2026-12-15 · Tab icons
- Choosing a tab plays its icon's motion: Home squashes and its chimney puffs, Library's two lines drop onto the album, Explore's flame tips curl like fire.
- Desktop: `crates/app/src/app/tab_glyphs.rs`.
- iOS: `ported`.

### 2026-12-13 · Sideways rows
- Shelves, the home cover fan, library rows and the home chips scroll sideways when dragged with the mouse. A press that moves more than 6 px drags instead of opening the tile. The wheel still scrolls the page; Shift + wheel scrolls a row.
- Desktop: `crates/app/src/design/drag.rs`, `crates/app/src/design/ui.rs` (`sideways`), `crates/app/src/home/mod.rs`, `crates/app/src/library/mod.rs`, `crates/app/src/app/shell.rs`.
- iOS: `desktop only`, iOS rows already scroll with a finger.

### 2026-12-13 · Flatpak
- The Flatpak builds again on the GNOME 51 SDK: libplacebo and mpv install to `/app/lib`, where mpv and the app look for them.
- Desktop: `packaging/linux/com.laskywolf.woofmusic.yml`.
- iOS: `desktop only`, packaging for Linux.

### 2026-12-13 · Quit
- Quitting no longer hangs while a hidden sign-in refresh runs: the app stops waiting for the refresh window and closes.
- Desktop: `crates/app/src/app/services.rs` (`webview`).
- iOS: `desktop only`, iOS has no separate sign-in process.

### 2026-12-13 · YouTube requests
- Renaming a playlist reaches YouTube Music: the request now sends `playlistName`.
- The cipher configs come from Swiphie's registry, which follows YouTube's player updates; the old ZemerTeam copy may stop updating.
- Requests carry the computer's time zone, which signed-in podcast pages need.
- When YouTube refuses a signed-in session on a no-login client, the app asks again as a guest and keeps doing so.
- The cookies YouTube refreshes during a session are kept, so later requests stay signed in.
- Play history reports go to the music host: YouTube accepted them on `s.youtube.com` but didn't record them.
- A sign-in with an empty email or name no longer gets an empty profile id.
- Desktop: `crates/swiftytube/src/networking/` (`inner_tube_client.rs`, `inner_tube_client_actions.rs`, `playlist_edits.rs`), `crates/swiftytube/src/cipher/player_config_store.rs`, `crates/swiftytube/src/core/swiftytube_config.rs`, `crates/app/src/app/services.rs`.
- iOS: `ported` for the profile id (iOS `feaa2fa`); the rest comes with SwiftyTube 0.1.5 (see **Library sync** under **To port**).

### 2026-12-13 · Playback
- Audio Normalization only turns songs down: a song louder than YouTube's target plays quieter by the difference, a quieter one plays as is. Songs whose format has no loudness use the video's.
- Songs no longer pick YouTube's "Stable volume" copy of the audio.
- Signed out, songs start faster when YouTube rate-limits the session or retires a client: the other direct clients are skipped. Visitor data is fetched before the first direct client.
- Signed out, a web stream that would stop after its first MB is rejected before it plays.
- Desktop: `crates/swiftytube/src/streaming/` (`client_health.rs`, `volume_normalization.rs`, `format_selector.rs`, `player_response.rs`, `stream_fallback.rs`, `stream_resolver.rs`, `client_fallback_chain.rs`), `crates/swiftytube/src/networking/inner_tube_client_actions.rs`, `crates/trop/src/player/player_controller.rs`.
- iOS: `ported` for normalization (see **To port**); the streaming fixes come with SwiftyTube v0.1.5.

### 2026-12-13 · Library sync
- Songs the library lists without details (repaired at start, or liked and added from elsewhere) get their title, artist, artwork and length again: they are read from `/player`, as `/next` no longer carries them.
- Subscribing to or unsubscribing from a podcast is saved on YouTube Music: the app rates the show's `PL…` playlist instead of calling the channel subscription endpoint, which YouTube refused.
- Desktop: `crates/swiftytube/src/sync/youtube_music_watch_parser.rs`, `crates/swiftytube/src/sync/mutation_service.rs`, `crates/swiftytube/src/sync/library_sync_models.rs`.
- iOS: `ported` (update the SwiftyTube package).

### 2026-12-10 · Install
- Releases include a Flatpak, `WoofMusic-x86_64.flatpak`, besides the AppImage and the Windows installer. It doesn't update itself: Check Now opens the Releases page.
- Desktop: `packaging/linux/com.laskywolf.woofmusic.yml`, `packaging/linux/flatpak.sh`, `.github/workflows/build.yml`, `README.md`.
- iOS: `desktop only`, Flatpak is a Linux package format.

### 2026-12-03 · AutoMix
- AutoMix doesn't play the same style twice in a row: a style sits out the next 3 mixes while another fits.
- Desktop: `crates/trop/src/audio/mix_planner.rs`, `crates/trop/src/audio/crossfade.rs`.
- iOS: `ported` (`f21796e`).

### 2026-12-03 · Updates
- At start, the AppImage and the Windows installer copy check GitHub Releases for a newer version and say so above the player bar.
- Diagnostics (on the account page) → Updates shows the version, checks on demand, and installs the update. The download is kept only if it matches the release's `.sha256` file. The AppImage is replaced in place and the new version runs at the next start; on Windows the installer runs silently and reopens the app.
- Copies that can't update themselves (a `cargo` build, a read-only folder, an all-users Windows install) say why and link the Releases page.
- The "Check for Updates at Start" switch turns the check at start off.
- Desktop: `crates/app/src/settings/updater.rs`, `crates/app/src/settings/mod.rs`, `crates/app/src/startup.rs`, `.github/workflows/build.yml` (`.sha256` files), `packaging/windows/woofmusic.iss` (reopen after a silent install).
- iOS: `desktop only` (the App Store updates WoofMusic).

### 2026-12-03 · Top bar
- Filter chips (Home's moods, Library's Playlists, Albums, Artists) shrink to 0.94 while pressed on a spring, stay small 0.2 s after release, then spring back, as WoofMusic's `ZoomPressStyle` does.
- The account badge is bigger (44 pt tall, 36 pt photo, 15 pt name) and sits on the dock bar's clear glass and shadow, with white text in both themes.
- Desktop: `crates/app/src/components/zoom.rs`, `crates/app/src/components/ui.rs` (`chip`), `crates/app/src/components/shell.rs` (`profile_badge`), `crates/app/src/graphics/liquid.rs` (`Bounce::ZOOM`).
- iOS: `desktop only` (the chips already use `ZoomPressStyle`; the badge is the desktop's title bar).

### 2026-12-03 · Dock
- Pressing any glass (the dock, menus, popovers, panels) lights it from under the pointer, as on iOS 26: +0.19 brightness, spreading from the press to the pressed glass's farthest corner over 0.5 s, softer toward its edge. It fades over 0.3 s once let go, still spreading as it fades. Only the pressed glass lights. The light follows the pointer while it's held and sits under the glass, so the rim bends it as it bends the page.
- Board and Search spring when pressed, as on iOS 26: they grow from the point pressed outward (×1.12 held, ×1.16 at the spring's peak), lean after a drag by up to 20% of their width, and blur their icon while lit. Let go, they dip about 4% under their size and settle in about 0.4 s. A quick tap still shows the whole press for 0.25 s, as on iOS. The bar springs too, by as many points as a round button its height, without leaning: a drag along it moves between tabs. Measured off WWDC25 session 219 ("Meet Liquid Glass").
- The dock's glass keeps the colour of what's under it, as iOS 26's bars do: its veil evens out only the brightness (half way to its grey), so over a dark green page the bar is a lighter green, not grey. Over the see-through window it's as see-through as the page, so the desktop's colour shows through it; it was an opaque grey there.
- Panels use the same glass, thicker: they keep about half the colour under them, blur the page 16 pt or more so its text no longer reads, and stay solid over the desktop. They were an even dark grey.
- Choosing a tab moves its icon. Home's roof jumps, hangs and lands with a bounce, and the house squashes as it lands (0.52 s). Library's album pops, then each record behind it, 0.09 s apart (0.5 s). Explore's flame flickers like fire for 1.2 s: a wave climbs it so the tip whips left, then right, it licks upward, and its core flickers on its own.
- A click that closes a menu or popup leaves its glass behind for 0.3 s, fading, so the light finishes spreading to its edges as it does on the bar. Its rows go at once.
- Menus and popovers use the bar's clear glass. The library's card menu fits its list; its glass filled the window to the right of and below it.
- The dock bar has its shadow back: black at 8%, 3 pt down, 18 pt blur.
- Desktop: `crates/app/src/components/press.rs`, `crates/app/src/components/tab_glyphs.rs`, `crates/app/src/components/song_menu.rs`, `crates/app/src/components/dock.rs`, `crates/app/src/components/theme.rs`, `crates/app/src/graphics/liquid.rs` (`Bounce`), `crates/app/src/graphics/glass.rs`, `crates/app/src/graphics/glass.wgsl`. `WOOF_GLOW=x,y` holds a full press there, and `WOOF_GLOW=x,y,dx,dy` one dragged by dx, dy, for snapshots. `WOOF_BACKGROUND=r,g,b` paints the page that colour, to see the glass over colour.
- iOS: `desktop only` (the system `glassEffect` already lights and springs on press, and the system `TabView` draws and animates the tab icons).

### 2026-12-03 · Dock
- The dock bar is clear glass, matched to Safari's bar on iOS 26 (dark mode) from a screen recording: a 50% grey veil (0.32) in both themes, a blur of 0.3 px, white icons and labels in both themes, and the accent on the current tab. It was frosted (24 px blur, 78% tint). Menus and popovers keep their frosted glass; the panel rising from the dock starts with the bar's glass and frosts as it rises.
- Every glass surface bends light as iOS 26 does: toward its middle, by 1.3 × the rim width at the edge, easing as (1 − x)³, over a rim 0.54 × the corner radius. Lines crossing the glass stay straight in the middle and fold into a mirrored band that hugs the edge. Before, the rim showed content from up to 22 px outside, squeezed into a 2 px band.
- Every glass surface's rim light is iOS 26's: the top and bottom edges brighten alike over about 1.6 pt, the sides hardly at all. It was a light from the top left.
- Desktop: `crates/app/src/components/dock.rs`, `crates/app/src/graphics/glass.wgsl`.
- iOS: `desktop only` (iOS draws the tab bar and its glass with the system `TabView` and `glassEffect`).

### 2026-12-03 · Recap

- A shared case of synced plays with its expected Recap numbers, so both apps can prove they show the same listening time.
- Desktop: `crates/fixtures/trop/recap_cases.json`, test in `crates/trop/src/settings/play_sync.rs`.
- iOS: `ported` (the check, under Recap).

### 2026-12-03 · Recently played

- The dock's Recently played popup lists every play of today, repeats included, newest first, and scrolls when it doesn't fit. Before the day's first play it shows the last 6 songs heard.
- Desktop: `crates/app/src/components/dock.rs` (`played_today`, `recent_popup`).
- iOS: `desktop only`. The dock is desktop layout.

### 2026-12-03 · Devices

- The Devices card shows the last music of a device that isn't connected: "Last played: song". Clicking it plays that music here; Hide removes it until something newer is played.
- Desktop: `crates/app/src/devices/mod.rs` (`devices_card`).
- iOS: `ported` the other way: it is in `Trop/Devices/DevicesView.swift` on `feature/plays-and-devices`.

### 2026-12-03 · Playlists

- After the first move in a playlist that YouTube shows sorted, YouTube's own order is read again. If it differs from the page's, the page's order is sent in one request.
- Desktop: `crates/trop/src/services/playlist_reorder.rs` (`repairs`), `crates/trop/src/services/playlist_song_edits.rs` (`keep_order`), `crates/app/src/library/playlist_edit.rs` (`order_kept`).
- iOS: `ported` from iOS `3bcd03d`.

### Before 2026-12-03 · AutoMix

- New styles Swap, Riser and Tape Stop; half and double tempo matching; timed mixes for songs whose beats don't match; the last 5 transitions in Diagnostics.
- Desktop: `crates/trop/src/audio/crossfade.rs`, `crates/trop/src/audio/mix_planner.rs`, `crates/trop/src/audio/track_analyzer.rs`, `crates/trop/tests/crossfade_test.rs`, `crates/app/src/settings/mod.rs`.
- iOS: `ported`.

### 2026-12-03 · Music videos

- A video with the same title and artists as a song but a different recording (another mix) no longer stands in for it. When Video mode starts, the start of both audios is compared. If they don't line up, the song comes back and the pair is forgotten. If the audio can't be measured, the video stays.
- Desktop: `crates/app/src/player/videos.rs` (`other_recording`), `crates/trop/src/audio/music_videos.rs` (`forget`), `crates/trop/src/audio/track_analyzer.rs` (`version_offset`).
- iOS: `ported`. iOS keeps the song's audio in Video mode, so it has only the comparison, not the lyric shift.

### 2026-12-03 · Full-screen cover

- F11 opens the full-screen cover while a video plays, and shows the video in a 16:9 card.
- Desktop: `crates/app/src/main.rs` (`FullscreenCover`), `crates/app/src/player/looks.rs` (`fullscreen_cover`).
- iOS: `desktop only`. F11 is a keyboard shortcut.

### 2026-12-03 · Lyrics in Video mode

- Lyrics follow the video: they are shifted by the video's intro, and word-timed lyrics are looked up with the song's length.
- Desktop: `crates/app/src/player/videos.rs` (`lyrics_lag`, `lyrics_song`), `crates/app/src/player/mod.rs`.
- iOS: `desktop only`. iOS plays the song's audio under the video, so the lyrics already match.

### 2026-12-03 · Player

- A volume slider under the transport sets WoofMusic's own volume, the same one as the app's row in the system mixer.
- The lyrics ⋯ menu sits in line with the player tabs.
- Desktop: `crates/app/src/player/mod.rs`, `crates/trop/src/audio/player_controller/player_controller.rs`, `crates/app/src/player/lyrics.rs`.
- iOS: `desktop only`. iOS has `PlayerVolumeSlider.swift` and its own lyrics layout.

### 2026-12-03 · Search and dock

- The search field keeps its focus after it opens, and the dock no longer disappears.
- Desktop: `crates/app/src/components/frame.rs` (`kept`), `crates/app/src/components/dock.rs`, `crates/app/src/main.rs`, `crates/app/src/components/theme.rs` (`dark_if`).
- iOS: `desktop only`. The bug came from how iced keeps widget state.

### 2026-11-19 → 2026-11-30 · Window layout redesign

- New window layout: a foldable library sidebar replaces the Library tab, a global search bar replaces the Search tab, and an account menu sits in the title row. The player is a panel on the right that grows into the full player. Home and Explore switch through tabs in the title. A settings page and a light theme were added.
- Desktop: commits `e3ed33d` to `064603a`, plus the uncommitted dock and player work in `crates/app/src`.
- iOS: `desktop only`. These are desktop layouts. Devices and hand-off are tracked in `docs/HANDOFF.md`.

### 2026-11-19 · Bug fixes before the redesign

- Desktop commits checked against iOS. The ones iOS needs are listed under **To port to WoofMusic**.
- iOS already behaves correctly for `087b735` (seen releases), `d9609b5` (equalizer gains), `4476062` (podcast speed), `5634641` (AutoMix into a short song), `97cad30` (Sign Out), `887d0d8` (Save and Subscribe double click), `1f6212f` (History selection) and `4539e30` (Recap badges).
- `desktop only`: `a677811` and `3b6e52b` (desktop settings file), `cab57ab` (Save Image), `4fa05bf` (Search sort list in a small window).
