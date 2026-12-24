//! A shared buffer of console lines. Background threads add lines; the
//! console panel takes them on the main loop.

use std::sync::Mutex;

static PENDING: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn line(text: impl Into<String>) {
    let text = text.into();
    // Progress bars redraw with \r; keep only the last state of the line.
    let text = text.rsplit('\r').find(|s| !s.trim().is_empty()).unwrap_or("").to_string();
    PENDING.lock().unwrap_or_else(|e| e.into_inner()).push(text);
}

/// Announce a command before it runs.
pub fn command(display: &str) {
    line(format!("$ {display}"));
}

/// Take everything logged since the last call.
pub fn drain() -> Vec<String> {
    std::mem::take(&mut *PENDING.lock().unwrap_or_else(|e| e.into_inner()))
}
