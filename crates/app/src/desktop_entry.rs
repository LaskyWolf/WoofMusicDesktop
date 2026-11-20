//! The taskbar icon on Linux. A Wayland compositor finds a window's icon
//! through the desktop entry named after its app id; winit can't send one.
//! When no package installed that entry, the app writes its own to the
//! user's data folder, as AppImage integration does. Its icon is the logo
//! in the accent, one file per accent, so the taskbar picks up a change.

use std::path::{Path, PathBuf};

const DESKTOP: &str = include_str!("../../../packaging/linux/com.laskywolf.woofmusic.desktop");
const ICON: &[u8] = include_bytes!("../assets/woofmusic.svg");

/// Writes the entry and the icon in `accent` unless an installed one
/// exists. Failing only costs the icon, so errors go to the log.
pub fn ensure(accent: iced::Color) {
    let Some(home) = dirs::data_dir() else {
        return;
    };
    let name = format!("{}.desktop", crate::APP_ID);
    let own = home.join("applications").join(&name);
    if installed(&name, &own) {
        return;
    }
    // An AppImage runs from a temporary mount: start the image itself.
    let exe = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok());
    let Some(exe) = exe else {
        return;
    };
    let [r, g, b, _] = accent.into_rgba8();
    let hex = format!("{r:02X}{g:02X}{b:02X}");
    // A new name, not a rewritten file: the taskbar caches icons by name and
    // reloads them when the entry changes.
    let name = format!("woofmusic-{}", hex.to_lowercase());
    let entry = entry(&exe, &name);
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
    // The other accents' icons.
    for old in std::fs::read_dir(&icons).into_iter().flatten().flatten() {
        let file = old.file_name();
        let file = file.to_string_lossy();
        if file.starts_with("woofmusic") && file != format!("{name}.svg") {
            let _ = std::fs::remove_file(old.path());
        }
    }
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

/// The packaged entry, starting this executable, with the icon `icon`.
fn entry(exe: &Path, icon: &str) -> String {
    DESKTOP
        .lines()
        .map(|line| {
            if let Some(args) = line.strip_prefix("Exec=woofmusic") {
                format!("Exec=\"{}\"{args}", exe.display())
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

fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entry_starts_this_executable() {
        let entry = entry(Path::new("/opt/woof music/woofmusic"), "woofmusic-45bfb3");
        assert!(entry.contains("\nExec=\"/opt/woof music/woofmusic\" %u\n"));
        assert!(entry.contains("\nIcon=woofmusic-45bfb3\n"));
    }
}
