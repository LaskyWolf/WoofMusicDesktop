# Folder structure for the Woof apps

WoofMusic iOS, WoofMusic Desktop and WoofPlay share one folder layout. A feature has the same folder name in every app, so a change in one app is found at the same path in the others.

The file-by-file moves are in `structure-plan/`: one CSV per app, columns `old,new,note`. A row noted `split later` mixes logic and screens; it moves to `UI/` now and gets split in a later change.

## Roots

| | WoofMusic iOS | WoofMusic Desktop | WoofPlay |
|---|---|---|---|
| Logic (`Core`) | `Trop/Core/` | `crates/trop/src/` | `app/WoofPlay/Core/` |
| Screens (`UI`) | `Trop/UI/` | `crates/app/src/` | `app/WoofPlay/UI/` |

Swift folders are PascalCase (`Player`), Rust folders snake_case (`player`). File names don't change.

## Features

| Folder | What belongs there |
|---|---|
| `App` (UI only, even for files that draw nothing) | entry point, root view/window, router/navigation, tab shell, welcome/onboarding, deep links, app intents, quick actions |
| `Design` (UI only) | reusable widgets used by 2+ features, design tokens, theme, glass, motion, glyphs, generic rows/cells |
| `Player` | playback engine, queue, now playing, transitions/AutoMix, streaming, captions, picture-in-picture, sleep timer. Lyrics go in `Player/Lyrics` |
| `Home` | home feed, shelves, quick picks, mixes |
| `Explore` | explore/charts/moods pages |
| `Search` | search |
| `Library` | user's library: playlists, likes, history, saved/downloaded collections, editing and reordering playlists |
| `Detail` | album, artist, playlist and channel pages |
| `Downloads` | downloads, offline files, torrents |
| `Comments` | comments, live chat |
| `Together` | listen together / watch together |
| `Sync` | Woof Cloud, settings sync, play/watch sync |
| `Recap` | recap/stats stories and cards |
| `Activity` | the bell: new releases from followed artists or channels, the inbox, and its notifications |
| `Account` | sign-in, auth, session, tokens, profile page, account switching |
| `Settings` | settings, diagnostics, crash reports, self checks, app updates |
| `Integrations` | third-party services, one subfolder each: `LastFM`, `ListenBrainz`, `Discord`, `Odesli`, `SponsorBlock`, `DeArrow`, `Dislikes`, `Shazam` |
| `Twitch` | Twitch (big enough to be its own feature) |
| `Platform` | OS surfaces: widgets, Live Activities, CarPlay, notifications, share sheet, desktop entry, MPRIS, haptics |
| `Data` (Core only) | database, entities, stores, persistence |
| `Network` (Core only) | HTTP clients, InnerTube/API calls, response models |
| `Utilities` (Core only) | small generic helpers used by 2+ features: link parsing, string/collection extensions, logging, errors |

## Rules

- File names don't change, only folders.
- Pick the feature that owns the file. A helper used by one feature lives in that feature, not in `Utilities` or `Design`.
- Out of scope, don't map: separate targets (widget/share extensions), test folders, vendored code, generated files, assets.

## Files per feature

| Feature | WoofMusic iOS | WoofMusic Desktop | WoofPlay |
|---|---|---|---|
| `App` | 0 core · 8 UI | 0 core · 17 UI | 0 core · 4 UI |
| `Design` | 0 core · 25 UI | 0 core · 22 UI | 0 core · 10 UI |
| `Player` | 38 core · 24 UI | 43 core · 17 UI | 6 core · 8 UI |
| `Home` | 4 core · 6 UI | 5 core · 6 UI | 0 core · 5 UI |
| `Explore` | 1 core · 3 UI | 3 core · 1 UI | — |
| `Search` | 3 core · 2 UI | 4 core · 2 UI | 0 core · 1 UI |
| `Library` | 15 core · 5 UI | 12 core · 5 UI | 3 core · 3 UI |
| `Detail` | 5 core · 7 UI | 8 core · 2 UI | 0 core · 2 UI |
| `Activity` | 3 core · 1 UI | 4 core · 0 UI | 0 core · 1 UI |
| `Downloads` | 5 core · 5 UI | 4 core · 1 UI | 3 core · 4 UI |
| `Comments` | 2 core · 1 UI | 1 core · 1 UI | 1 core · 2 UI |
| `Together` | 3 core · 1 UI | 2 core · 1 UI | 3 core · 1 UI |
| `Sync` | 11 core · 3 UI | 5 core · 2 UI | 1 core · 1 UI |
| `Recap` | 3 core · 2 UI | 3 core · 2 UI | 2 core · 4 UI |
| `Account` | 6 core · 5 UI | 0 core · 2 UI | 3 core · 1 UI |
| `Settings` | 1 core · 13 UI | 2 core · 7 UI | 3 core · 2 UI |
| `Integrations` | 21 core · 6 UI | 21 core · 2 UI | 1 core · 2 UI |
| `Twitch` | — | — | 4 core · 1 UI |
| `Platform` | 2 core · 2 UI | 0 core · 2 UI | — |
| `Data` | 15 core · 0 UI | 17 core · 0 UI | — |
| `Network` | 10 core · 0 UI | 6 core · 0 UI | 3 core · 0 UI |
| `Utilities` | 12 core · 0 UI | 5 core · 0 UI | 1 core · 0 UI |

Files that move: WoofMusic iOS 279, WoofMusic Desktop 179, WoofPlay 86

## Decisions

- `Activity` is its own feature: the bell sits in the tab header on every tab, so it belongs to neither Home nor Library. WoofPlay's `Notifications.swift` (inbox and channel bell) is the same feature.
- `App` holds routing, deep-link opening, intents and quick actions even though they draw nothing. Link parsing (`MusicLink`) is logic used by several features, so it goes to `Core/Utilities`.
- Playlist, album, artist and channel pages are `Detail` in every app, including WoofPlay's `PlaylistPage`.
- The YouTube library sync (`SyncBridge`, `TropLibraryStore`) is `Library`. `Sync` is only Woof Cloud.
- Device handoff (`Devices`) is `Sync`: it uses the sync code and the Woof Cloud relay.
- Integration settings screens live in their integration (`UI/Integrations/LastFM/…`), not in `Settings`.
- Desktop: `audio` and `playback` merge into `player`. `components` and `graphics` become `design`. The `messages` handlers go to the feature each serves.
- Desktop shaders (`.wgsl`) move with the Rust file that loads them.
- WoofMusic iOS has no CarPlay: it needs Apple's CarPlay entitlement, which a sideloaded, ad-hoc signed app can't have.

## Open items

- WoofMusic iOS: the map was made on `release/2.0` and includes its 24 new files (note `release/2.0 only`). Remap before moving if the moves land on another branch.
- Desktop: `messages/now_playing.rs` and `messages/links.rs` clash with existing names in their new folder, so they were placed elsewhere. Merging them into the matching file fixes this.
- `split later` rows: WoofMusic iOS 12, Desktop 12, WoofPlay 15.

## Order

1. WoofPlay: flat to folders, no code changes besides the moves.
2. WoofMusic Desktop: moves plus `mod` paths in Rust.
3. WoofMusic iOS: after its release branch is merged, to avoid conflicts with in-flight work.

Each move is one pull request with only moves in it. The `split later` files come after, one feature at a time.
