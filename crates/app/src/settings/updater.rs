//! Updates from GitHub Releases. The app checks the latest release at start,
//! downloads the package for this system, and keeps it only if its SHA-256
//! matches the `<package>.sha256` file CI publishes next to it.
//!
//! - Linux AppImage: the new file replaces the old one; the next start runs it.
//! - Windows installer copy: the new installer runs silently, then reopens the app.
//! - Anything else (a `cargo` build, a read-only folder): the app only says a
//!   new version is out and links the Releases page.

use std::io::Write;
use std::path::{Path, PathBuf};

use semver::Version;
use sha2::{Digest, Sha256};
use swiftytube::sync::incremental_sync_service::IncrementalSyncService;

const LATEST: &str = "https://api.github.com/repos/LaskyWolf/WoofMusicDesktop/releases/latest";
pub const RELEASES_PAGE: &str = "https://github.com/LaskyWolf/WoofMusicDesktop/releases";

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: Version,
    /// The package for this system and its checksum file; `None` when the
    /// release has no package this copy can install.
    pub package: Option<(String, String)>,
}

/// How this copy was installed, and so how it updates.
#[derive(Debug, Clone, PartialEq)]
pub enum Install {
    AppImage(PathBuf),
    /// Installed by the Windows installer, in a folder this user can write.
    WindowsInstaller,
    /// Why this copy can't update itself.
    Manual(&'static str),
}

pub fn install() -> Install {
    let writable = |dir: &Path| {
        tempfile_in(dir).is_ok_and(|(file, path)| {
            drop(file);
            std::fs::remove_file(path).is_ok()
        })
    };
    if cfg!(target_os = "linux") {
        // Set by the AppImage runtime to the file that was started.
        let Some(path) = std::env::var_os("APPIMAGE").map(PathBuf::from) else {
            return Install::Manual(
                "This copy isn't an AppImage. Update it the way you installed it.",
            );
        };
        return match path.parent() {
            Some(dir) if writable(dir) => Install::AppImage(path),
            _ => Install::Manual("The AppImage's folder is read-only."),
        };
    }
    if cfg!(windows) {
        let dir = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_owned));
        return match dir {
            Some(dir) if !dir.join("unins000.exe").exists() => {
                Install::Manual("This copy wasn't installed with the WoofMusic installer.")
            }
            Some(dir) if writable(&dir) => Install::WindowsInstaller,
            _ => Install::Manual(
                "WoofMusic is installed for all users: run the new installer yourself.",
            ),
        };
    }
    Install::Manual("Updates aren't available on this system.")
}

/// The switch in Settings: on unless this file exists next to the settings.
fn off_marker() -> Option<PathBuf> {
    IncrementalSyncService::default_defaults_path().map(|p| p.with_file_name("update-check-off"))
}

pub fn check_enabled() -> bool {
    off_marker().is_none_or(|path| !path.exists())
}

pub fn set_check_enabled(on: bool) -> std::io::Result<()> {
    let Some(path) = off_marker() else {
        return Ok(());
    };
    if on {
        match std::fs::remove_file(path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    } else {
        std::fs::write(path, "")
    }
}

/// The check at start runs only where an update can be installed, so a
/// development build never calls GitHub on its own.
pub fn check_at_start() -> bool {
    check_enabled() && !matches!(install(), Install::Manual(_))
}

/// `tag` when it names a version newer than `current`; `v1.2.0` and `1.2.0` both work.
pub fn newer(current: &str, tag: &str) -> Option<Version> {
    let current = Version::parse(current).ok()?;
    let latest = Version::parse(tag.trim_start_matches('v')).ok()?;
    (latest > current).then_some(latest)
}

/// The package this system installs, among a release's file names.
fn package_name<'a>(names: &[&'a str]) -> Option<&'a str> {
    names.iter().copied().find(|name| {
        if cfg!(windows) {
            name.ends_with("-setup.exe")
        } else {
            name.ends_with(".AppImage")
        }
    })
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("WoofMusicDesktop/", env!("CARGO_PKG_VERSION")))
        .build()
        .unwrap_or_default()
}

/// The latest release when it is newer than this copy.
/// `WOOF_RELEASES` points it at another address, for tests.
pub async fn check() -> Result<Option<Release>, String> {
    #[derive(serde::Deserialize)]
    struct Asset {
        name: String,
        browser_download_url: String,
    }
    #[derive(serde::Deserialize)]
    struct Latest {
        tag_name: String,
        assets: Vec<Asset>,
    }
    let url = std::env::var("WOOF_RELEASES").unwrap_or_else(|_| LATEST.to_owned());
    let latest: Latest = client()
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| e.to_string())?
        .bytes()
        .await
        .map_err(|e| e.to_string())
        .and_then(|body| serde_json::from_slice(&body).map_err(|e| e.to_string()))?;
    let Some(version) = newer(env!("CARGO_PKG_VERSION"), &latest.tag_name) else {
        return Ok(None);
    };
    let url = |name: &str| {
        latest
            .assets
            .iter()
            .find(|asset| asset.name == name)
            .map(|asset| asset.browser_download_url.clone())
    };
    let names: Vec<&str> = latest.assets.iter().map(|a| a.name.as_str()).collect();
    let package =
        package_name(&names).and_then(|name| Some((url(name)?, url(&format!("{name}.sha256"))?)));
    Ok(Some(Release { version, package }))
}

