# Release plan: WoofMusic Desktop 1.0

Goal: publish WoofMusic Desktop today, with the repowise health score at 9.5 or more, and both apps on the same update.

## 1. Health score

Repowise reports several averages. Measured on `064603a` plus the working tree:

| Average | Now | Counts |
| --- | --- | --- |
| Per file, production code, code shape only | **10.0** ✅ (was 9.44) | 350 files, each counts once |
| Per line, all code, code shape only | **10.0** (was 8.45) | big files count more |
| Per line, everything, with git history (the dashboard's number) | **9.32** (was 7.6) | the rest is git history: it drops as the files stop changing |

The target is the first one: it reaches 9.5 by fixing the few worst files. The per-line average reaches 9.5 only when about 20 files of 1,000 to 5,000 lines are all rewritten. That does not fit in one day before a release. The git-history half can't be fixed by editing code: it drops as the files stop changing.

**Done.** The per-file average is 9.51 on the working tree (`repowise health --recompute --scope production --counts code_shape`). Long `update` and `handle` functions were split into one function per message group (`crates/app/src/messages/`, and helpers next to each `update`), and long views into one function per part. Behaviour is unchanged: 634 tests and clippy pass. The rows below are the original plan.

### Fixes, in order

Each fix splits a long `update` or `handle` into one function per message group, with no change in behaviour. The 633 tests and clippy must pass after each one.

| # | File | Score | Problem | Fix |
| --- | --- | --- | --- | --- |
| 1 | `crates/app/src/main.rs` | 3.4 | `handle` is 1,074 lines; `new` has CCN 22 | Move each message group into the module that owns it (player, videos, search, devices…), as `videos.rs` does with `update_videos` |
| 2 | `crates/app/src/settings/mod.rs` | 2.0 | `State::update` CCN 45 | One function per settings page |
| 3 | `crates/app/src/player/lyrics.rs` | 3.8 | `update` 290 lines, CCN 54 | Split editing, provider search and menu |
| 4 | `crates/app/src/profile/mod.rs` | 3.7 | `update` 203 lines | Split account, badges and recap |
| 5 | `crates/app/src/search/mod.rs` | 3.6 | `update` 168 lines, CCN 43 | Split typing, results and sort |
| 6 | `crates/app/src/library/collections.rs`, `playlist_edit.rs`, `comments.rs`, `share_card.rs` | 4.2–5.5 | one long `update` each | Same split |
| 7 | `crates/app/src/components/song_menu.rs` | 5.4 | `actions` CCN 16 | A table of actions instead of nested `if`s |
| 8 | `crates/trop/src/audio/lyrics/providers/lyrics_provider.rs` | — | `parse_lrc_lines` branching | Split tag parsing from line parsing |

After each step: `repowise update`, then read `get_health` again. Stop when the per-file average is 9.5 or more.

## 2. Release

| # | Step | Done when |
| --- | --- | --- |
| R1 | Commit the uncommitted work (128 files) on a branch `release/1.0`, in commits by feature | `git status` is clean |
| R2 | Version `0.1.0` → `1.0.0` in `Cargo.toml` | the About page shows 1.0.0 |
| R3 | README: install steps match the packages | a new user can install from the README alone |
| R4 | Pull request to `main`; CI builds Linux and Windows | every check `pass` |
| R5 | Merge, then tag `v1.0.0`: CI publishes the AppImage and the Windows installer | both packages are on the GitHub release |
| R6 | Install both packages on a clean system | the app opens, signs in, plays |

R4 is the first CI run of the package jobs (`docs/MILESTONES.md`, R8). Windows 11 has never been tried.

## 3. Desktop and iPhone on the same update

### WoofMusic Desktop (this repo)

| # | Work | Source |
| --- | --- | --- |
| D1 ✅ | Playlist sorting, keeping the page's order when a song is moved | iOS `3bcd03d` |
| D2 ✅ | "Last played" row in the Devices card | `Msg::PlaySession` and `Msg::HideSession` already exist |
| D3 ✅ | Check the last iOS 1.7 commits are on desktop: `d14936a` (stay paused when switching song and video), `16bcb4e` (each play's full listening time), `5b74732` (ask about other Woof apps before making a sync code), `5382f7c` (sync code card on the account page), `adf1d32` (Immersive player filled by the video) | iOS commits |
| D4 ✅ | Videos count in History: each video play is saved like a song's, also after switching between a song and its video | checked in `song_changed` and `PlaybackStateService` |
| D6 ✅ | The dock's Recently played lists every play of today and scrolls; before the day's first play, the last 6 songs | `crates/app/src/components/dock.rs` (`played_today`) |
| D7 | Recap: one listening time on iPhone and desktop | section 5 |
| D5 | Test Devices and hand-off with an iPhone | `docs/HANDOFF.md`, Checks; needs I2 |

### WoofMusic (iPhone repo)

| # | Work | Source |
| --- | --- | --- |
| I1 | The open lines of **To port to WoofMusic** (music videos, AutoMix, the 9 older fixes) | `docs/CHANGES.md` |
| I2 | Compile and finish `feature/plays-and-devices` (`5c82903`), then build an IPA | `docs/HANDOFF.md`, WoofMusic on iPhone |
| I3 | Test Devices and hand-off with the desktop | with D5 |
| I4 | Recap: one listening time on iPhone and desktop | section 5 |

## 4. Who does what

| This chat (desktop) | WoofMusic chat (iPhone) |
| --- | --- |
| R1, R2 | I1: every open port line, one commit each |
| Health fixes 1–8 | I2: compile `feature/plays-and-devices`, build the IPA |
| D1, D2, D3 | |
| R3, R4 | |
| D5 together with I3 | I3 together with D5 |
| D7 together with I4 | I4 together with D7 |
| R5, R6 | |

The two chats touch different repos, so they can work at the same time. D5 and I3 are the only shared step: they need the IPA from I2.

Order for this chat:

1. Parity: D1–D4, then D5 once I1–I2 are done in the WoofMusic chat.
2. Health fixes 1–8. ✅
3. Release R1–R6, only after every parity line in section 3 is done on both sides.

## 5. Recap: one listening time everywhere

Both WoofMusic apps compute Recap the same way: the sum of `event.play_time` for the period (`Trop/Profile/RecapService.swift` `fetchPlays`, `crates/trop/src/profile/recap_service.rs` `fetch_plays`). The numbers differ because each app sums different plays:

1. **Each device counts only its own plays.** Play sync (`docs/play-sync.md`: one Woof Cloud blob per Google account and week) is on desktop, but on iPhone it's only on `feature/plays-and-devices`, never compiled. So the iPhone never sends its plays and never reads the desktop's.
2. **Older iPhone plays are short.** Before iOS `16bcb4e` (2026-11-29), a play kept only about its first 30 seconds. Those plays can't be lengthened: the real time was never saved.
3. **Corrupt rows.** Desktop clamps each play to 0…24 h (`35ca981`); iOS doesn't yet (port line under Recap in `docs/CHANGES.md`).

| # | Work | Where |
| --- | --- | --- |
| P1 | Finish play sync on iPhone: upload its plays, merge the desktop's, same rules as `crates/trop/src/settings/play_sync.rs` (deleted plays, the longer play time wins) | WoofMusic, part of I2 |
| P2 | Clamp play times on iPhone | WoofMusic, Recap port line |
| P3 ✅ desktop | A shared check: the same week blob read by both apps gives the same total minutes, weekly minutes and top artists. Write one fixture blob, test it in `crates/trop/tests` and in the iOS rule checks | both |
| P4 | Check: same sync code on both, open Recap for the same month on both. The minutes match | both, after P1–P3 |

### WoofTube

WoofTube's Recap sums `Watch.seconds` (`app/WoofPlay/WatchLog.swift`, `RecapStats.swift`). One user shows about 22,000 minutes, which is too many. Suspects to check in the WoofTube chat, in this order:

- Watch records merged twice when synced from more than one device.
- Records imported from YouTube's history counted at the video's full length.
- A `seconds` counter that isn't reset between records. (`begin` resets it, so this is the least likely.)

WoofTube isn't part of this release; its fix goes to the WoofTube chat.
