# Milestones

Each milestone ends with something that runs. The riskiest pieces come first: if one fails, the plan changes before much code exists.

Swift paths refer to SwiftyTube (`SwiftyTube/…`) or WoofMusic (`Trop/…`). The Dart translation on branch `dev/milestones` (`lib/swiftytube`, `lib/trop`) is the reference for each Rust file: same names, same tests.

## R0: Workspace

- [x] Cargo workspace: `crates/swiftytube`, `crates/trop`, later `crates/app`
- [x] Real responses under `crates/fixtures/` (from the Dart tests)
- [x] CI: `cargo fmt --check`, `cargo clippy`, `cargo test` on Linux and Windows

Done when: CI is green on an empty workspace.

## R1: Window, title bar and glass

Risk answered: does the Rust UI toolkit give native Wayland, its own title bar and real Liquid Glass?

- [x] Choose the UI toolkit: iced 0.14
- [x] Window without system decorations; title bar drawn by the app, with drag, double-click to maximize, resize edges, minimize/maximize/close
- [x] Glass shader in wgpu: refraction at the edges, bright rim, slight colour split, on content scrolling behind it (`crates/app/src/graphics/glass.rs`; needs the one-line iced_wgpu patch in `vendor/`)
- [x] Check native Wayland on KDE with two monitors at different scales (125% and 100%): moving the window keeps the full size and sharp text
- [ ] Check Windows 11

Done when: the window works on KDE Wayland and Windows 11, and scrolling under the glass stays at 60 fps.

## R2: Talk to YouTube

- [x] Translate `SwiftyTube/Core/`, `Networking/`, `Formatting/` (client context, headers, `browse`, `search`, `next`, `player`, retries, `visitorData`)
- [x] Translate `SwiftyTube/Auth/` cookie parsing and SAPISID hash; store the cookie in the system keyring (`keyring`)
- [x] Tests on the fixtures, same cases as the Dart tests

Done when: `browse("FEmusic_home")` returns Home anonymously and with a cookie.

## R3: Play a song

- [x] Translate `SwiftyTube/Streaming/` (client fallback chain with VISIONOS, format selection)
- [x] Translate `SwiftyTube/Cipher/` with `rquickjs` in place of `CipherWebView.swift`
- [x] Play audio with libmpv (`libmpv2`)

Done when: 10 songs in a row play without a 403 error.

## R4: Browse

- [x] Translate the Trop parsers: Home, Explore, Search, album, artist, playlist, podcast
- [x] Sidebar, Home with real covers, player bar that plays a clicked song
- [x] Search, Explore with mood pages, album/artist/playlist pages, back button that restores the scroll position
- [x] Queue: a click plays its list from that song; next, previous, auto-advance at the song's end
- [x] Podcast page, Now Playing view tinted by the cover's colours, queue panel, seek slider
- [x] Shortcuts: Space plays or pauses, Escape closes the queue or Now Playing, Alt+Left goes back

Done when: every page opens from real data and starts playback.

## R5: Account and library

- [x] Translate the Trop database (SQLite, migrations v1–v11) with `rusqlite`
- [x] Google sign-in in a webview (`wry`) that harvests the cookies; cookie paste as fallback
- [x] Translate `SwiftyTube/Sync/` and the Trop library services: likes, playlists, albums, artists
- [x] Record plays (play time, history) so My Top 100 fills
- [x] Library screens

Done when: the library matches WoofMusic on the iPhone with the same account.

## R6: Player features