/// The hash in a `sha256sum` line ("<hex>  <name>"), lowercased.
pub fn expected_hash(sums: &str) -> Option<String> {
    let hash = sums.split_whitespace().next()?.to_ascii_lowercase();
    (hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then_some(hash)
}

/// A new file next to `dir`'s contents, removed by the caller.
fn tempfile_in(dir: &Path) -> std::io::Result<(std::fs::File, PathBuf)> {
    let path = dir.join(format!(".woofmusic-update-{}", std::process::id()));
    Ok((std::fs::File::create(&path)?, path))
}

/// Downloads `url` into `path` and returns its SHA-256. The file is removed
/// on any error.
async fn download(url: &str, path: &Path) -> Result<String, String> {
    let result = async {
        let mut response = client()
            .get(url)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| e.to_string())?;
        let mut file = std::fs::File::create(path).map_err(|e| e.to_string())?;
        let mut hasher = Sha256::new();
        while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
            hasher.update(&chunk);
            file.write_all(&chunk).map_err(|e| e.to_string())?;
        }
        file.sync_all().map_err(|e| e.to_string())?;
        Ok(format!("{:x}", hasher.finalize()))
    }
    .await;
    if result.is_err() {
        let _ = std::fs::remove_file(path);
    }
    result
}

/// Downloads the package to `path` and keeps it only when its hash matches.
pub async fn fetch_verified(package: &str, sums: &str, path: &Path) -> Result<(), String> {
    let text = client()
        .get(sums)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    let expected = expected_hash(&text).ok_or("The release's checksum file is malformed.")?;
    let actual = download(package, path).await?;
    if actual != expected {
        let _ = std::fs::remove_file(path);
        return Err(
            "The download doesn't match the release's checksum, so it was thrown away.".into(),
        );
    }
    Ok(())
}

/// What happens after a verified install.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Installed {
    /// The new version runs at the next start.
    Restart,
    /// The installer is running; the app must quit so it can replace the files.
    Quit,
}

pub async fn install_update(release: Release) -> Result<Installed, String> {
    let (package, sums) = release
        .package
        .ok_or("This release has no package for this system.")?;
    match install() {
        Install::AppImage(path) => {
            let new = path.with_extension("AppImage.download");
            fetch_verified(&package, &sums, &new).await?;
            make_executable(&new)?;
            // A rename on the same disk is atomic: the AppImage is either the
            // old file or the new one. The running app keeps the old one open.
            std::fs::rename(&new, &path).map_err(|e| {
                let _ = std::fs::remove_file(&new);
                e.to_string()
            })?;
            Ok(Installed::Restart)
        }
        Install::WindowsInstaller => {
            let setup =
                std::env::temp_dir().join(format!("WoofMusic-{}-setup.exe", release.version));
            fetch_verified(&package, &sums, &setup).await?;
            // The installer reopens the app after a silent install.
            std::process::Command::new(&setup)
                .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CURRENTUSER"])
                .spawn()
                .map_err(|e| e.to_string())?;
            Ok(Installed::Quit)
        }
        Install::Manual(reason) => Err(reason.to_owned()),
    }
}

#[cfg(unix)]
fn make_executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
        .map_err(|e| e.to_string())
}

#[cfg(not(unix))]
fn make_executable(_: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert_eq!(newer("0.1.0", "v0.2.0"), Some(Version::new(0, 2, 0)));
        assert_eq!(newer("0.1.0", "0.1.1"), Some(Version::new(0, 1, 1)));
        assert_eq!(newer("0.10.0", "v0.9.0"), None, "numbers, not text");
        assert_eq!(newer("0.2.0", "v0.2.0"), None);
        assert_eq!(
            newer("1.0.0", "v1.0.0-beta.1"),
            None,
            "a pre-release is older"
        );
        assert_eq!(newer("0.1.0", "nightly"), None);
    }

    #[test]
    fn reads_a_sha256sum_line() {
        let hash = "A".repeat(64);
        assert_eq!(
            expected_hash(&format!("{hash}  WoofMusic-x86_64.AppImage\n")),
            Some("a".repeat(64))
        );
        assert_eq!(expected_hash("abc  file"), None);
        assert_eq!(expected_hash(&"g".repeat(64)), None);
        assert_eq!(expected_hash(""), None);
    }

    #[test]
    fn picks_this_systems_package() {
        let names = [
            "WoofMusic-x86_64.AppImage",
            "WoofMusic-0.2.0-setup.exe",
            "WoofMusic-x86_64.AppImage.sha256",
        ];
        let expected = if cfg!(windows) {
            "WoofMusic-0.2.0-setup.exe"
        } else {
            "WoofMusic-x86_64.AppImage"
        };
        assert_eq!(package_name(&names), Some(expected));
    }

    /// Serves `files` once each over HTTP on a local port and returns its address.
    fn serve(files: Vec<Vec<u8>>) -> String {
        use std::io::Read;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for body in files {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                let _ = stream.read(&mut request);
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        address
    }

    fn run<T>(future: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(future)
    }

    #[test]
    fn keeps_a_download_that_matches_its_checksum() {
        let package = b"new version".to_vec();
        let sums = format!(
            "{:x}  WoofMusic-x86_64.AppImage\n",
            Sha256::digest(&package)
        );
        let address = serve(vec![sums.into_bytes(), package.clone()]);
        let dir = std::env::temp_dir().join(format!("woof-update-ok-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("new.AppImage");
        run(fetch_verified(&address, &address, &path)).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), package);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn throws_away_a_download_that_does_not_match() {
        let sums = format!(
            "{:x}  WoofMusic-x86_64.AppImage\n",
            Sha256::digest(b"the real one")
        );
        let address = serve(vec![sums.into_bytes(), b"tampered".to_vec()]);
        let dir = std::env::temp_dir().join(format!("woof-update-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("new.AppImage");
        assert!(run(fetch_verified(&address, &address, &path)).is_err());
        assert!(!path.exists(), "an unverified file must not stay on disk");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
