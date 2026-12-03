// Swift `DiagnosticsView`'s Recent Problems: the warnings and errors of the log.
// The log goes to stderr and to `woofmusic.log` next to the settings files.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;

use swiftytube::sync::incremental_sync_service::IncrementalSyncService;

const CLEARED: &str = "-- Recent Problems cleared --";
const SHOWN: usize = 30;
/// A longer log is shortened to `KEPT` at the start.
const LONGEST: usize = 1024 * 1024;
const KEPT: usize = 128 * 1024;
/// Libraries that report what isn't a problem: Discord isn't open (again
/// every few seconds), or the graphics driver lacks something unused.
const FILTER: &str = "warn,discord_rich_presence=error,sctk_adwaita=error,wgpu_hal=error";

pub fn log_path() -> Option<PathBuf> {
    IncrementalSyncService::default_defaults_path().map(|path| path.with_file_name("woofmusic.log"))
}

/// Writes every log line to stderr and to the log file.
struct Tee(Option<std::fs::File>);

impl Write for Tee {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if let Some(file) = &mut self.0 {
            let _ = file.write_all(bytes);
        }
        std::io::stderr().write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        std::io::stderr().flush()
    }
}

/// `RUST_LOG` still decides what is logged; warnings and errors by default.
pub fn init() {
    let file = log_path().and_then(|path| {
        std::fs::create_dir_all(path.parent()?).ok()?;
        // Writes into the same file: another window may have it open.
        if let Some(end) = std::fs::read(&path).ok().as_deref().and_then(shortened) {
            let _ = std::fs::write(&path, end);
        }
        OpenOptions::new().create(true).append(true).open(path).ok()
    });
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(FILTER))
        .target(env_logger::Target::Pipe(Box::new(Tee(file))))
        .init();
}

/// The last whole lines of a log that's too long.
fn shortened(log: &[u8]) -> Option<&[u8]> {
    if log.len() <= LONGEST {
        return None;
    }
    let end = &log[log.len() - KEPT..];
    let line = end.iter().position(|byte| *byte == b'\n')? + 1;
    Some(&end[line..])
}

/// The last warnings and errors after the last Clear, newest last.
pub fn recent_from(log: &str) -> Vec<String> {
    let mut problems: Vec<String> = Vec::new();
    for line in log.lines() {
        if line == CLEARED {
            problems.clear();
        } else if line.contains(" WARN ") || line.contains(" ERROR ") {
            problems.push(line.to_owned());
        }
    }
    problems.split_off(problems.len().saturating_sub(SHOWN))
}

pub fn recent() -> Vec<String> {
    let log = log_path().and_then(|path| std::fs::read(path).ok());
    recent_from(&String::from_utf8_lossy(&log.unwrap_or_default()))
}

pub fn clear() {
    if let Some(mut file) =
        log_path().and_then(|path| OpenOptions::new().create(true).append(true).open(path).ok())
    {
        let _ = writeln!(file, "{CLEARED}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_log_keeps_its_last_whole_lines() {
        let log = "a line\n".repeat(LONGEST / 7);
        assert_eq!(shortened(log.as_bytes()), None);
        let log = log + "b line\n";
        let end = shortened(log.as_bytes()).unwrap();
        assert!(end.len() <= KEPT && end.len() > KEPT - 7);
        assert!(end.starts_with(b"a line\n") && end.ends_with(b"b line\n"));
    }

    #[test]
    fn keeps_warnings_after_the_last_clear() {
        let log = format!(
            "[t INFO  a] fine\n[t WARN  a] old\n{CLEARED}\n[t INFO  a] fine\n[t ERROR a] new\n[t WARN  a] newer\n"
        );
        assert_eq!(recent_from(&log), ["[t ERROR a] new", "[t WARN  a] newer"]);
    }

    #[test]
    fn shows_only_the_last_thirty() {
        let log: String = (0..40).map(|i| format!("[t WARN  a] {i}\n")).collect();
        let shown = recent_from(&log);
        assert_eq!(shown.len(), SHOWN);
        assert_eq!(shown[0], "[t WARN  a] 10");
    }
}
