//! The server's own log, also kept in memory: the last lines that went to
//! stdout and stderr, for the admin page (`GET /api/admin/log`). On a VPS the
//! log otherwise lives only in `docker compose logs`, which needs SSH.
//!
//! `say!` is `println!`, `shout!` is `eprintln!` — both also keep the line.

use std::collections::VecDeque;
use std::sync::Mutex;

use serde_json::{json, Value};

/// Lines kept, newest last.
const KEEP: usize = 1000;

static LINES: Mutex<VecDeque<(i64, bool, String)>> = Mutex::new(VecDeque::new());

#[doc(hidden)]
pub fn keep(error: bool, line: String) {
    let mut all = LINES.lock().unwrap_or_else(|e| e.into_inner());
    if all.len() >= KEEP {
        all.pop_front();
    }
    all.push_back((crate::util::now_ms(), error, line));
}

/// The newest `limit` lines, oldest first, each `{ at, error, text }`; any
/// `hide` (a token) is blotted out.
pub fn recent(limit: usize, hide: &[&str]) -> Value {
    let all = LINES.lock().unwrap_or_else(|e| e.into_inner());
    let lines: Vec<Value> = all
        .iter()
        .skip(all.len().saturating_sub(limit))
        .map(|(at, error, text)| {
            let mut text = text.clone();
            for h in hide.iter().filter(|h| h.len() >= 4) {
                text = text.replace(h, "••••");
            }
            json!({ "at": at, "error": error, "text": text })
        })
        .collect();
    Value::Array(lines)
}

#[macro_export]
macro_rules! say {
    ($($t:tt)*) => {{
        let line = format!($($t)*);
        println!("{line}");
        $crate::log::keep(false, line);
    }};
}

#[macro_export]
macro_rules! shout {
    ($($t:tt)*) => {{
        let line = format!($($t)*);
        eprintln!("{line}");
        $crate::log::keep(true, line);
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_lines_and_hides_tokens() {
        crate::say!("hello {}", "secret-token");
        crate::shout!("oops");
        let lines = recent(1000, &["secret-token"]);
        let lines = lines.as_array().unwrap();
        assert!(lines.iter().any(|l| l["text"] == "hello ••••"));
        assert!(lines
            .iter()
            .any(|l| l["text"] == "oops" && l["error"] == true));
        assert!(!lines
            .iter()
            .any(|l| l["text"].as_str().unwrap().contains("secret")));
    }
}
