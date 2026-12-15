//! The taskbar icon on Linux. A Wayland compositor finds a window's icon
//! through the desktop entry named after its app id; winit can't send one.
//! When no package installed that entry, the app writes its own to the
//! user's data folder, as AppImage integration does. Its icon is the logo
//! in the accent, one file per accent, so the taskbar picks up a change.
//! The Flatpak writes one too, to the host's data folder, starting the
//! Flatpak: the entry it exports has the fixed logo.

use std::path::{Path, PathBuf};

const DESKTOP: &str = include_str!("../../../../packaging/linux/com.laskywolf.woofmusic.desktop");
const ICON: &[u8] = include_bytes!("../../assets/woofmusic.svg");

/// Writes the entry and the icon in `accent` unless an installed one
/// exists. Failing only costs the icon, so errors go to the log.
pub fn ensure(accent: iced::Color) {
    let Some(home) = data_dir() else {
        return;
    };
    let name = format!("{}.desktop", crate::APP_ID);
    let own = home.join("applications").join(&name);
    let flatpak = in_flatpak();
    if !flatpak && installed(&name, &own) {
        return;
    }
    let exec = if flatpak {
        format!("flatpak run {}", crate::APP_ID)
    } else {
        // An AppImage runs from a temporary mount: start the image itself.
        let exe = std::env::var_os("APPIMAGE")
            .map(PathBuf::from)
            .or_else(|| std::env::current_exe().ok());
        let Some(exe) = exe else {
            return;
        };
        format!("\"{}\"", exe.display())
    };
    let [r, g, b, _] = accent.into_rgba8();
    let hex = format!("{r:02X}{g:02X}{b:02X}");
    // A new name, not a rewritten file: the taskbar caches icons by name and
    // reloads them when the entry changes.
    let name = format!("woofmusic-{}", hex.to_lowercase());
    let entry = entry(&exec, &name);
    if std::fs::read_to_string(&own).is_ok_and(|old| old == entry) {
        return;
    }
    let icons = home.join("icons/hicolor/scalable/apps");
    let svg = String::from_utf8_lossy(ICON).replace("#007AFF", &format!("#{hex}"));
    let written = write(&icons.join(format!("{name}.svg")), svg.as_bytes())
        .and_then(|()| write(&own, entry.as_bytes()));
    if let Err(error) = written {
        log::warn!("The desktop entry could not be written: {error}");
        return;
    }
    // A cache made before this icon existed hides it, and the taskbar shows
    // a blank one. Without the cache, the folder is read as it is.
    let _ = std::fs::remove_file(home.join("icons/hicolor/icon-theme.cache"));
    // The other accents' icons.
    for old in std::fs::read_dir(&icons).into_iter().flatten().flatten() {
        let file = old.file_name();
        let file = file.to_string_lossy();
        if file.starts_with("woofmusic") && file != format!("{name}.svg") {
            let _ = std::fs::remove_file(old.path());
        }
    }
}

/// Volume mixers such as KDE's show the app's sound with its icon. Pulse
/// (and PipeWire, when mpv falls back to it) adds these properties to every
/// stream the app opens; mpv would name the icon after the stream instead. Call it first in `main`, before any thread.
pub fn name_the_sound() {
    if std::env::var_os("PULSE_PROP").is_some() {
        return;
    }
    let name = format!("{}.desktop", crate::APP_ID);
    let system = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".to_owned());
    // The user's own entry first: it's the one the taskbar uses too.
    let dirs = data_dir()
        .into_iter()
        .chain(system.split(':').map(PathBuf::from));
    let icon = dirs
        .filter_map(|dir| std::fs::read_to_string(dir.join("applications").join(&name)).ok())
        .find_map(|entry| icon_in(&entry))
        .unwrap_or_else(|| "woofmusic".to_owned());
    let props = format!(
        "{{ application.id = \"{}\" application.icon-name = \"{icon}\" }}",
        crate::APP_ID
    );
    let pulse = format!(
        "application.id={} application.icon_name={icon}",
        crate::APP_ID
    );
    // SAFETY: `main` calls this before it starts any other thread.
    unsafe {
        std::env::set_var("PIPEWIRE_PROPS", props);
        std::env::set_var("PULSE_PROP", pulse);
    }
}

/// The icon an entry names, if it is a plain icon name.
fn icon_in(entry: &str) -> Option<String> {
    let icon = entry
        .lines()
        .find_map(|line| line.strip_prefix("Icon="))?
        .trim();
    let plain = !icon.is_empty()
        && icon
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    plain.then(|| icon.to_owned())
}

fn in_flatpak() -> bool {
    Path::new("/.flatpak-info").exists()
}

/// The user's data folder on the host. Inside the Flatpak, `dirs` gives the
/// app's private one, which the desktop never reads.
fn data_dir() -> Option<PathBuf> {
    if !in_flatpak() {
        return dirs::data_dir();
    }
    std::env::var_os("HOST_XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|home| home.join(".local/share")))
}

/// A package's entry in a system data folder; ours in the user's is rewritten.
fn installed(name: &str, own: &Path) -> bool {
    let dirs = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".to_owned());
    dirs.split(':')
        .map(|dir| Path::new(dir).join("applications").join(name))
        .any(|path| path != own && path.exists())
}

/// The packaged entry, starting `exec`, with the icon `icon`.
fn entry(exec: &str, icon: &str) -> String {
    DESKTOP
        .lines()
        .map(|line| {
            if let Some(args) = line.strip_prefix("Exec=woofmusic") {
                format!("Exec={exec}{args}")
            } else if line.starts_with("Icon=") {
                format!("Icon={icon}")
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

/// Writes a new file and renames it over `path`. KDE notices a changed entry
/// only when its folder changes, and a rewrite in place leaves the folder as
/// it was: the taskbar would keep the old icon's name and show a blank one.
fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut new = path.as_os_str().to_owned();
    new.push(".new");
    std::fs::write(&new, bytes)?;
    std::fs::rename(&new, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entry_starts_this_executable() {
        let own = entry("\"/opt/woof music/woofmusic\"", "woofmusic-45bfb3");
        assert!(own.contains("\nExec=\"/opt/woof music/woofmusic\" %u\n"));
        let flatpak = entry("flatpak run com.laskywolf.woofmusic", "woofmusic-45bfb3");
        assert!(flatpak.contains("\nExec=flatpak run com.laskywolf.woofmusic %u\n"));
        assert!(own.contains("\nIcon=woofmusic-45bfb3\n"));
        assert_eq!(icon_in(&own).as_deref(), Some("woofmusic-45bfb3"));
        // Nothing that could break the PipeWire properties gets through.
        assert_eq!(icon_in("Icon=a\" b"), None);
        assert_eq!(icon_in("Name=WoofMusic"), None);
    }
}
