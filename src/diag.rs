//! A small startup log for troubleshooting, at
//! `%LOCALAPPDATA%\ClaudeUsageWidget\debug.log`. It starts fresh on each
//! launch and stops after a few hundred lines, so it never grows.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_LINES: u32 = 400;
/// How many layout passes get logged in detail after a (re)created widget.
const DETAILED_PASSES: u32 = 8;

static LINES: AtomicU32 = AtomicU32::new(0);
static PASSES: AtomicU32 = AtomicU32::new(0);

fn path() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("ClaudeUsageWidget");
    let _ = std::fs::create_dir_all(&dir);
    Some(dir.join("debug.log"))
}

/// Empties the log. Called once this copy knows it's the only one running.
pub fn start() {
    if let Some(p) = path() {
        let _ = std::fs::write(p, b"");
    }
}

pub fn log(msg: &str) {
    if LINES.fetch_add(1, Ordering::Relaxed) >= MAX_LINES {
        return;
    }
    let Some(p) = path() else { return };
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(p) {
        let ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        let _ = writeln!(f, "{ms} {msg}");
    }
}

/// True for the first few layout passes (and again after `reset_passes`),
/// so those get logged in detail without logging every second forever.
pub fn detailed_pass() -> bool {
    PASSES.fetch_add(1, Ordering::Relaxed) < DETAILED_PASSES
}

pub fn reset_passes() {
    PASSES.store(0, Ordering::Relaxed);
}
