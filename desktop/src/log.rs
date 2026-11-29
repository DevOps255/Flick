//! A small log file in the settings folder, `flick.log`, so that a problem seen on one PC can be read afterwards.
//!
//! It records what decides a transfer: a pairing, the private network, a send and how it ended. It holds no file
//! content and no file name beyond what the user chose to send. It is cut back when it grows past half a megabyte.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const MAX_BYTES: u64 = 512 * 1024;

struct Log {
    path: PathBuf,
    started: Instant,
}

static LOG: OnceLock<Mutex<Log>> = OnceLock::new();

/// Starts the log in `folder`. Without this call, [`line`] does nothing.
pub fn init(folder: &Path) {
    let path = folder.join("flick.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::remove_file(&path);
    }
    let _ = LOG.set(Mutex::new(Log {
        path,
        started: Instant::now(),
    }));
    let unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    line(&format!("start, unix time {unix}"));
}

/// Adds one line, with the seconds since the start.
pub fn line(text: &str) {
    let Some(log) = LOG.get() else { return };
    let Ok(log) = log.lock() else { return };
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&log.path) {
        let _ = writeln!(file, "[{:>7.1}s] {text}", log.started.elapsed().as_secs_f32());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_appended_with_a_time() {
        let dir = std::env::temp_dir().join(format!("flick-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        init(&dir);
        line("paired with 0A0B");
        let text = std::fs::read_to_string(dir.join("flick.log")).unwrap();
        assert!(text.contains("paired with 0A0B"));
        assert!(text.lines().all(|l| l.starts_with('[')));
    }
}
