//! Die Verwaltung über HTTPS, für den Besitzer des Servers: Zustand,
//! Sicherheitsprüfung, Leistung, Update-Abfrage. Gedacht für einen Server auf
//! einem VPS hinter Caddy, den niemand mehr per Home-Assistant-Oberfläche
//! erreicht — eine Cloud-Session oder die Verwaltungsseite (`/admin`, admin.html)
//! liest damit, ohne SSH.
//!
//!   GET  /api/admin/status   → { version, uptime, host, process, library, usage, security, … }
//!   GET  /api/admin/update   → { current, latest, newer, url } (fragt GitHub)
//!   GET  /api/admin/log      → { lines: [{ at, error, text }] } (?limit=, höchstens 1000; Tokens geschwärzt)
//!   GET  /api/admin/changes  → { changes } wie /api/changes (?limit=, höchstens 500)
//!   GET  /api/admin/audio, DELETE /api/admin/audio/<id>[?force=1] → audio.rs
//!   …    /api/admin/backups… → dieselben Wege wie /api/backups, dazu /<id>/zip
//!   POST   /api/admin/restart → 202, dann beendet sich das Programm; Docker startet es neu
//!   POST   /api/admin/session → Cookie für /admin/panel/ (nur wo es die Web-UI gibt)
//!   DELETE /api/admin/session → Cookie weg
//!   …      /admin/panel/      → die Web-UI des Add-ons (Musiker, Bibliotheken, KI,
//!                               ChurchTools), durchgereicht an panel.rs auf 127.0.0.1
//!   GET  /admin              → die Seite (ohne Token; sie fragt ihn und ruft die Wege oben)
//!
//!   POST /api/admin/update   → legt eine Update-Anforderung ab (nur das neueste Release)
//!
//! Nur mit dem Token des Besitzers: kein Musiker, kein gekoppelter Browser,
//! und nie ohne gesetzten Token. Gelesen wird nur — bis auf das Update: der
//! Server tut es nicht selbst (kein Docker-Zugriff im Container), er legt nur
//! `update-request.json` in sein State-Verzeichnis. Ein Dienst auf dem VPS
//! (`scripts/vps-updater/`, systemd-Pfad-Einheit) führt dann ein festes Skript
//! aus und schreibt `update-status.json` zurück. Sicherungen laufen weiter über
//! /api/backups.

use std::path::Path;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};

use crate::http::Shared;
use crate::util::{now_ms, parse_iso};

pub const PAGE: &str = include_str!("admin.html");
const RELEASES: &str = "https://api.github.com";

fn level(id: &str, level: &str, text: &str) -> Value {
    json!({ "id": id, "level": level, "text": text })
}

/// `key: value kB` lines of a /proc file, in kB, for the key asked.
fn proc_kb(file: &str, key: &str) -> Option<u64> {
    std::fs::read_to_string(file)
        .ok()?
        .lines()
        .find_map(|l| l.strip_prefix(key)?.strip_prefix(':'))
        .and_then(|v| v.split_whitespace().next()?.parse().ok())
}

fn dir_bytes(dir: &Path, depth: u8) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() && depth > 0 => dir_bytes(&e.path(), depth - 1),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

fn host() -> Value {
    let load: Vec<f64> = std::fs::read_to_string("/proc/loadavg")
        .unwrap_or_default()
        .split_whitespace()
        .take(3)
        .filter_map(|v| v.parse().ok())
        .collect();
    let uptime = std::fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|v| v.split_whitespace().next()?.parse::<f64>().ok());
    json!({
        "name": gethostname::gethostname().to_string_lossy(),
        "load": load,
        "memTotalKb": proc_kb("/proc/meminfo", "MemTotal"),
        "memAvailableKb": proc_kb("/proc/meminfo", "MemAvailable"),
        "uptimeS": uptime,
    })
}

