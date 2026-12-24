<div align="center">

<img src=".github/assets/banner.svg" width="100%" alt="WoofMusic Desktop: your WoofMusic library, at your desk" />

[![Linux](https://img.shields.io/badge/Linux-x86__64-fcc624?logo=linux&logoColor=black)](#install)
[![Windows](https://img.shields.io/badge/Windows-10%20and%2011-0078d4)](#install)
[![Rust](https://img.shields.io/badge/Rust-iced-dea584?logo=rust&logoColor=white)](crates/app)
[![Player: mpv](https://img.shields.io/badge/player-mpv-691f69)](https://mpv.io)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](#license)

**The desktop companion of [WoofMusic](https://github.com/LaskyWolf/WoofMusic), for Linux and Windows.**
It plays YouTube Music with the same Google account, library and playlists as WoofMusic on iPhone.

</div>

> [!WARNING]
> **Early stage.** WoofMusic Desktop is a personal project, provided as is, without any warranty. Expect bugs and missing features. [docs/MILESTONES.md](docs/MILESTONES.md) lists what works and what is missing. The Windows version has not been tested yet.

## Companion app

**[WoofMusic](https://github.com/LaskyWolf/WoofMusic)** is the same player for iPhone (iOS 26 or newer), written in SwiftUI. Each app works on its own. Used together:

- with the same Google account, your likes, playlists, albums and artists are on both
- with the same private [sync code](#sync), settings, History, Recap and badges sync between them
- with that code, each one also shows what the other plays, and can take over the music

## Highlights

| | |
| --- | --- |
| 🎧 **AutoMix and Crossfade** | Two players overlap, so one song mixes into the next. |
| 📚 **Same library** | Likes, playlists, albums and artists come from the Google account you use on iPhone. |
| ⬇️ **Real downloads** | Songs, albums and playlists play offline. |
| 🎤 **Synced lyrics** | Several providers, with romanization and karaoke. |
| 🧊 **Liquid Glass** | The look of WoofMusic on iPhone, in a layout made for a wide window. |

## Features

- Home, Explore with a For You page, Search, podcasts, and album, artist and playlist pages
- Queue editing, radio, sleep timer with calm music, playback speed, pitch and equalizer (pitch needs libmpv 0.39 or newer, which the AppImage doesn't have)
- Blocking songs and artists
- Uploading your own music files to YouTube Music
- Playlist editing, history, Recap and several Google accounts
- Media keys and the system media panel on Linux and Windows
- Discord, Last.fm and ListenBrainz
- SponsorBlock, comments, and new releases from the artists you follow

## Install

Download the package for your system from the [Releases page](https://github.com/LaskyWolf/WoofMusicDesktop/releases), or [build it from source](#build-from-source).

- **Linux** (x86_64, glibc 2.39 or newer: Ubuntu 24.04, Fedora 40, Arch and later): download `WoofMusic-x86_64.AppImage`, then
  ```bash
  chmod +x WoofMusic-x86_64.AppImage && ./WoofMusic-x86_64.AppImage
  ```
  Everything the app needs is inside the file.
- **Linux, Flatpak** (x86_64, any distribution with Flatpak): download `WoofMusic-x86_64.flatpak`, then
  ```bash
  flatpak install --user WoofMusic-x86_64.flatpak
  ```
  Flatpak downloads the GNOME runtime from Flathub if it is missing. Start WoofMusic from the app menu.
- **Windows 10/11** (x64): run `WoofMusic-<version>-setup.exe`. It installs for your user only, without admin rights. The sign-in window uses Microsoft Edge WebView2, which Windows 11 includes; on Windows 10 install it from <https://developer.microsoft.com/microsoft-edge/webview2/> if sign-in does not open.

### Updates

At start, the app checks the Releases page for a newer version and tells you above the player bar. Install it from the account page: **Diagnostics → Updates → Update**.

- The app keeps a download only if its SHA-256 matches the `.sha256` file published with the release. Otherwise it deletes the download and shows an error.
- **AppImage**: the new file replaces the old one. Quit and reopen the app to use it. The AppImage's folder must be writable.
- **Flatpak**: the app can't replace itself. **Check Now** opens the Releases page: install the new file with the same command.
- **Windows**: the new installer runs silently, closes the app and reopens it.
- A copy built from source, or installed for all users on Windows, doesn't check at start. **Check Now** still tells you about a new version and opens the Releases page.
- Turn off **Check for Updates at Start** in the same place to stop the check. The app then contacts GitHub only when you press **Check Now**.

## Sync

Settings Sync, on the account page, connects the app to WoofMusic on iPhone and to other computers, through Woof Cloud. Everything is encrypted before it leaves the device. Make a code on one device and enter it on the others.

- **Settings** are the same on every device. Appearance, the equalizer, Listen Together and Library Sync stay on each one.
- **Plays** are shared between devices signed in to the same Google account. History, badges and Recap count them all.
- **Devices** shows what your other devices play, controls it, and moves the music from one to another. When a device isn't connected, its last song and queue can still go on here.

Accounts and downloaded songs stay on each device. Sharing plays and controlling an iPhone need a version of WoofMusic that supports them. Controlling devices also needs Woof Cloud's live relay.

## Build from source

1. Install Rust (stable): <https://rustup.rs>
2. Linux: install a C compiler, libmpv 0.35 or newer (the audio player) and WebKitGTK 4.1 (the sign-in window):
   - Arch: `sudo pacman -S base-devel mpv webkit2gtk-4.1`
   - Debian 12 / Ubuntu 24.04: `sudo apt install build-essential libmpv-dev libwebkit2gtk-4.1-dev libdbus-1-dev`
   - Fedora: `sudo dnf install gcc mpv-libs-devel webkit2gtk4.1-devel dbus-devel`
3. Optional: install `ffmpeg` (Arch `sudo pacman -S ffmpeg`, Debian/Ubuntu `sudo apt install ffmpeg`, Fedora `sudo dnf install ffmpeg-free`).
   AutoMix uses it to find each song's beat; without it, AutoMix falls back to a Smart Crossfade. Saving a share card as a video needs it too.
4. Run:

```bash
cargo run -p woofmusic --release   # the app
cargo test --workspace             # the tests
```

On Windows, install the [GitHub CLI](https://cli.github.com), 7-Zip (`7z` must be on PATH) and the "Desktop development with C++" workload of the Visual Studio Build Tools. Sign in once with `gh auth login`. Then, in "x64 Native Tools Command Prompt for VS", open `powershell -ExecutionPolicy Bypass` and run this from the project's folder:

```powershell
. .\packaging\windows\libmpv.ps1
cargo run -p woofmusic --release
```

The first line downloads libmpv and makes the `mpv.lib` the linker needs. Its dot keeps the paths it sets in this window, so run it again in each new one.

Packages are built by CI (`.github/workflows/build.yml`) when a `v*` tag is pushed: `packaging/linux/appimage.sh` makes the AppImage, `packaging/linux/flatpak.sh` the Flatpak, `packaging/windows/woofmusic.iss` the installer.

## Project structure

| Folder | Content |
| --- | --- |
| `crates/swiftytube/` | Rust translation of SwiftyTube, file by file |
| `crates/trop/` | Rust translation of WoofMusic logic (`Trop/`), file by file |
| `crates/app/` | The desktop app: its screens in one folder per feature (`home/`, `player/`, `library/`, `settings/`…), shared pieces and shaders in `design/`. [docs/STRUCTURE.md](docs/STRUCTURE.md) lists the features |
| `crates/fixtures/` | Real YouTube Music responses used by the tests |
| `SWIFTYTUBE_COMMIT`, `TROP_COMMIT` | Last upstream commits translated |

[docs/STUDY.md](docs/STUDY.md) has the research behind the stack.

## License

GPLv3, like WoofMusic.
