//! Weitere Bibliotheken des Add-ons, neben der aus „Konfiguration“: angelegt,
//! umbenannt und entfernt in der Web-UI (panel.rs), gemerkt in
//! /data/instances.json. Jede liegt in einem eigenen Ordner in share
//! (`<ordner>-<id>`), hat einen eigenen Token und ist unter
//! `https://…:4174/i/<id>` zu erreichen — für die App ein Server wie jeder
//! andere.
//!
//! Jede Bibliothek, auch die Hauptbibliothek, hat außerdem ihre Musiker
//! (`Member` im Server): Name, Rollen und ein eigener Token, befristet oder
//! bis auf Widerruf. Er liest, spielt auf der Bühne mit und schreibt nur die
//! eigenen Antworten, wann er kann. Die Liste steht mit in
//! /data/instances.json und gilt nach einem Neustart weiter.
//!
//! Auch der Schlüssel für die KI im Ablaufplaner steht je Bibliothek hier
//! (`Assistant` im Server), samt Tageslimit; er geht nie an die App und nie
//! in eine Sicherung.
//!
//! Ebenso die verbundenen Dienste (`services`, z. B. ChurchTools): Adresse
//! und Login-Token, und bei jedem Musiker, welche Person er dort ist.
//!
//! Entfernen nimmt sie nur aus dem Dienst; der Ordner bleibt. Wer später eine
//! mit demselben Namen anlegt, bekommt ihn samt Songs zurück.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chordwright_server::services::{kind, KINDS};
use chordwright_server::{
    is_instance_id, looks_like_assistant_key, Assistant, Can, Hub, Library, Member, ROLES,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Entry {
    pub id: String,
    pub name: String,
    /// Unterordner in share.
    pub folder: String,
    pub token: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<Member>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assistant: Option<Assistant>,
    /// Die Einstellungen der verbundenen Dienste je Kennung (`services`),
    /// z. B. `"churchtools": { url, token }` — neben den übrigen Feldern.
    #[serde(flatten)]
    pub services: Services,
    /// Selbst angelegt, mit einem Einladungscode (signup.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hosted: Option<Hosted>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Hosted {
    /// Wen der Betreiber anschreibt.
    pub email: String,
    pub created_at: i64,
    /// Welchen Stand der Bedingungen die Leitung bestätigt hat.
    pub terms: String,
    pub quota_mb: u64,
    #[serde(default)]
    pub blocked: bool,
}

#[derive(Serialize, Deserialize, Default)]
struct File {
    instances: Vec<Entry>,
    /// Die Musiker der Hauptbibliothek.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    members: Vec<Member>,
    /// Die KI der Hauptbibliothek.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    assistant: Option<Assistant>,
    /// Die Dienste der Hauptbibliothek.
    #[serde(flatten)]
    services: Services,
}

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

pub struct Registry {
    file: PathBuf,
    share: PathBuf,
    /// Der Ordner der Hauptbibliothek; die weiteren heißen `<base>-<id>`.
    base: String,
    backup_every: f64,
    backup_keep: usize,
    hub: Hub,
    list: Mutex<Vec<Entry>>,
    /// Immer nach `list` sperren, nie umgekehrt.
    main_members: Mutex<Vec<Member>>,
    /// Ebenso.
    main_assistant: Mutex<Option<Assistant>>,
    /// Ebenso.
    main_services: Mutex<Services>,
}

/// Je Dienst seine Einstellungen; unbekannte Schlüssel bleiben stehen.
pub type Services = BTreeMap<String, Value>;

/// Schaltet ein, wozu ein Modul gespeicherte Einstellungen hat.
fn serve_services(hub: &Hub, lib: Option<&str>, saved: &Services) {
    for kind in KINDS {
        hub.set_service(lib, kind.id, saved.get(kind.id).and_then(kind.load));
    }
}

/// Aus einem Namen eine id: klein, Umlaute ausgeschrieben, alles andere `-`.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().to_lowercase().chars() {
        match c {
            'a'..='z' | '0'..='9' => out.push(c),
            'ä' => out.push_str("ae"),
            'ö' => out.push_str("oe"),
            'ü' => out.push_str("ue"),
            'ß' => out.push_str("ss"),
            _ if !out.ends_with('-') && !out.is_empty() => out.push('-'),
            _ => {}
        }
    }
    let mut out: String = out.chars().take(32).collect();
    while out.ends_with('-') {
        out.pop();
    }
    out
}

pub fn new_token() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes)
        .map_err(|e| e.to_string())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn until(days: u32, now: i64) -> Option<i64> {
    (days > 0).then(|| now + i64::from(days) * DAY_MS)
}