/// What the server knows about itself and its library. `https`: the request
/// came in over https (directly or by Caddy's `x-forwarded-proto`).
pub fn status(s: &Shared, https: bool, started: i64) -> Value {
    let now = now_ms();
    let backups = s.backups.list();
    let (songs, sets, bytes) = s.backups.tally();
    let day = s.usage.report(1);
    let week = s.usage.report(7);
    let members = s.members();
    let expired = members
        .iter()
        .filter(|m| m.until.is_some_and(|u| u < now))
        .count();
    let avg_ms = |t: &crate::usage::Tally| {
        if t.requests == 0 {
            0.0
        } else {
            (t.busy_us as f64 / t.requests as f64 / 10.0).round() / 100.0
        }
    };
    let denied = week.total.kinds.get("denied").copied().unwrap_or(0);

    let mut checks = Vec::new();
    checks.push(match s.token.len() {
        0 => level(
            "token",
            "bad",
            "Kein Token gesetzt: jeder im Netz darf lesen und schreiben.",
        ),
        1..=23 => level("token", "warn", "Der Token ist kurz (unter 24 Zeichen)."),
        _ => level("token", "ok", "Token gesetzt."),
    });
    checks.push(if https || s.ca_der.is_some() {
        level("https", "ok", "Verbindung über https.")
    } else {
        level(
            "https",
            "warn",
            "Diese Anfrage kam ohne https an (kein Caddy davor, oder x-forwarded-proto fehlt).",
        )
    });
    checks.push(match backups.first() {
        None => level("backup", "bad", "Es gibt noch keine Sicherung."),
        Some(last) => {
            let age_h = parse_iso(&last.created_at).map(|t| (now - t) as f64 / 3.6e6);
            let limit = if s.backup_every > 0.0 {
                s.backup_every * 2.0
            } else {
                24.0 * 7.0
            };
            match age_h {
                Some(h) if h <= limit => level("backup", "ok", "Letzte Sicherung ist aktuell."),
                _ => level(
                    "backup",
                    "warn",
                    "Die letzte Sicherung ist älter als erwartet.",
                ),
            }
        }
    });
    checks.push(if s.pairing.is_some() {
        level(
            "pairing",
            "warn",
            "Ein Kopplungscode ist aktiv: Browser können sich damit anmelden.",
        )
    } else {
        level("pairing", "ok", "Keine offene Kopplung.")
    });
    checks.push(if expired > 0 {
        level(
            "members",
            "warn",
            &format!("{expired} abgelaufene(r) Musiker-Zugang/Zugänge, noch eingetragen."),
        )
    } else {
        level("members", "ok", "Keine abgelaufenen Zugänge.")
    });
    checks.push(if denied > 50 {
        level(
            "denied",
            "warn",
            &format!("{denied} abgewiesene Anfragen in 7 Tagen — Token geraten?"),
        )
    } else {
        level(
            "denied",
            "ok",
            &format!("{denied} abgewiesene Anfragen in 7 Tagen."),
        )
    });

    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "now": now,
        "started": started,
        "uptimeS": (now - started) / 1000,
        "host": host(),
        "process": { "rssKb": proc_kb("/proc/self/status", "VmRSS"), "listeners": s.listeners.count() },
        "library": {
            "songs": songs, "sets": sets, "bytes": bytes,
            "dirBytes": dir_bytes(&s.root, 3),
            "members": members.len(), "expiredMembers": expired,
            "backups": backups.len(),
            "lastBackup": backups.first().map(|b| b.created_at.clone()),
            "backupEveryHours": s.backup_every, "backupKeep": s.backup_keep,
        },
        "usage": {
            "day": { "requests": day.total.requests, "avgMs": avg_ms(&day.total), "bytes": day.total.bytes },
            "week": { "requests": week.total.requests, "avgMs": avg_ms(&week.total), "bytes": week.total.bytes, "kinds": week.total.kinds },
            "hourly": day.hourly, "daily": week.daily,
        },
        "security": checks,
    })
}

fn newer(latest: &str, current: &str) -> bool {
    let parse = |v: &str| -> Vec<u64> {
        v.trim_start_matches('v')
            .split('.')
            .map(|p| p.parse().unwrap_or(0))
            .collect()
    };
    parse(latest) > parse(current)
}

/// The newest release on GitHub against the running version.
pub async fn update() -> Value {
    let current = env!("CARGO_PKG_VERSION");
    let request = hyper::Request::get("/")
        .header("user-agent", "chordwright-server-admin")
        .header("accept", "application/vnd.github+json");
    match crate::outbound::fetch(
        RELEASES,
        request,
        "/repos/nytsch/chordwright-server/releases/latest",
        Bytes::new(),
        Duration::from_secs(10),
        1 << 20,
    )
    .await
    {
        Ok(r) if r.status == 200 => {
            let j = r.json();
            let latest = j["tag_name"]
                .as_str()
                .unwrap_or_default()
                .trim_start_matches('v')
                .to_string();
            json!({
                "current": current, "latest": latest, "newer": newer(&latest, current),
                "url": j["html_url"], "published": j["published_at"],
            })
        }
        Ok(r) => json!({ "current": current, "error": format!("GitHub: {}", r.status) }),
        Err(e) => json!({ "current": current, "error": e }),
    }
}

fn state_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("ADDON_DATA_DIR").unwrap_or_else(|_| "/data".into()))
}

/// A version as the updater accepts it: three numbers, nothing else.
pub fn valid_version(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit()))
}

