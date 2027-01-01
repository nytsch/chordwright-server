//! Eine Bibliothek selbst anlegen: Wer vom Betreiber einen Einladungscode hat,
//! legt sich in der App eine eigene Bibliothek für bis zu `MAX_ACCOUNTS`
//! Zugänge an (die Leitung und vier Musiker). Ab Werk aus.
//!
//! ```text
//!   .chordwright/signup.json  (nur in der Hauptbibliothek)
//!     { enabled, maxLibraries, quotaMb,
//!       codes: [{ id, hash, createdAt, usedAt?, library? }] }
//! ```
//!
//! Gegen Missbrauch: Codes gelten einmal und 14 Tage und liegen nur als Hash
//! da; falsche Codes kosten Zeit; die Zahl der Bibliotheken und ihr Speicher
//! sind begrenzt; angelegt wird nur, wenn der Betreiber sein Impressum
//! eingetragen hat und die Bedingungen (legal.rs) bestätigt wurden. Sperren
//! und entfernen kann der Betreiber in `/admin`.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ring::digest;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::util::{hex, now_ms, pretty, write_atomic};

const FILE: &str = ".chordwright/signup.json";
/// Die Leitung und ihre Musiker zusammen.
pub const MAX_ACCOUNTS: usize = 5;
/// Der Stand der Bedingungen; wer anlegt, bestätigt genau diesen.
pub const TERMS_VERSION: &str = "2026-12-30";
const CODE_DAYS: i64 = 14;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const MAX_CODES: usize = 100;
const TRIES: u32 = 5;
const LOCKED_FOR: Duration = Duration::from_secs(30);
const ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Code {
    id: String,
    hash: String,
    created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    used_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    library: Option<String>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", default)]
struct State {
    enabled: bool,
    max_libraries: usize,
    quota_mb: u64,
    codes: Vec<Code>,
}

impl Default for State {
    fn default() -> Self {
        State {
            enabled: false,
            max_libraries: 10,
            quota_mb: 500,
            codes: Vec::new(),
        }
    }
}

/// Warum nichts angelegt wurde.
#[derive(Debug)]
pub enum Refused {
    Off,
    Full,
    Wrong,
    Locked(Duration),
    Bad(String),
}

pub struct Signup {
    file: PathBuf,
    state: Mutex<State>,
    wrong: Mutex<(u32, Option<Instant>)>,
}

fn random(n: usize) -> String {
    let mut bytes = vec![0u8; n];
    SystemRandom::new()
        .fill(&mut bytes)
        .expect("system randomness");
    bytes
        .iter()
        .map(|b| ALPHABET[*b as usize % ALPHABET.len()] as char)
        .collect()
}

fn hash(code: &str) -> String {
    hex(digest::digest(&digest::SHA256, code.as_bytes()).as_ref())
}

fn usable(c: &Code, now: i64) -> bool {
    c.used_at.is_none() && now - c.created_at < CODE_DAYS * DAY_MS
}

impl Signup {
    pub fn new(root: &Path) -> Signup {
        let file = root.join(FILE);
        let state = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        Signup {
            file,
            state: Mutex::new(state),
            wrong: Mutex::new((0, None)),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save(&self, state: &State) -> Result<(), String> {
        if let Some(dir) = self.file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = pretty(&serde_json::to_value(state).map_err(|e| e.to_string())?);
        write_atomic(&self.file, text.as_bytes()).map_err(|e| e.to_string())
    }

    pub fn enabled(&self) -> bool {
        self.lock().enabled
    }

    pub fn quota_mb(&self) -> u64 {
        self.lock().quota_mb
    }

    /// Was die Verwaltung sieht: die Einstellungen und die Codes ohne Code.
    pub fn view(&self) -> Value {
        let s = self.lock();
        let now = now_ms();
        let codes: Vec<Value> = s
            .codes
            .iter()
            .map(|c| {
                json!({ "id": c.id, "createdAt": c.created_at,
                        "expiresAt": c.created_at + CODE_DAYS * DAY_MS,
                        "usedAt": c.used_at, "library": c.library,
                        "open": usable(c, now) })
            })
            .collect();
        json!({ "enabled": s.enabled, "maxLibraries": s.max_libraries,
                "quotaMb": s.quota_mb, "maxAccounts": MAX_ACCOUNTS, "codes": codes })
    }

    /// Setzt, was in `body` steht.
    pub fn set(&self, body: &Value) -> Result<(), String> {
        let mut s = self.lock();
        let mut next = s.clone();
        if let Some(on) = body.get("enabled").and_then(Value::as_bool) {
            next.enabled = on;
        }
        if let Some(n) = body.get("maxLibraries").and_then(Value::as_u64) {
            next.max_libraries = n.min(1000) as usize;
        }
        if let Some(n) = body.get("quotaMb").and_then(Value::as_u64) {
            next.quota_mb = n.clamp(10, 100_000);
        }
        self.save(&next)?;
        *s = next;
        Ok(())
    }

    /// Ein neuer Einladungscode; im Klartext gibt es ihn nur hier.
    pub fn new_code(&self) -> Result<String, String> {
        let mut s = self.lock();
        let mut next = s.clone();
        let now = now_ms();
        // Alte Einträge weichen den neuen.
        while next.codes.len() >= MAX_CODES {
            let at = next.codes.iter().position(|c| !usable(c, now)).unwrap_or(0);
            next.codes.remove(at);
        }
        let code = random(12);
        next.codes.push(Code {
            id: random(8),
            hash: hash(&code),
            created_at: now,
            used_at: None,
            library: None,
        });
        self.save(&next)?;
        *s = next;
        Ok(code)
    }

    pub fn remove_code(&self, id: &str) -> Result<bool, String> {
        let mut s = self.lock();
        let mut next = s.clone();
        next.codes.retain(|c| c.id != id);
        let found = next.codes.len() != s.codes.len();
        self.save(&next)?;
        *s = next;
        Ok(found)
    }

    /// Prüft den Code und ruft `create` auf, das die Bibliothek anlegt und ihre
    /// id liefert; der Code ist danach verbraucht. Die Sperre bleibt dabei zu,
    /// damit ein Code nicht zweimal gilt.
    pub fn redeem<T>(
        &self,
        code: &str,
        existing: usize,
        create: impl FnOnce() -> Result<(String, T), String>,
    ) -> Result<T, Refused> {
        let mut s = self.lock();
        if !s.enabled {
            return Err(Refused::Off);
        }
        let mut wrong = self.wrong.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(until) = wrong.1 {
            let now = Instant::now();
            if now < until {
                return Err(Refused::Locked(until - now));
            }
            *wrong = (0, None);
        }
        let want = hash(code.trim().to_lowercase().as_str());
        let now = now_ms();
        let Some(at) = s
            .codes
            .iter()
            .position(|c| c.hash == want && usable(c, now))
        else {
            wrong.0 += 1;
            if wrong.0 >= TRIES {
                wrong.1 = Some(Instant::now() + LOCKED_FOR);
            }
            return Err(Refused::Wrong);
        };
        if existing >= s.max_libraries {
            return Err(Refused::Full);
        }
        let (library, out) = create().map_err(Refused::Bad)?;
        s.codes[at].used_at = Some(now);
        s.codes[at].library = Some(library);
        if let Err(e) = self.save(&s) {
            crate::shout!("signup.json: {e}");
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh(name: &str) -> Signup {
        let dir = std::env::temp_dir().join(format!("cw-signup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Signup::new(&dir)
    }

    fn redeem(s: &Signup, code: &str, existing: usize) -> Result<(), Refused> {
        s.redeem(code, existing, || Ok(("lib".to_string(), ())))
    }

    #[test]
    fn a_code_counts_once_and_only_while_it_is_on() {
        let s = fresh("once");
        let code = s.new_code().unwrap();
        assert!(matches!(redeem(&s, &code, 0), Err(Refused::Off)));
        s.set(&json!({ "enabled": true })).unwrap();
        assert!(redeem(&s, &code.to_uppercase(), 0).is_ok());
        assert!(matches!(redeem(&s, &code, 0), Err(Refused::Wrong)));
        assert!(!s.view().to_string().contains(&code));
    }

    #[test]
    fn guessing_is_slowed_and_the_number_of_libraries_is_capped() {
        let s = fresh("guess");
        s.set(&json!({ "enabled": true, "maxLibraries": 1 }))
            .unwrap();
        let code = s.new_code().unwrap();
        assert!(matches!(redeem(&s, &code, 1), Err(Refused::Full)));
        for _ in 0..TRIES {
            assert!(matches!(redeem(&s, "nope", 0), Err(Refused::Wrong)));
        }
        assert!(matches!(redeem(&s, &code, 0), Err(Refused::Locked(_))));
    }
}