/// Nur Buchstaben aus `ROLES`, jeder einmal, in deren Reihenfolge.
fn clean_roles(roles: &[String]) -> Vec<String> {
    ROLES
        .iter()
        .map(|(l, _)| l.to_string())
        .filter(|l| roles.contains(l))
        .collect()
}

fn find_member<'a>(members: &'a mut [Member], id: &str) -> Result<&'a mut Member, String> {
    members
        .iter_mut()
        .find(|m| m.id == id)
        .ok_or_else(|| "Diesen Musiker gibt es nicht.".to_string())
}

/// Ein Name, wie er in der Liste steht: eine Zeile, nicht zu lang.
fn clean_name(name: &str) -> Option<String> {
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

/// Gruppennamen, sortiert und jeder einmal, in der Schreibweise aus `known`.
fn clean_groups(groups: &[String], known: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in groups.iter().filter_map(|g| clean_name(g)) {
        let same = |o: &&String| o.to_lowercase() == name.to_lowercase();
        if out.iter().any(|o| same(&o)) {
            continue;
        }
        let name = known.iter().find(same).cloned().unwrap_or(name);
        out.push(name);
    }
    out.sort_by_key(|g| g.to_lowercase());
    out
}

impl Registry {
    /// Liest /data/instances.json und nimmt jede darin in den Dienst. Eine,
    /// die nicht startet, steht im Log und bleibt in der Liste.
    pub fn open(
        data: &Path,
        share: &Path,
        base: &str,
        backup_every: f64,
        backup_keep: usize,
        hub: Hub,
    ) -> Registry {
        let file = data.join("instances.json");
        let saved = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| serde_json::from_str::<File>(&t).ok())
            .unwrap_or_default();
        hub.set_members(None, saved.members.clone());
        hub.set_assistant(None, saved.assistant.clone());
        serve_services(&hub, None, &saved.services);
        let list = saved
            .instances
            .into_iter()
            .filter(|e| is_instance_id(&e.id) && !e.token.is_empty())
            .collect::<Vec<_>>();
        let registry = Registry {
            file,
            share: share.to_path_buf(),
            base: base.to_string(),
            backup_every,
            backup_keep,
            hub,
            list: Mutex::new(Vec::new()),
            main_members: Mutex::new(saved.members),
            main_assistant: Mutex::new(saved.assistant),
            main_services: Mutex::new(saved.services),
        };
        for entry in &list {
            if let Err(e) = registry.serve(entry) {
                chordwright_server::shout!("Bibliothek {}: {e}", entry.name);
            }
        }
        *registry.lock() = list;
        registry
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Entry>> {
        self.list.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn serve(&self, entry: &Entry) -> Result<(), String> {
        if entry.hosted.as_ref().is_some_and(|h| h.blocked) {
            return Ok(());
        }
        self.hub.add(
            &entry.id,
            Library {
                dir: self.dir_of(entry),
                token: entry.token.clone(),
                backup_every: self.backup_every,
                backup_keep: self.backup_keep,
            },
        )?;
        if let Some(h) = &entry.hosted {
            self.hub.set_quota(&entry.id, h.quota_mb << 20);
        }
        self.hub.set_members(Some(&entry.id), entry.members.clone());
        self.hub
            .set_assistant(Some(&entry.id), entry.assistant.clone());
        serve_services(&self.hub, Some(&entry.id), &entry.services);
        Ok(())
    }

    pub fn dir_of(&self, entry: &Entry) -> PathBuf {
        self.share.join(&entry.folder)
    }

    fn save(&self, list: &[Entry]) -> Result<(), String> {
        let members = self.main_members().clone();
        let assistant = self.main_assistant().clone();
        let services = self.main_services().clone();
        let text = serde_json::to_string_pretty(&File {
            instances: list.to_vec(),
            members,
            assistant,
            services,
        })
        .map_err(|e| e.to_string())?;
        let tmp = self.file.with_extension("json.tmp");
        let fail = |e: std::io::Error| format!("{}: {e}", self.file.display());
        crate::addon::write_private(&tmp, &format!("{text}\n")).map_err(fail)?;
        std::fs::rename(&tmp, &self.file).map_err(fail)
    }

    pub fn list(&self) -> Vec<Entry> {
        self.lock().clone()
    }

    /// Legt eine an und nimmt sie gleich in den Dienst. Die id kommt aus dem
    /// Namen; gibt es sie schon, mit `-2`, `-3` dahinter.
    pub fn create(&self, name: &str) -> Result<Entry, String> {
        let name = clean_name(name).ok_or("Ohne Namen geht es nicht.")?;
        let mut list = self.lock();
        let stem = match slug(&name) {
            s if s.is_empty() => "bibliothek".to_string(),
            s => s,
        };
        let mut id = stem.clone();
        let mut n = 2;
        while list.iter().any(|e| e.id == id) {
            let suffix = format!("-{n}");
            id = format!("{}{suffix}", &stem[..stem.len().min(32 - suffix.len())]);
            n += 1;
        }
        let entry = Entry {
            folder: format!("{}-{id}", self.base),
            id,
            name,
            token: new_token()?,
            members: Vec::new(),
            assistant: None,
            services: Services::new(),
            hosted: None,
        };
        self.serve(&entry)?;
        list.push(entry.clone());
        if let Err(e) = self.save(&list) {
            list.pop();
            self.hub.remove(&entry.id);
            return Err(e);
        }
        chordwright_server::say!(
            "Bibliothek „{}“ angelegt: {} unter /i/{}",
            entry.name,
            self.dir_of(&entry).display(),
            entry.id
        );
        Ok(entry)
    }

    /// Eine selbst angelegte Bibliothek. Anders als `create` übernimmt sie nie
    /// einen Ordner, den es schon gibt: Sonst bekäme ein Fremder mit demselben
    /// Namen die Songs einer früheren.
    pub fn create_hosted(
        &self,
        name: &str,
        email: &str,
        quota_mb: u64,
        now: i64,
    ) -> Result<Entry, String> {
        let name = clean_name(name).ok_or("Ohne Namen geht es nicht.")?;
        let mut list = self.lock();
        let stem = match slug(&name) {
            s if s.is_empty() => "bibliothek".to_string(),
            s => s,
        };
        let mut id = stem.clone();
        let mut n = 2;
        while list.iter().any(|e| e.id == id)
            || self.share.join(format!("{}-{id}", self.base)).exists()
        {
            let suffix = format!("-{n}");
            id = format!("{}{suffix}", &stem[..stem.len().min(32 - suffix.len())]);
            n += 1;
        }
        let entry = Entry {
            folder: format!("{}-{id}", self.base),
            id,
            name,
            token: new_token()?,
            members: Vec::new(),
            assistant: None,
            services: Services::new(),
            hosted: Some(Hosted {
                email: email.to_string(),
                created_at: now,
                terms: chordwright_server::TERMS_VERSION.to_string(),
                quota_mb,
                blocked: false,
            }),
        };
        self.serve(&entry)?;
        list.push(entry.clone());
        if let Err(e) = self.save(&list) {
            list.pop();
            self.hub.remove(&entry.id);
            return Err(e);
        }
        chordwright_server::say!(
            "Bibliothek „{}“ selbst angelegt unter /i/{}",
            entry.name,
            entry.id
        );
        Ok(entry)
    }

    /// Sperren (nicht mehr erreichbar) oder wieder freigeben.
    pub fn set_blocked(&self, id: &str, blocked: bool) -> Result<(), String> {
        let mut list = self.lock();
        let at = list
            .iter()
            .position(|e| e.id == id)
            .ok_or("Diese Bibliothek gibt es nicht.")?;
        let old = list[at].clone();
        let hosted = list[at]
            .hosted
            .as_mut()
            .ok_or("Sperren geht nur bei selbst angelegten Bibliotheken.")?;
        hosted.blocked = blocked;
        if let Err(e) = self.save(&list) {
            list[at] = old;
            return Err(e);
        }
        self.hub.remove(id);
        self.serve(&list[at])
    }

    /// Löscht eine selbst angelegte Bibliothek samt ihrem Ordner.
    pub fn delete_hosted(&self, id: &str) -> Result<(), String> {
        if !self.list().iter().any(|e| e.id == id && e.hosted.is_some()) {
            return Err("Löschen geht nur bei selbst angelegten Bibliotheken.".into());
        }
        let entry = self.remove(id)?;
        std::fs::remove_dir_all(self.dir_of(&entry))
            .map_err(|e| format!("{}: {e}", self.dir_of(&entry).display()))
    }

    pub fn rename(&self, id: &str, name: &str) -> Result<(), String> {
        let name = clean_name(name).ok_or("Ohne Namen geht es nicht.")?;
        let mut list = self.lock();
        let entry = list
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or("Diese Bibliothek gibt es nicht.")?;
        entry.name = name;
        self.save(&list)
    }

    /// Ein neuer Token: Geräte mit dem alten kommen nicht mehr hinein.
    pub fn new_token(&self, id: &str) -> Result<(), String> {
        let mut list = self.lock();
        let entry = list
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or("Diese Bibliothek gibt es nicht.")?;
        let old = entry.token.clone();
        entry.token = new_token()?;
        let entry = entry.clone();
        self.hub.remove(id);
        self.serve(&entry)?;
        if let Err(e) = self.save(&list) {
            // Zurück zum alten, der noch in der Datei steht.
            if let Some(e) = list.iter_mut().find(|e| e.id == id) {
                e.token = old;
                let back = e.clone();
                self.hub.remove(id);
                let _ = self.serve(&back);
            }
            return Err(e);
        }
        chordwright_server::say!("Bibliothek „{}“: neuer Token", entry.name);
        Ok(())
    }

    fn main_members(&self) -> std::sync::MutexGuard<'_, Vec<Member>> {
        self.main_members.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Die Musiker einer Bibliothek; `lib` leer: die der Hauptbibliothek.
    pub fn members(&self, lib: &str) -> Vec<Member> {
        if lib.is_empty() {
            return self.main_members().clone();
        }
        let list = self.lock();
        list.iter()
            .find(|e| e.id == lib)
            .map(|e| e.members.clone())
            .unwrap_or_default()
    }

    /// Nimmt einen Musiker auf, mit eigenem Token, für `days` Tage ab jetzt
    /// (0: bis auf Widerruf). Die id kommt aus dem Namen.
    #[allow(clippy::too_many_arguments)]
    pub fn add_member(
        &self,
        lib: &str,
        name: &str,
        roles: &[String],
        can: Can,
        plays: bool,
        days: u32,
        now: i64,
    ) -> Result<Member, String> {
        let name = clean_name(name).ok_or("Ohne Namen geht es nicht.")?;
        let token = new_token()?;
        let roles = clean_roles(roles);
        // Die Leitung zählt als erster der fünf.
        let max = self
            .list()
            .iter()
            .any(|e| e.id == lib && e.hosted.is_some())
            .then_some(chordwright_server::MAX_ACCOUNTS - 1);
        self.change_members(lib, |members| {
            if max.is_some_and(|max| members.len() >= max) {
                return Err(format!(
                    "Diese Bibliothek hat höchstens {} Zugänge, die Leitung mitgezählt.",
                    chordwright_server::MAX_ACCOUNTS
                ));
            }
            let stem = match slug(&name) {
                s if s.is_empty() => "musiker".to_string(),
                s => s,
            };
            let mut id = stem.clone();
            let mut n = 2;
            while members.iter().any(|m| m.id == id) {
                let suffix = format!("-{n}");
                id = format!("{}{suffix}", &stem[..stem.len().min(32 - suffix.len())]);
                n += 1;
            }
            let member = Member {
                id,
                name,
                token,
                roles,
                until: until(days, now),
                can,
                plays,
                ai: None,
                arrangements: Vec::new(),
                groups: vec![],
                people: Default::default(),
            };
            members.push(member.clone());
            Ok(member)
        })
    }

    /// Name und Rollen; Token und Frist bleiben.
    #[allow(clippy::too_many_arguments)]
    pub fn edit_member(
        &self,
        lib: &str,
        id: &str,
        name: &str,
        roles: &[String],
        can: Can,
        plays: bool,
        ai: Option<u32>,
    ) -> Result<(), String> {
        let name = clean_name(name).ok_or("Ohne Namen geht es nicht.")?;
        let roles = clean_roles(roles);
        self.change_members(lib, |members| {
            let m = find_member(members, id)?;
            m.name = name;
            m.roles = roles;
            m.can = can;
            m.plays = plays;
            m.ai = ai;
            Ok(())
        })
    }

    /// Welche Standardabläufe er ändern darf, auch ohne „Songs bearbeiten“:
    /// `<Song>/<Ablauf>` oder `<Song>/*`. Leer: keinen.
    pub fn set_member_arrangements(
        &self,
        lib: &str,
        id: &str,
        arrangements: &[String],
    ) -> Result<(), String> {
        let mut list: Vec<String> = arrangements
            .iter()
            .map(|a| a.trim().to_string())
            .filter(|a| {
                a.split_once('/')
                    .is_some_and(|(s, x)| !s.is_empty() && !x.is_empty() && !x.contains('/'))
            })
            .collect();
        list.sort();
        list.dedup();
        self.change_members(lib, |members| {
            find_member(members, id)?.arrangements = list;
            Ok(())
        })
    }

    /// In welchen Gruppen er ist. Eine Gruppe entsteht mit dem ersten, der sie
    /// bekommt, und geht mit dem letzten; schreibt sich eine nur in Groß und
    /// Klein anders, gilt die Schreibweise, die es schon gibt.
    pub fn set_member_groups(&self, lib: &str, id: &str, groups: &[String]) -> Result<(), String> {
        self.change_members(lib, |members| {
            let known: Vec<String> = members
                .iter()
                .filter(|m| m.id != id)
                .flat_map(|m| m.groups.clone())
                .collect();
            find_member(members, id)?.groups = clean_groups(groups, &known);
            Ok(())
        })
    }

    /// Ein neues Ende, ab jetzt; der Token bleibt, verbundene Geräte bleiben verbunden.
    pub fn extend_member(&self, lib: &str, id: &str, days: u32, now: i64) -> Result<(), String> {
        self.change_members(lib, |members| {
            find_member(members, id)?.until = until(days, now);
            Ok(())
        })
    }

    /// Nimmt ihn von der Liste: sein Token gilt nicht mehr. Seine Antworten
    /// bleiben im Ordner (`user/availability.<id>.json`).
    pub fn remove_member(&self, lib: &str, id: &str) -> Result<(), String> {
        self.change_members(lib, |members| {
            let at = members
                .iter()
                .position(|m| m.id == id)
                .ok_or("Diesen Musiker gibt es nicht.")?;
            members.remove(at);
            Ok(())
        })
    }

    /// Ändert die Musiker einer Bibliothek, schreibt die Datei und gibt sie
    /// dem Server; scheitert das Schreiben, bleibt alles, wie es war.
    fn change_members<T>(
        &self,
        lib: &str,
        change: impl FnOnce(&mut Vec<Member>) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut list = self.lock();
        let old = if lib.is_empty() {
            self.main_members().clone()
        } else {
            list.iter()
                .find(|e| e.id == lib)
                .ok_or("Diese Bibliothek gibt es nicht.")?
                .members
                .clone()
        };
        let mut members = old.clone();
        let out = change(&mut members)?;
        let put = |list: &mut Vec<Entry>, members: Vec<Member>| {
            if lib.is_empty() {
                *self.main_members() = members;
            } else if let Some(e) = list.iter_mut().find(|e| e.id == lib) {
                e.members = members;
            }
        };
        put(&mut list, members.clone());
        if let Err(e) = self.save(&list) {
            put(&mut list, old);
            return Err(e);
        }
        self.hub
            .set_members((!lib.is_empty()).then_some(lib), members);
        Ok(out)
    }

    fn main_assistant(&self) -> std::sync::MutexGuard<'_, Option<Assistant>> {
        self.main_assistant
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    /// Die KI einer Bibliothek; `lib` leer: die der Hauptbibliothek.
    pub fn assistant(&self, lib: &str) -> Option<Assistant> {
        if lib.is_empty() {
            return self.main_assistant().clone();
        }
        let list = self.lock();
        list.iter()
            .find(|e| e.id == lib)
            .and_then(|e| e.assistant.clone())
    }

    /// Ein neuer Schlüssel; die Limits bleiben, wie sie waren.
    pub fn set_assistant_key(&self, lib: &str, key: &str) -> Result<(), String> {
        let key = key.trim();
        if !looks_like_assistant_key(key) {
            return Err("Das sieht nicht nach einem Anthropic-Schlüssel aus (sk-ant-…).".into());
        }
        self.change_assistant(lib, |a| {
            *a = Some(match a.take() {
                Some(old) => Assistant {
                    key: key.to_string(),
                    ..old
                },
                None => Assistant {
                    key: key.to_string(),
                    daily: 2,
                    owner_daily: None,
                    endpoint: None,
                },
            });
            Ok(())
        })
    }

    /// Wie oft am Tag: je Musiker (ohne eigenes Limit) und für dich (None: ohne Grenze).
    pub fn set_assistant_limits(
        &self,
        lib: &str,
        daily: u32,
        owner_daily: Option<u32>,
    ) -> Result<(), String> {
        self.change_assistant(lib, |a| {
            let a = a.as_mut().ok_or("Erst einen Schlüssel eintragen.")?;
            a.daily = daily;
            a.owner_daily = owner_daily;
            Ok(())
        })
    }

    /// Schlüssel weg: die KI ist aus, bis wieder einer eingetragen ist.
    pub fn remove_assistant(&self, lib: &str) -> Result<(), String> {
        self.change_assistant(lib, |a| {
            *a = None;
            Ok(())
        })
    }

    /// Wie `change_members`, für die KI.
    fn change_assistant(
        &self,
        lib: &str,
        change: impl FnOnce(&mut Option<Assistant>) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut list = self.lock();
        let old = if lib.is_empty() {
            self.main_assistant().clone()
        } else {
            list.iter()
                .find(|e| e.id == lib)
                .ok_or("Diese Bibliothek gibt es nicht.")?
                .assistant
                .clone()
        };
        let mut assistant = old.clone();
        change(&mut assistant)?;
        let put = |list: &mut Vec<Entry>, a: Option<Assistant>| {
            if lib.is_empty() {
                *self.main_assistant() = a;
            } else if let Some(e) = list.iter_mut().find(|e| e.id == lib) {
                e.assistant = a;
            }
        };
        put(&mut list, assistant.clone());
        if let Err(e) = self.save(&list) {
            put(&mut list, old);
            return Err(e);
        }
        self.hub
            .set_assistant((!lib.is_empty()).then_some(lib), assistant);
        Ok(())
    }

    fn main_services(&self) -> std::sync::MutexGuard<'_, Services> {
        self.main_services.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Was von Dienst `service` in einer Bibliothek gespeichert ist; `lib`
    /// leer: die Hauptbibliothek.
    pub fn service(&self, lib: &str, service: &str) -> Option<Value> {
        if lib.is_empty() {
            return self.main_services().get(service).cloned();
        }
        let list = self.lock();
        list.iter()
            .find(|e| e.id == lib)
            .and_then(|e| e.services.get(service).cloned())
    }

    /// Die Einstellungen, wie sie sind (geprüft hat sie der Aufrufer); None: aus.
    pub fn set_service(
        &self,
        lib: &str,
        service: &str,
        settings: Option<Value>,
    ) -> Result<(), String> {
        let kind = kind(service).ok_or("Diesen Dienst gibt es nicht.")?;
        let mut list = self.lock();
        let old = if lib.is_empty() {
            self.main_services().get(service).cloned()
        } else {
            list.iter()
                .find(|e| e.id == lib)
                .ok_or("Diese Bibliothek gibt es nicht.")?
                .services
                .get(service)
                .cloned()
        };
        let put = |list: &mut Vec<Entry>, value: Option<Value>| {
            let change = |all: &mut Services| match value {
                Some(v) => {
                    all.insert(service.to_string(), v);
                }
                None => {
                    all.remove(service);
                }
            };
            if lib.is_empty() {
                change(&mut self.main_services());
            } else if let Some(e) = list.iter_mut().find(|e| e.id == lib) {
                change(&mut e.services);
            }
        };
        put(&mut list, settings.clone());
        if let Err(e) = self.save(&list) {
            put(&mut list, old);
            return Err(e);
        }
        self.hub.set_service(
            (!lib.is_empty()).then_some(lib),
            kind.id,
            settings.as_ref().and_then(kind.load),
        );
        Ok(())
    }

    /// Welche Person ein Musiker bei einem Dienst ist; None: keine.
    pub fn set_member_person(
        &self,
        lib: &str,
        id: &str,
        service: &str,
        person: Option<Value>,
    ) -> Result<(), String> {
        let name = kind(service).ok_or("Diesen Dienst gibt es nicht.")?.name;
        self.change_members(lib, |members| {
            if let Some(p) = &person {
                if let Some(other) = members
                    .iter()
                    .find(|m| m.id != id && m.people.get(service) == Some(p))
                {
                    return Err(format!("{} ist schon diese Person in {name}.", other.name));
                }
            }
            let people = &mut find_member(members, id)?.people;
            match person {
                Some(p) => people.insert(service.to_string(), p),
                None => people.remove(service),
            };
            Ok(())
        })
    }

    /// Nimmt sie aus dem Dienst; der Ordner bleibt.
    pub fn remove(&self, id: &str) -> Result<Entry, String> {
        let mut list = self.lock();
        let at = list
            .iter()
            .position(|e| e.id == id)
            .ok_or("Diese Bibliothek gibt es nicht.")?;
        let entry = list.remove(at);
        if let Err(e) = self.save(&list) {
            list.insert(at, entry);
            return Err(e);
        }
        self.hub.remove(id);
        chordwright_server::say!(
            "Bibliothek „{}“ entfernt; der Ordner {} bleibt.",
            entry.name,
            self.dir_of(&entry).display()
        );
        Ok(entry)
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// Für die Verwaltung auf `/admin` (manage.rs in der Bibliothek): dieselben
/// Dinge wie die Web-UI, als Schnittstelle.
impl chordwright_server::Directory for Registry {
    fn libraries(&self) -> Vec<serde_json::Value> {
        let line = |id: &str, name: &str, members: usize, hosted: Option<&Hosted>| {
            let stats = self.hub.stats(if id.is_empty() { None } else { Some(id) });
            serde_json::json!({
                "id": id,
                "name": name,
                "songs": stats.as_ref().map(|s| s.songs),
                "sets": stats.as_ref().map(|s| s.sets),
                "devices": stats.as_ref().map(|s| s.devices),
                "members": members,
                "hosted": hosted.map(|h| serde_json::json!({
                    "email": h.email, "createdAt": h.created_at, "blocked": h.blocked,
                })),
            })
        };
        let mut out = vec![line("", "Hauptbibliothek", self.members("").len(), None)];
        for e in self.list() {
            out.push(line(&e.id, &e.name, e.members.len(), e.hosted.as_ref()));
        }
        out
    }

    fn create_library(&self, name: &str) -> Result<serde_json::Value, String> {
        let e = self.create(name)?;
        Ok(serde_json::json!({ "id": e.id, "name": e.name }))
    }

    fn hosted_count(&self) -> usize {
        self.list().iter().filter(|e| e.hosted.is_some()).count()
    }

    fn is_hosted(&self, id: &str) -> bool {
        self.list().iter().any(|e| e.id == id && e.hosted.is_some())
    }

    fn create_hosted(
        &self,
        name: &str,
        email: &str,
        quota_mb: u64,
    ) -> Result<serde_json::Value, String> {
        let e = Registry::create_hosted(self, name, email, quota_mb, now())?;
        Ok(serde_json::json!({ "id": e.id, "name": e.name, "token": e.token }))
    }

    fn set_blocked(&self, id: &str, blocked: bool) -> Result<(), String> {
        Registry::set_blocked(self, id, blocked)
    }

    fn delete_hosted(&self, id: &str) -> Result<(), String> {
        Registry::delete_hosted(self, id)
    }

    fn rename_library(&self, id: &str, name: &str) -> Result<(), String> {
        self.rename(id, name)
    }

    fn new_library_token(&self, id: &str) -> Result<String, String> {
        Registry::new_token(self, id)?;
        self.library_token(id)
            .ok_or_else(|| "Diese Bibliothek gibt es nicht.".to_string())
    }

    fn remove_library(&self, id: &str) -> Result<(), String> {
        self.remove(id).map(|_| ())
    }

    fn library_token(&self, id: &str) -> Option<String> {
        self.list()
            .into_iter()
            .find(|e| e.id == id)
            .map(|e| e.token)
    }

    fn library_name(&self, id: &str) -> Option<String> {
        if id.is_empty() {
            return Some("Hauptbibliothek".into());
        }
        self.list().into_iter().find(|e| e.id == id).map(|e| e.name)
    }

    fn add_member(
        &self,
        lib: &str,
        name: &str,
        roles: &[String],
        can: Can,
        plays: bool,
        days: u32,
    ) -> Result<Member, String> {
        Registry::add_member(self, lib, name, roles, can, plays, days, now())
    }

    fn edit_member(
        &self,
        lib: &str,
        id: &str,
        name: &str,
        roles: &[String],
        can: Can,
        plays: bool,
        ai: Option<u32>,
    ) -> Result<(), String> {
        Registry::edit_member(self, lib, id, name, roles, can, plays, ai)
    }

    fn set_member_groups(&self, lib: &str, id: &str, groups: &[String]) -> Result<(), String> {
        Registry::set_member_groups(self, lib, id, groups)
    }

    fn remove_member(&self, lib: &str, id: &str) -> Result<(), String> {
        Registry::remove_member(self, lib, id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hosted_library_is_small_new_and_can_be_taken_away() {
        use chordwright_server::{Options, Server};
        let root = std::env::temp_dir().join(format!("cw-registry-hosted-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (data, share) = (root.join("data"), root.join("share"));
        std::fs::create_dir_all(&data).unwrap();
        // The folder of a library removed earlier: nobody gets it by its name.
        std::fs::create_dir_all(share.join("chordwright-chor")).unwrap();
        let server = Server::start(Options {
            dir: share.join("chordwright"),
            token: "owner".into(),
            port: 0,
            ..Options::default()
        })
        .unwrap();
        let registry = Registry::open(&data, &share, "chordwright", 0.0, 3, server.hub());
        let lib = registry.create_hosted("Chor", "a@b.de", 10, 0).unwrap();
        assert_eq!(lib.id, "chor-2");
        let add = |n: &str| registry.add_member(&lib.id, n, &[], Can::Read, true, 0, 0);
        for n in ["a", "b", "c", "d"] {
            add(n).unwrap();
        }
        assert!(add("e").is_err(), "the leader is the fifth");
        registry.set_blocked(&lib.id, true).unwrap();
        assert!(!server.hub().ids().contains(&lib.id));
        registry.set_blocked(&lib.id, false).unwrap();
        assert!(server.hub().ids().contains(&lib.id));
        let dir = registry.dir_of(&lib);
        registry.delete_hosted(&lib.id).unwrap();
        assert!(!dir.exists() && registry.list().is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn slugs() {
        assert_eq!(slug("  Die Großen Bläser! "), "die-grossen-blaeser");
        assert_eq!(slug("§§"), "");
        assert_eq!(slug(&"a".repeat(40)).len(), 32);
        assert!(is_instance_id(&slug("Chor 2026")));
    }

    #[test]
    fn musicians_keep_their_tokens_and_survive_a_restart() {
        use chordwright_server::{Options, Server};
        let root = std::env::temp_dir().join(format!("cw-registry-members-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (data, share) = (root.join("data"), root.join("share"));
        std::fs::create_dir_all(&data).unwrap();
        let start = || {
            Server::start(Options {
                dir: share.join("chordwright"),
                token: "owner".into(),
                port: 0,
                ..Options::default()
            })
            .unwrap()
        };
        let roles = |r: &[&str]| r.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let server = start();
        let registry = Registry::open(&data, &share, "chordwright", 0.0, 3, server.hub());
        let chor = registry.create("Chor").unwrap();

        let niko = registry
            .add_member(
                "",
                "Niko",
                &roles(&["S", "A", "X", "A"]),
                Can::Read,
                true,
                7,
                1_000,
            )
            .unwrap();
        assert_eq!(niko.id, "niko");
        assert_eq!(niko.roles, ["A", "S"], "known letters, once, in order");
        assert_eq!(niko.until, Some(1_000 + 7 * DAY_MS));
        let twin = registry
            .add_member("", "Niko", &[], Can::Read, true, 0, 1_000)
            .unwrap();
        assert_eq!(twin.id, "niko-2");
        assert_ne!(twin.token, niko.token);
        assert!(registry
            .add_member("nope", "Lea", &[], Can::Read, true, 1, 0)
            .is_err());
        assert!(registry
            .add_member("", "  ", &[], Can::Read, true, 1, 0)
            .is_err());

        registry.extend_member("", "niko", 30, 2_000).unwrap();
        registry
            .edit_member(
                "",
                "niko",
                "Niko K.",
                &roles(&["E"]),
                Can::Sets,
                true,
                Some(5),
            )
            .unwrap();
        let now = registry.members("");
        assert_eq!(now[0].token, niko.token, "extending keeps the token");
        assert_eq!(now[0].until, Some(2_000 + 30 * DAY_MS));
        assert_eq!(
            (now[0].name.as_str(), now[0].roles.clone()),
            ("Niko K.", roles(&["E"]))
        );
        assert_eq!(now[0].ai, Some(5));
        assert_eq!(server.hub().members(None), Some(now.clone()));

        // The assistant: a key that is none is refused; limits want a key first.
        assert!(registry
            .set_assistant_key(&chor.id, "kein-schluessel")
            .is_err());
        assert!(registry.set_assistant_limits(&chor.id, 3, None).is_err());
        registry
            .set_assistant_key(&chor.id, "sk-ant-api03-test-key-0001")
            .unwrap();
        registry
            .set_assistant_limits(&chor.id, 4, Some(10))
            .unwrap();
        registry
            .set_assistant_key(&chor.id, "sk-ant-api03-test-key-0002")
            .unwrap();
        let ai = registry.assistant(&chor.id).unwrap();
        assert_eq!(
            (ai.key.as_str(), ai.daily, ai.owner_daily),
            ("sk-ant-api03-test-key-0002", 4, Some(10)),
            "a new key keeps the limits"
        );
        assert_eq!(registry.assistant(""), None);

        let lea = registry
            .add_member(&chor.id, "Lea", &roles(&["P"]), Can::All, true, 0, 0)
            .unwrap();
        // A new library token leaves the musicians alone.
        registry.new_token(&chor.id).unwrap();
        assert_eq!(
            server.hub().members(Some(&chor.id)),
            Some(vec![lea.clone()])
        );

        drop(registry);
        drop(server);
        let server = start();
        let registry = Registry::open(&data, &share, "chordwright", 0.0, 3, server.hub());
        assert_eq!(server.hub().members(None), Some(now));
        assert_eq!(server.hub().members(Some(&chor.id)), Some(vec![lea]));
        assert_eq!(
            registry.assistant(&chor.id).map(|a| a.daily),
            Some(4),
            "the assistant survives a restart"
        );
        registry.remove_assistant(&chor.id).unwrap();
        assert_eq!(registry.assistant(&chor.id), None);

        registry.remove_member("", "niko").unwrap();
        assert!(registry.remove_member("", "niko").is_err());
        assert_eq!(registry.members("").len(), 1);
        assert_eq!(server.hub().members(None).unwrap()[0].id, "niko-2");
        drop(server);
        let _ = std::fs::remove_dir_all(&root);
    }
}
