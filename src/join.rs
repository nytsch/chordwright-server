//! Registrierung neuer Musiker per QR-Code: Die Leitung schaltet einen
//! Einladungscode ein, der als QR-Code (Link `…/join#c=<code>`) weitergegeben
//! wird. Wer ihn scannt, trägt Name und Instrumente ein, bestätigt den
//! Datenschutzhinweis und wartet. Erst wenn die Leitung die Anfrage freigibt,
//! entsteht der Zugang; sein Token geht genau einmal an das Gerät, das gefragt
//! hat (dessen Geheimnis nur als Hash gespeichert ist).
//!
//! ```text
//!   .chordwright/join.json
//!     { code, requests: [{ id, name, roles, secret, createdAt, consentAt,
//!                          status, member, token }] }
//! ```
//!
//! Der Code ist nur ein Einladungscode, kein Zugang: er öffnet nichts außer
//! dem Antrag. Falsche Codes kosten Zeit (wie bei der Kopplung, pairing.rs),
//! offene Anfragen sind begrenzt und verfallen nach sieben Tagen.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ring::digest;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::util::{hex, now_ms, pretty, write_atomic};
use crate::{Member, ROLES};

const FILE: &str = ".chordwright/join.json";
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// So lange bleibt eine Anfrage liegen, ohne dass jemand sie ansieht.
const EXPIRES_MS: i64 = 7 * DAY_MS;
/// Offene Anfragen auf einmal: mehr ist jemand, der in einer Schleife schickt.
const MAX_OPEN: usize = 30;
const TRIES: u32 = 5;
const LOCKED_FOR: Duration = Duration::from_secs(30);
const ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Pending,
    Approved,
    Rejected,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Request {
    pub id: String,
    pub name: String,
    pub roles: Vec<String>,
    /// SHA-256 des Geheimnisses, das nur das fragende Gerät kennt.
    pub secret: String,
    pub created_at: i64,
    /// Wann der Datenschutzhinweis bestätigt wurde.
    pub consent_at: i64,
    #[serde(default)]
    pub status: Status,
    /// Die id des Zugangs, wenn freigegeben.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member: Option<String>,
    /// Sein Token, bis das Gerät ihn abgeholt hat; dann weg.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

#[derive(Serialize, Deserialize, Default)]
struct State {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    code: Option<String>,
    #[serde(default)]
    requests: Vec<Request>,
}

pub enum Submitted {
    Ok {
        id: String,
        secret: String,
    },
    /// Falscher Code.
    Wrong,
    /// Zu viele falsche Codes; so lange noch warten.
    Locked(Duration),
    /// Aus: es gibt keinen Code.
    Off,
    Refused(&'static str),
}

pub enum Polled {
    Unknown,
    Pending,
    Rejected,
    Approved { token: Option<String> },
}

pub struct Join {
    file: PathBuf,
    state: Mutex<State>,
    wrong: Mutex<(u32, Option<Instant>)>,
}

fn random(n: usize, alphabet: &[u8]) -> String {
    let mut bytes = vec![0u8; n];
    SystemRandom::new()
        .fill(&mut bytes)
        .expect("system randomness");
    bytes
        .iter()
        .map(|b| alphabet[*b as usize % alphabet.len()] as char)
        .collect()
}

fn hash(secret: &str) -> String {
    hex(digest::digest(&digest::SHA256, secret.as_bytes()).as_ref())
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |x, (p, q)| x | (p ^ q)) == 0
}

/// Ein Name, wie er in der Liste steht: eine Zeile, nicht zu lang.
pub fn clean_name(name: &str) -> Option<String> {
    let name: String = name
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(60)
        .collect();
    (!name.is_empty()).then_some(name)
}

/// Nur Buchstaben aus `ROLES`, jeder einmal, in deren Reihenfolge.
pub fn clean_roles(roles: &[String]) -> Vec<String> {
    ROLES
        .iter()
        .map(|(l, _)| l.to_string())
        .filter(|l| roles.contains(l))
        .collect()
}

impl Join {
    pub fn new(root: &Path) -> Join {
        let file = root.join(FILE);
        let state = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        Join {
            file,
            state: Mutex::new(state),
            wrong: Mutex::new((0, None)),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save(&self, state: &State) {
        if let Some(dir) = self.file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let text = pretty(&serde_json::to_value(state).unwrap_or(Value::Null));
        if let Err(e) = write_atomic(&self.file, text.as_bytes()) {
            crate::shout!("join.json: {e}");
        }
    }

    /// Verfallene Anfragen weg; ein nie abgeholter Token wird vergessen.
    fn tidy(state: &mut State, now: i64) {
        state.requests.retain(|r| {
            r.status == Status::Rejected && now - r.created_at < DAY_MS
                || r.status != Status::Rejected && now - r.created_at < EXPIRES_MS
        });
        for r in &mut state.requests {
            if r.status == Status::Approved && now - r.created_at >= 2 * DAY_MS {
                r.token = None;
            }
        }
    }

    pub fn code(&self) -> Option<String> {
        self.lock().code.clone()
    }

    /// An- oder ausschalten; `rotate` gibt einen neuen Code (der alte gilt nicht mehr).
    pub fn set(&self, enabled: bool, rotate: bool) -> Option<String> {
        let mut state = self.lock();
        if !enabled {
            state.code = None;
        } else if rotate || state.code.is_none() {
            state.code = Some(random(10, ALPHABET));
        }
        self.save(&state);
        state.code.clone()
    }

    pub fn submit(&self, code: &str, name: &str, roles: &[String], consent: bool) -> Submitted {
        let now = now_ms();
        {
            let mut wrong = self.wrong.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(since) = wrong.1 {
                let waited = since.elapsed();
                if waited < LOCKED_FOR {
                    return Submitted::Locked(LOCKED_FOR - waited);
                }
                *wrong = (0, None);
            }
        }
        let mut state = self.lock();
        let Some(want) = state.code.clone() else {
            return Submitted::Off;
        };
        let given: String = code
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_lowercase();
        if !same(&given, &want) {
            let mut wrong = self.wrong.lock().unwrap_or_else(|e| e.into_inner());
            wrong.0 += 1;
            if wrong.0 >= TRIES {
                wrong.1 = Some(Instant::now());
            }
            return Submitted::Wrong;
        }
        *self.wrong.lock().unwrap_or_else(|e| e.into_inner()) = (0, None);
        if !consent {
            return Submitted::Refused("Bitte den Datenschutzhinweis bestätigen.");
        }
        let Some(name) = clean_name(name) else {
            return Submitted::Refused("Ohne Namen geht es nicht.");
        };
        Self::tidy(&mut state, now);
        if state
            .requests
            .iter()
            .filter(|r| r.status == Status::Pending)
            .count()
            >= MAX_OPEN
        {
            return Submitted::Refused(
                "Es warten schon viele Anfragen. Bitte die Leitung ansprechen.",
            );
        }
        let id = random(12, b"abcdefghjkmnpqrstuvwxyz23456789");
        let secret = random(32, ALPHABET);
        state.requests.push(Request {
            id: id.clone(),
            name,
            roles: clean_roles(roles),
            secret: hash(&secret),
            created_at: now,
            consent_at: now,
            status: Status::Pending,
            member: None,
            token: None,
        });
        self.save(&state);
        Submitted::Ok { id, secret }
    }

    /// Der Stand einer Anfrage, für das Gerät, das gefragt hat. Den Token
    /// gibt es dabei genau einmal.
    pub fn poll(&self, id: &str, secret: &str) -> Polled {
        let mut state = self.lock();
        Self::tidy(&mut state, now_ms());
        let Some(r) = state
            .requests
            .iter_mut()
            .find(|r| r.id == id && same(&r.secret, &hash(secret)))
        else {
            return Polled::Unknown;
        };
        let out = match r.status {
            Status::Pending => Polled::Pending,
            Status::Rejected => Polled::Rejected,
            Status::Approved => Polled::Approved {
                token: r.token.take(),
            },
        };
        if matches!(out, Polled::Approved { token: Some(_) }) {
            self.save(&state);
        }
        out
    }

    /// Alle offenen und die jüngst entschiedenen, für die Leitung.
    pub fn list(&self) -> Vec<Value> {
        let mut state = self.lock();
        Self::tidy(&mut state, now_ms());
        let mut out: Vec<Value> = state
            .requests
            .iter()
            .map(|r| {
                json!({ "id": r.id, "name": r.name, "roles": r.roles, "status": r.status,
                        "createdAt": r.created_at, "consentAt": r.consent_at })
            })
            .collect();
        out.reverse();
        out
    }

    pub fn get(&self, id: &str) -> Option<Request> {
        self.lock().requests.iter().find(|r| r.id == id).cloned()
    }

    pub fn approve(&self, id: &str, member: &Member) {
        let mut state = self.lock();
        if let Some(r) = state.requests.iter_mut().find(|r| r.id == id) {
            r.status = Status::Approved;
            r.member = Some(member.id.clone());
            r.token = Some(member.token.clone());
        }
        self.save(&state);
    }

    /// Ablehnen: der Name und die Rollen sind sofort weg.
    pub fn reject(&self, id: &str) -> bool {
        let mut state = self.lock();
        let Some(r) = state.requests.iter_mut().find(|r| r.id == id) else {
            return false;
        };
        r.status = Status::Rejected;
        r.name = String::new();
        r.roles.clear();
        self.save(&state);
        true
    }

    /// Eine entschiedene Anfrage aus der Liste nehmen.
    pub fn dismiss(&self, id: &str) {
        let mut state = self.lock();
        state
            .requests
            .retain(|r| !(r.id == id && r.status != Status::Pending));
        self.save(&state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);

    impl Dir {
        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn join() -> (Dir, Join) {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = Dir(std::env::temp_dir().join(format!("cw-join-{}-{n}", std::process::id())));
        let j = Join::new(dir.path());
        (dir, j)
    }

    fn member() -> Member {
        Member {
            id: "lea".into(),
            name: "Lea".into(),
            token: "tok".into(),
            roles: vec![],
            until: None,
            can: crate::Can::Read,
            plays: true,
            ai: None,
            arrangements: vec![],
            groups: vec![],
            people: Default::default(),
        }
    }

    #[test]
    fn off_until_switched_on() {
        let (_d, j) = join();
        assert!(matches!(j.submit("x", "Lea", &[], true), Submitted::Off));
        let code = j.set(true, false).unwrap();
        assert_eq!(code.len(), 10);
        assert_eq!(j.set(true, false).unwrap(), code);
        assert_ne!(j.set(true, true).unwrap(), code);
        assert!(j.set(false, false).is_none());
    }

    #[test]
    fn needs_the_code_and_the_consent() {
        let (_d, j) = join();
        let code = j.set(true, false).unwrap();
        assert!(matches!(
            j.submit("nope", "Lea", &[], true),
            Submitted::Wrong
        ));
        assert!(matches!(
            j.submit(&code, "Lea", &[], false),
            Submitted::Refused(_)
        ));
        assert!(matches!(
            j.submit(&code, "  ", &[], true),
            Submitted::Refused(_)
        ));
        assert!(matches!(
            j.submit(&code.to_uppercase(), "Lea", &["S".into(), "X".into()], true),
            Submitted::Ok { .. }
        ));
    }

    #[test]
    fn wrong_codes_shut_the_door() {
        let (_d, j) = join();
        let code = j.set(true, false).unwrap();
        for _ in 0..TRIES {
            assert!(matches!(
                j.submit("nope", "Lea", &[], true),
                Submitted::Wrong
            ));
        }
        assert!(matches!(
            j.submit(&code, "Lea", &[], true),
            Submitted::Locked(_)
        ));
    }

    #[test]
    fn the_token_goes_out_once_and_only_to_the_asker() {
        let (dir, j) = join();
        let code = j.set(true, false).unwrap();
        let Submitted::Ok { id, secret } = j.submit(&code, "Lea", &["S".into()], true) else {
            panic!("submitted");
        };
        assert!(matches!(j.poll(&id, "wrong"), Polled::Unknown));
        assert!(matches!(j.poll(&id, &secret), Polled::Pending));
        j.approve(&id, &member());
        assert!(matches!(j.poll(&id, "wrong"), Polled::Unknown));
        match j.poll(&id, &secret) {
            Polled::Approved { token } => assert_eq!(token.as_deref(), Some("tok")),
            _ => panic!("approved"),
        }
        match j.poll(&id, &secret) {
            Polled::Approved { token } => assert_eq!(token, None),
            _ => panic!("approved"),
        }
        // Das Geheimnis steht nur als Hash auf der Platte.
        let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert!(!text.contains(&secret) && !text.contains("tok\""));
        assert!(Join::new(dir.path()).get(&id).is_some());
    }

    #[test]
    fn rejecting_forgets_the_name() {
        let (_d, j) = join();
        let code = j.set(true, false).unwrap();
        let Submitted::Ok { id, secret } = j.submit(&code, "Lea", &[], true) else {
            panic!("submitted");
        };
        assert!(j.reject(&id));
        assert!(matches!(j.poll(&id, &secret), Polled::Rejected));
        assert_eq!(j.get(&id).unwrap().name, "");
    }
}