- [x] Two-deck player: Crossfade and AutoMix
- [x] Lyrics (LRCLIB, Musixmatch and the other Trop providers), romanization
- [x] Downloads for offline play
- [x] Media keys and system media panel: MPRIS on Linux, SMTC on Windows (`playwire`)
- [x] Discord presence (local IPC), Last.fm and ListenBrainz scrobbling, Odesli song links; Settings page
- [x] Everyday controls: shuffle and repeat (`PlaybackQueue`), like button (`LikeStore`, `LikeFlavor`); the volume changes only from the system's media controls on Linux
- [x] Song menu: play next, add to queue, add to playlist, go to album or artist, share, start radio (`SongActionsMenu`)
- [x] Radio options (style, length, explicit) and New Playlist in Add to Playlist (`RadioOptions`, `RadioViews`)
- [x] Restore the queue and the playing song at launch (`NowPlaying.restoreQueueIfNeeded`)
- [x] Queue editing: drag to reorder; remove is in the song menu (`QueueView`)
- [x] Playlist editing: create, rename, delete, edit songs, cover, collaborators (`PlaylistSongEdits`, `PlaylistUpload`, `PlaylistCoverUploader`, `PlaylistCollaborators`, `PlaylistRemoval`)
- [x] History panel and play reports to YouTube Music history (`History/`, `YouTubeHistoryReport`)
- [x] Activity: new releases from followed artists (`Activity/`); a count on the bell replaces the iOS notifications
- [x] Sleep timer, playback speed, equalizer (`SleepTimer`, `PlaybackSpeed`, `Equalizer`)
- [x] SponsorBlock skips the non-music parts of music videos (`SponsorBlock`)
- [x] Comments panel: read, sort, replies, like, write (`Comments/`)
- [x] Podcast episodes resume where they stopped (`EpisodePlaybackStore`)
- [x] Lyrics extras: karaoke countdown, share card, provider order (`KaraokeCountdown`, `LyricShareCard`, `LyricsProviderOrderView`)
- [x] Settings pages: Appearance, Content, Player, Lyrics, Diagnostics
- [x] Lyrics menu: Edit Lyrics and Search Lyrics sheets; karaoke fill inside the current word (`LyricsOptionsMenu`, `KaraokeLineText`)
- [x] Share card looks: other backgrounds, frames and text styles, stickers, QR code (`ShareCardStudio`)
- [x] Player settings: persist queue, persistent play/pause, autoplay similar, audio normalization (`SettingsStore`, `NowPlaying`)
- [x] Accent colour, library layout and gapless playback settings (`SettingsStore`)
- [x] Profile and Recap (`Profile/`)
- [x] ListenTogether (`ListenTogether/`); not yet tried against a live metroserver

Not ported (iPhone only): CarPlay, widgets, App Intents and quick actions, haptics, swipe gestures, alternate app icons, in-app updater.

Done when: every WoofMusic iOS feature above works on desktop.

## R7: Window background

- [x] Frosted background: the window is see-through, and the system blurs what is behind it where it can
- [x] Playlist, album, artist, podcast and account pages take their colour from the cover or the profile picture

## R8: Packages

- [x] libmpv on Windows: `packaging/windows/libmpv.ps1` downloads an mpv-dev build in CI and makes `mpv.lib` for MSVC (not yet run: no CI run since)
- [x] AppImage for Linux, installer for Windows, built by CI on `v*` tags (not yet run)
- [x] README install steps

Done when: a `v*` tag publishes both packages and they install on a clean system.

## R9: Parity gaps

Found by comparing every `Trop/` Swift file with the Rust code. Owner in brackets.

Home and Search [main]
- [x] Personal Home sections: Quick Picks from history, Keep Listening, Forgotten Favorites, Daily Discover, Similar to <artist>, community playlists (`PersonalizationService`, `HomeViewModel`)
- [x] Your Mixes row (`MixesRow`), Pin to Quick Picks (`PinState`), Home mood chips (`ChipsRowView`), Keep Listening strip, podcast radio dial tiles (`RadioDialTile`)
- [x] Last Home page shown at launch, more pages on scroll (`SavedHome`), shimmer placeholders (`ShimmerLoadingView`)
- [x] Search: recent searches and the Track Search History setting, suggestions while typing, filter chips, section drill-down, sort, artist hero card, library results, incognito (`Search/`)
- [x] Open music links: pasted in Search, `woofmusic <link>` and `woofmusic://open?url=`; Odesli API key in Integrations (`MusicLinkOpener`, `ShazamLink`, `OdesliSettingsView`)
- [x] Several accounts with a library each (`ProfileView`, `ProfileStorage`)

Pages and cards [worker: pages]
- [x] Detail pages: Shuffle, Save album to library, Subscribe to artist and podcast, Share and copy link, Add page to queue (`PlaylistActionsMenu`)
- [x] Right-click menus on album, playlist and artist cards (`CardContextMenu`)
- [x] Multi-select with bulk actions on album, playlist and History pages (`BulkSongActions`)
- [x] 2x2 cover mosaic for playlists without a cover (`ArtworkMosaicView`); podcast resume card, episode status tags, expandable description (`PodcastDetailView`)