/// What the updater on the VPS reports: whether it is installed, and the
/// state of the last job (`requested`, `running`, `done`, `failed`).
pub fn job(dir: &Path) -> Value {
    let read = |name: &str| {
        std::fs::read_to_string(dir.join(name))
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
    };
    json!({
        "installed": dir.join("updater.json").exists(),
        "pending": read("update-request.json"),
        "last": read("update-status.json"),
    })
}

/// Ask the updater for the newest release. Only that one, only when it is
/// newer, only when the updater is installed and idle.
pub async fn request_update() -> (u16, Value) {
    let dir = state_dir();
    let info = update().await;
    let state = job(&dir);
    if state["installed"] != true {
        return (
            409,
            json!({ "error": "Der Updater ist auf dem VPS nicht installiert." }),
        );
    }
    if !state["pending"].is_null() {
        return (409, json!({ "error": "Ein Update ist schon angefordert." }));
    }
    if info["newer"] != true {
        return (
            409,
            json!({ "error": "Es gibt kein neueres Release.", "update": info }),
        );
    }
    let version = info["latest"].as_str().unwrap_or_default().to_string();
    if !valid_version(&version) {
        return (
            502,
            json!({ "error": "Unlesbare Versionsnummer von GitHub." }),
        );
    }
    let body = json!({ "version": version, "requestedAt": now_ms() });
    let tmp = dir.join("update-request.json.tmp");
    let done = std::fs::write(&tmp, body.to_string())
        .and_then(|_| std::fs::rename(&tmp, dir.join("update-request.json")));
    match done {
        Ok(()) => (202, json!({ "requested": version })),
        Err(e) => (
            500,
            json!({ "error": format!("Anforderung nicht geschrieben: {e}") }),
        ),
    }
}

/// `update()` plus the job state, for the page and for cloud sessions.
pub async fn update_with_job() -> Value {
    let mut v = update().await;
    v["job"] = job(&state_dir());
    v
}

/// Whether `POST /api/admin/restart` may end this process: only the program
/// in a container that brings it back (`restart: unless-stopped` on a VPS) —
/// never the desktop app, which runs the server inside its own process.
static RESTARTABLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn allow_restart() {
    RESTARTABLE.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub fn restartable() -> bool {
    RESTARTABLE.load(std::sync::atomic::Ordering::Relaxed)
}

/// The add-on's web UI (panel.rs) where there is no Home Assistant in front
/// of it: its port on this machine and the main library's token. Set once by
/// the program; the server then hands `/admin/panel/` through to it, for a
/// browser that logged in on the admin page (`POST /api/admin/session`).
static PANEL: std::sync::OnceLock<(u16, String)> = std::sync::OnceLock::new();

pub const PANEL_COOKIE: &str = "cw_panel";

/// Hand `/admin/panel/` to the web UI on `port` (127.0.0.1), for the owner
/// of the library with `token`. Only once; a token shorter than 16 never.
pub fn set_panel(port: u16, token: &str) {
    if token.len() >= 16 {
        let _ = PANEL.set((port, token.to_string()));
    }
}

/// The panel's port, when `token` is the token it is for.
pub fn panel_for(token: &str) -> Option<u16> {
    PANEL
        .get()
        .filter(|(_, t)| !token.is_empty() && t == token)
        .map(|(p, _)| *p)
}

/// What the session cookie holds: an HMAC of the token, never the token.
pub fn panel_cookie() -> Option<String> {
    let (_, token) = PANEL.get()?;
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, token.as_bytes());
    Some(crate::util::hex(
        ring::hmac::sign(&key, b"chordwright-admin-panel").as_ref(),
    ))
}

/// The panel's port, when the request's cookies carry a valid session.
pub fn panel_by_cookie(cookies: &str) -> Option<u16> {
    let want = panel_cookie()?;
    let have = cookies.split(';').find_map(|c| {
        let (k, v) = c.trim().split_once('=')?;
        (k == PANEL_COOKIE).then_some(v)
    })?;
    let same = have.len() == want.len()
        && have
            .bytes()
            .zip(want.bytes())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0;
    same.then(|| PANEL.get().map(|(p, _)| *p)).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_versions_pass() {
        assert!(valid_version("2.18.0"));
        for bad in [
            "",
            "2.18",
            "2.18.0.1",
            "v2.18.0",
            "2.18.0; rm",
            "../1.2.3",
            "1..2",
        ] {
            assert!(!valid_version(bad), "{bad}");
        }
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(newer("v2.16.1", "2.16.0"));
        assert!(newer("2.17.0", "2.16.9"));
        assert!(!newer("2.16.0", "2.16.0"));
        assert!(!newer("2.9.0", "2.16.0"));
    }
}