Downloads and song menu [worker: downloads]
- [x] Download a whole album or playlist with a progress card; downloaded badges (`DownloadManager` batches, `LibraryDownloadCard`, `DownloadedCollections`)
- [x] Downloads More menu, Remove Download(s), Download Settings: storage, quality, auto-download on like, new episodes (`DownloadsMoreSheet`, `DownloadSettingsView`)
- [x] Song menu: Similar Songs, Song Details, artist picker for several artists, artist kind label, Added by (`RadioViews`, `ArtistPickerSheet`, `ArtistKindService`)

Settings and player looks [worker: polish]
- [x] Last.fm options, Discord options (not the Discord user status: Discord's local API can't set it), Transition Effects slider, Quick Picks size (the setting; Home reads it), Diagnostics extras (`LastFMSettingsView`, `DiscordSettingsView`, `DiagnosticsView`)
- [x] Copy Line on a lyric line (right-click); sleep-end night sky (no glow shader), Radio Bloom (rings and covers; no antenna), full-screen cover (click the cover; no flight), rolling skip glyph, scrolling long titles (`SleepEndedAnimation`, `RadioBloom`, `FullscreenCoverOverlay`, `AnimatedSkipLabel`, `MarqueeText`)
- [x] Explore mood family chips with a path, New releases shelf style (plain tiles on the backdrop), change profile picture (opens YouTube Studio in the browser; Profile page) (`ExploreViewModel`, `NewReleasesSection`, `ProfilePictureWebView`)

Done when: every line above works, and the bug-fix session's checks pass on main.

## Sync with WoofMusic 1.7

- [x] Offline: Home shows what is saved, the queue skips the rest, covers are saved too (`Connectivity`, `DownloadCovers`, `OfflineHome`)
- [x] Songs from files on this computer (`SongFiles`)
- [x] Crate Dig, the offline game (`CrateDig`, `CrateDigRound`)
- [x] Reorder a playlist by dragging its songs (`PlaylistReorder`)
- [x] Music videos in the full-screen player, Search, Home, Explore and artist pages (`MusicVideos`, `VideoMatch`)
- [x] Woof Recap with the pup and stickers, and 50 badges (`RecapStoryView`, `BadgeTally`, `BadgeKind`)
- [x] Unread count on the bell, hearts on song cards, a question before signing out
- [x] Settings sync and the welcome screen (`Sync/`, `WelcomeView`)
- [x] Guest Library and offline Home with a left column, like the landscape iPhone (`sideColumn`, `LibraryShortcuts`)
- [x] Library: the shortcuts on cards, then a shelf for each kind; a card or a cover opens its page
- [x] New albums and singles with colours from the covers and a spinning record (`NewReleasesSection`)
- [x] Playlists open offline from a saved copy (`PlaylistDetailView`)
- [x] A speed for each podcast show, any sleep timer length, sorting for Liked Songs and periods for My Top 100
- [x] Share cards: full-size images, Copy Image, short videos (`ShareCardStudio`)
- [x] `woofmusic://` links on Windows (not yet tried), and in an app that is already open
- [x] Crop and rotate a playlist's cover, pick one for a new playlist, and remove one before it's uploaded (`PlaylistCoverPicker`)
- [x] Podcast card that goes on with the last episode (`CurrentEpisodeCard`), wide video cards in Search
- [x] Covers are kept on the computer, up to 512 MB
- [x] Pages take their background from the cover (`BlurredArtworkBackdrop`)

## Devices

The protocols are WoofMusic's `docs/play-sync.md` and `docs/devices.md`. [HANDOFF.md](HANDOFF.md) has what each project still needs. The iPhone side is written in a branch of WoofMusic and has never been compiled.

- [x] Plays are shared between devices, for History, badges and Recap (`PlaySync`)
- [x] See what another device plays, control it and move its music (`Devices`)
- [x] Go on with the last music of a device that isn't connected (`SessionSync`)
- [ ] Try both with WoofMusic on iPhone
