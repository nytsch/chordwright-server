//! A connected service: where a library's dates, the people serving at them,
//! songs and agendas come from. The server and the app know only what is in
//! here; each service is a module that translates its own answers into it
//! (churchtools.rs is the first). A library turns a module on by giving it its
//! settings, and off by taking them away; without one there is no service.
//!
//! ```text
//!   GET  /api/services                          → { services: [{ id, name, can }] } (the same in /api/health)
//!   GET  /api/services/<id>                     → { id, name, can, url, account }: a connection check
//!   GET  /api/services/<id>/events?from=&to=&person=&page=&limit=
//!                                               → { events: [Event], more }
//!   GET  /api/services/<id>/events/<event>      → { event, agenda | null }
//!   GET  /api/services/<id>/mine?from=&to=      → { events, more }: the dates the caller serves at
//!   GET  /api/services/<id>/songs?q=&page=&limit= → { songs: [Song], more }
//!   GET  /api/services/<id>/songs/<song>        → { song }
//!   GET  /api/services/<id>/file?url=           → a file of a song, as it is
//!   POST /api/services/<id>/events/<event>/agenda { songs: [{ title }], write }
//!                                               → a set's songs into an agenda: a preview, with `write` for real
//! ```
//!
//! `can` says what a service offers: `events`, `people` (who serves; musicians
//! are linked to a person, `Member::person`), `songs`, `files`, `agenda`. A
//! route a service does not offer is 404 `unsupported`.
//!
//! Who may: the owner and whoever leads everything; a musician linked to a
//! person their own dates (`mine`), and every musician the files of a song, so
//! a block in a set opens on stage. Otherwise 403 `leaders only`. A service that
//! is not turned on answers 503 `service off`; when it says no, 502
//! `{ error: "upstream", reason: "token" | "failed" | "unreachable" }`.
//!
//! The older `/api/churchtools/…` routes stay for apps that know only those
//! (churchtools.rs, `legacy`).

use std::any::Any;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use bytes::Bytes;
use serde::Serialize;
use serde_json::{json, Value};

use crate::Member;

pub mod churchtools;

/// The path segment and the key of a module's settings: `[a-z0-9-]`.
pub type ServiceId = str;

pub const EVENTS: &str = "events";
pub const PEOPLE: &str = "people";
pub const SONGS: &str = "songs";
pub const FILES: &str = "files";
pub const AGENDA: &str = "agenda";

/// What went wrong, as `{ status, body }` for the app.
#[derive(Debug)]
pub struct Refusal {
    pub status: u16,
    pub body: Value,
}

pub fn refuse(status: u16, error: &str) -> Refusal {
    Refusal {
        status,
        body: json!({ "error": error }),
    }
}

fn unsupported<T>() -> Result<T, Refusal> {
    Err(refuse(404, "unsupported"))
}

/// A file, as the service sent it.
pub struct File {
    pub content_type: String,
    pub body: Bytes,
}

/// What the app gets.
pub enum Answer {
    Json(Value),
    File(File),
}

/// Someone serving at a date.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Duty {
    /// What the service calls it ("Schlagzeug"); empty when it does not say.
    pub service: String,
    /// The person's id at the service.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub person: Option<String>,
    /// The musician who is that person; filled in here, not by a module.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub member: Option<String>,
    pub accepted: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Event {
    pub id: String,
    pub name: String,
    /// ISO 8601, as the service has it.
    pub start: String,
    pub canceled: bool,
    pub duties: Vec<Duty>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgendaItem {
    pub id: String,
    /// `song`, `header` or `text`.
    pub kind: &'static str,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub song_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arrangement_id: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Agenda {
    pub id: String,
    pub name: String,
    pub locked: bool,
    pub items: Vec<AgendaItem>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SongFile {
    pub name: String,
    /// Where `file?url=` finds it.
    pub url: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Arrangement {
    pub id: String,
    pub name: String,
    #[serde(rename = "default")]
    pub is_default: bool,
    pub files: Vec<SongFile>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub arrangements: Vec<Arrangement>,
}

/// Which page of what; a module takes what it understands.
#[derive(Clone, Debug, Default)]
pub struct Query {
    /// `YYYY-MM-DD`.
    pub from: Option<String>,
    pub to: Option<String>,
    /// From 1.
    pub page: Option<u32>,
    pub limit: Option<u32>,
    /// A search in song titles.
    pub text: Option<String>,
}

pub struct Page<T> {
    pub list: Vec<T>,
    /// Whether another page follows.
    pub more: bool,
}

/// The song to put into an agenda.
pub struct AgendaSong {
    pub arrangement: String,
    pub title: String,
}

/// What `/api/health` says of a service that is turned on.
#[derive(Clone, Debug, Serialize)]
pub struct Info {
    pub id: &'static str,
    pub name: &'static str,
    pub can: &'static [&'static str],
}

pub type Reply<'a, T> = Pin<Box<dyn Future<Output = Result<T, Refusal>> + Send + 'a>>;

/// A service a library is connected to. A module offers only what `info().can`
/// names; the rest keeps the defaults.
pub trait Service: Any + Send + Sync {
    fn info(&self) -> Info;

    /// Its address, for the web UI and the app's connection check.
    fn address(&self) -> String;

    /// Whom the access belongs to, asked at the service.
    fn account(&self) -> Reply<'_, String> {
        Box::pin(async { unsupported() })
    }
    fn events<'a>(&'a self, _query: &'a Query) -> Reply<'a, Page<Event>> {
        Box::pin(async { unsupported() })
    }
    fn event<'a>(&'a self, _id: &'a str) -> Reply<'a, Event> {
        Box::pin(async { unsupported() })
    }
    /// None: the date has no agenda.
    fn agenda<'a>(&'a self, _event: &'a str) -> Reply<'a, Option<Agenda>> {
        Box::pin(async { unsupported() })
    }
    fn songs<'a>(&'a self, _query: &'a Query) -> Reply<'a, Page<Song>> {
        Box::pin(async { unsupported() })
    }
    fn song<'a>(&'a self, _id: &'a str) -> Reply<'a, Song> {
        Box::pin(async { unsupported() })
    }
    /// `any`: whoever leads; else only a file of a song.
    fn file<'a>(&'a self, _url: &'a str, _any: bool) -> Reply<'a, File> {
        Box::pin(async { unsupported() })
    }
    /// Adds a song after the item `after` (None: at the end); the new item's id.
    fn add_song<'a>(
        &'a self,
        _event: &'a str,
        _song: &'a AgendaSong,
        _after: Option<&'a str>,
    ) -> Reply<'a, Option<String>> {
        Box::pin(async { unsupported() })
    }
}

/// A module's settings field in the web UI.
pub struct Field {
    pub name: &'static str,
    pub label: &'static str,
    pub placeholder: &'static str,
    /// Not shown again once saved.
    pub secret: bool,
}

/// What is shown of a saved connection; never the secret itself.
pub struct Summary {
    pub address: String,
    pub account: Option<String>,
    pub masked: String,
}

/// `Kind::connect`.
pub type Connect = fn(&dyn Fn(&str) -> String, &tokio::runtime::Handle) -> Result<Value, String>;

/// A module as the web UI and the saved settings know it.
pub struct Kind {
    pub id: &'static str,
    pub name: &'static str,
    pub fields: &'static [Field],
    /// What connecting brings and where the settings come from (HTML).
    pub intro: &'static str,
    /// What the number or name of a person is (HTML); "" without `people`.
    pub person_hint: &'static str,
    /// Checks a person's id as typed; how it is saved.
    pub person: fn(&str) -> Result<Value, String>,
    /// From the web UI's fields, asking the service: the settings to save.
    /// Blocks; never from inside the server's runtime.
    pub connect: Connect,
    /// From saved settings.
    pub load: fn(&Value) -> Option<Arc<dyn Service>>,
    pub summary: fn(&Value) -> Option<Summary>,
}

/// Every module this server has.
pub const KINDS: &[&Kind] = &[&churchtools::KIND];

pub fn kind(id: &str) -> Option<&'static Kind> {
    KINDS.iter().copied().find(|k| k.id == id)
}

/// Longest id a path may name.
fn is_key(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && !s.contains("..")
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

pub(crate) fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            _ => c.is_ascii_digit(),
        })
}

/// `from`, `to`, `page`, `limit`, `q` from the app's query, checked.
pub(crate) fn query_of(param: &dyn Fn(&str) -> Option<String>) -> Result<Query, Refusal> {
    let date = |name: &str| match param(name) {
        Some(d) if !is_date(&d) => Err(refuse(400, "dates as YYYY-MM-DD")),
        d => Ok(d),
    };
    let number = |name: &str| match param(name) {
        Some(n) => n
            .parse::<u32>()
            .ok()
            .filter(|n| *n >= 1)
            .map(Some)
            .ok_or_else(|| refuse(400, "page and limit are numbers")),
        None => Ok(None),
    };
    let text = param("q")
        .map(|q| q.trim().to_string())
        .filter(|q| !q.is_empty());
    if text.as_ref().is_some_and(|q| q.len() > 200) {
        return Err(refuse(400, "query too long"));
    }
    Ok(Query {
        from: date("from")?,
        to: date("to")?,
        page: number("page")?,
        limit: number("limit")?,
        text,
    })
}

/// Fills in which musician each person is.
fn mark_members(events: &mut [Event], service: &str, members: &[Member]) {
    for duty in events.iter_mut().flat_map(|e| e.duties.iter_mut()) {
        duty.member = duty.person.as_deref().and_then(|p| {
            members
                .iter()
                .find(|m| m.person(service).as_deref() == Some(p))
                .map(|m| m.id.clone())
        });
    }
}

fn offers(service: &dyn Service, what: &str) -> Result<(), Refusal> {
    if service.info().can.contains(&what) {
        Ok(())
    } else {
        unsupported()
    }
}

/// One GET of the app to `/api/services/<id>/<parts>`. `caller`: None the
/// owner, else the musician.
pub async fn answer(
    service: Option<Arc<dyn Service>>,
    members: &[Member],
    caller: Option<&Member>,
    parts: &[String],
    query: &[(String, String)],
) -> Result<Answer, Refusal> {
    let param = |name: &str| {
        query
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
    };
    let service = service.ok_or_else(|| refuse(503, "service off"))?;
    let service = service.as_ref();
    let info = service.info();
    let part = |i: usize| parts.get(i).map(String::as_str);
    let leads = caller.is_none_or(|m| m.can.leads());
    if part(0) == Some("mine") && parts.len() == 1 {
        offers(service, EVENTS)?;
        offers(service, PEOPLE)?;
        let person = caller
            .and_then(|m| m.person(info.id))
            .ok_or_else(|| refuse(404, "no person"))?;
        let mut page = service.events(&query_of(&param)?).await?;
        page.list
            .retain(|e| e.duties.iter().any(|d| d.person.as_ref() == Some(&person)));
        mark_members(&mut page.list, info.id, members);
        return Ok(Answer::Json(
            json!({ "events": page.list, "more": page.more }),
        ));
    }
    if part(0) == Some("file") && parts.len() == 1 {
        offers(service, FILES)?;
        let url = param("url").ok_or_else(|| refuse(400, "url missing"))?;
        return service.file(&url, leads).await.map(Answer::File);
    }
    if !leads {
        return Err(refuse(403, "leaders only"));
    }
    let json = match (part(0), part(1), parts.len()) {
        (None, _, 0) => {
            let account = service.account().await?;
            json!({ "id": info.id, "name": info.name, "can": info.can, "url": service.address(), "account": account })
        }
        (Some("events"), None, 1) => {
            offers(service, EVENTS)?;
            let person = param("person");
            if person.as_ref().is_some_and(|p| !is_key(p)) {
                return Err(refuse(400, "bad person"));
            }
            let mut page = service.events(&query_of(&param)?).await?;
            if let Some(person) = person {
                page.list
                    .retain(|e| e.duties.iter().any(|d| d.person.as_ref() == Some(&person)));
            }
            mark_members(&mut page.list, info.id, members);
            json!({ "events": page.list, "more": page.more })
        }
        (Some("events"), Some(id), 2) if is_key(id) => {
            offers(service, EVENTS)?;
            let mut event = [service.event(id).await?];
            mark_members(&mut event, info.id, members);
            // Not every date has an agenda, not every service has any.
            let agenda = if info.can.contains(&AGENDA) {
                service.agenda(id).await?
            } else {
                None
            };
            json!({ "event": event[0], "agenda": agenda })
        }
        (Some("songs"), None, 1) => {
            offers(service, SONGS)?;
            let page = service.songs(&query_of(&param)?).await?;
            json!({ "songs": page.list, "more": page.more })
        }
        (Some("songs"), Some(id), 2) if is_key(id) => {
            offers(service, SONGS)?;
            json!({ "song": service.song(id).await? })
        }
        _ => return Err(refuse(404, "not found")),
    };
    Ok(Answer::Json(json))
}

/// A write of the app: only `events/<event>/agenda` (`to_agenda`), only for the
/// owner and who leads.
pub async fn write(
    service: Option<Arc<dyn Service>>,
    caller: Option<&Member>,
    parts: &[String],
    body: &Value,
) -> Result<Value, Refusal> {
    let service = service.ok_or_else(|| refuse(503, "service off"))?;
    if !caller.is_none_or(|m| m.can.leads()) {
        return Err(refuse(403, "leaders only"));
    }
    match parts {
        [events, id, agenda] if events == "events" && is_key(id) && agenda == "agenda" => {
            offers(service.as_ref(), AGENDA)?;
            to_agenda(service.as_ref(), id, body).await
        }
        // Everything else only reads.
        _ => Err(refuse(405, "method not allowed")),
    }
}

/// Most songs one set may put into an agenda at once.
const MAX_SONGS: usize = 100;

/// `Großer Gott, wir loben Dich!` → `großer gott wir loben dich`: how a title
/// in a set is matched to a song at the service.
pub fn title_key(title: &str) -> String {
    title
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The song called `title` among `songs`, with the arrangement it would bring:
/// the default one, else the first.
fn match_song(songs: &[Song], title: &str) -> Option<Value> {
    let key = title_key(title);
    let song = songs.iter().find(|s| title_key(&s.title) == key)?;
    let arrangement = song
        .arrangements
        .iter()
        .find(|a| a.is_default)
        .or(song.arrangements.first());
    Some(json!({
        "id": song.id,
        "name": song.title,
        "arrangementId": arrangement.map(|a| a.id.clone()),
        "arrangement": arrangement.map(|a| a.name.clone()),
    }))
}

/// What a set would do to an agenda: each song of the set `add`, `present`
/// (the agenda has that song already, or the set has it twice) or `missing`
/// (no song of that title at the service, or one without an arrangement).
/// `found`: per title what `match_song` gave. Nothing in the agenda is changed
/// or taken out.
fn plan_agenda(agenda: &Agenda, titles: &[String], found: &[Option<Value>]) -> Value {
    let mut there: Vec<String> = agenda
        .items
        .iter()
        .filter(|i| i.kind == "song")
        .filter_map(|i| i.song_id.clone())
        .collect();
    let songs: Vec<Value> = titles
        .iter()
        .zip(found)
        .map(|(title, song)| match song {
            None => json!({ "title": title, "status": "missing" }),
            Some(song) => {
                let id = song["id"].as_str().unwrap_or("").to_string();
                let status = if there.contains(&id) {
                    "present"
                } else if song["arrangementId"].is_null() {
                    "missing"
                } else {
                    there.push(id);
                    "add"
                };
                json!({ "title": title, "status": status, "song": song })
            }
        })
        .collect();
    // New songs go after the last song of the agenda, else at its end.
    let after = agenda
        .items
        .iter()
        .rev()
        .find(|i| i.kind == "song")
        .or(agenda.items.last());
    json!({
        "agenda": {
            "id": agenda.id,
            "name": agenda.name,
            "locked": agenda.locked,
            "items": agenda.items.len(),
        },
        "after": after.map(|i| json!({ "id": i.id, "title": i.title })),
        "songs": songs,
    })
}

/// `{ songs: [{ title }], write }`: the songs of a set into the agenda of a
/// date that already has one. Without `write` only what would happen
/// (`plan_agenda`); with it the songs marked `add` go in, in the set's order,
/// and `written` says how many.
pub(crate) async fn to_agenda(
    service: &dyn Service,
    event: &str,
    body: &Value,
) -> Result<Value, Refusal> {
    let titles: Vec<String> = body["songs"]
        .as_array()
        .ok_or_else(|| refuse(400, "songs missing"))?
        .iter()
        .filter_map(|s| s["title"].as_str())
        .map(|t| t.trim().chars().take(200).collect::<String>())
        .filter(|t| !t.is_empty())
        .collect();
    if titles.is_empty() {
        return Err(refuse(400, "songs missing"));
    }
    if titles.len() > MAX_SONGS {
        return Err(refuse(400, "too many songs"));
    }
    let agenda = match service.agenda(event).await {
        Ok(Some(agenda)) => agenda,
        Ok(None) => return Err(refuse(404, "no agenda")),
        Err(no) if no.status == 404 => return Err(refuse(404, "no agenda")),
        Err(no) => return Err(no),
    };
    let mut found = Vec::with_capacity(titles.len());
    for title in &titles {
        let query = Query {
            text: Some(title.clone()),
            limit: Some(50),
            ..Query::default()
        };
        found.push(match_song(&service.songs(&query).await?.list, title));
    }
    let mut plan = plan_agenda(&agenda, &titles, &found);
    if body["write"] != true {
        return Ok(plan);
    }
    if agenda.locked {
        return Err(refuse(409, "agenda locked"));
    }
    let mut after = plan["after"]["id"].as_str().map(str::to_string);
    let mut written = 0;
    for entry in plan["songs"].as_array().cloned().unwrap_or_default() {
        if entry["status"] != "add" {
            continue;
        }
        let song = AgendaSong {
            arrangement: entry["song"]["arrangementId"]
                .as_str()
                .unwrap_or("")
                .to_string(),
            title: entry["song"]["name"].as_str().unwrap_or("").to_string(),
        };
        match service.add_song(event, &song, after.as_deref()).await {
            Ok(made) => after = made.or(after),
            // What went in stays in; the app hears how far it got.
            Err(mut no) => {
                no.body["written"] = json!(written);
                return Err(no);
            }
        }
        written += 1;
    }
    plan["written"] = json!(written);
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, kind: &'static str, song: Option<&str>) -> AgendaItem {
        AgendaItem {
            id: id.into(),
            kind,
            title: format!("Punkt {id}"),
            song_id: song.map(str::to_string),
            arrangement_id: None,
        }
    }

    #[test]
    fn agenda_plan() {
        assert_eq!(
            title_key("Großer Gott, wir loben Dich!"),
            "großer gott wir loben dich"
        );
        let arr = |id: &str, is_default| Arrangement {
            id: id.into(),
            name: id.into(),
            is_default,
            files: vec![],
        };
        let song = |id: &str, title: &str, arrangements| Song {
            id: id.into(),
            title: title.into(),
            arrangements,
        };
        let page = [
            song(
                "7",
                "Großer Gott wir loben dich",
                vec![arr("70", false), arr("71", true)],
            ),
            song("8", "Anderes", vec![]),
        ];
        let gott = match_song(&page, "Großer Gott, wir loben Dich");
        assert_eq!(gott.as_ref().unwrap()["arrangementId"], "71");
        assert!(match_song(&page, "Großer").is_none());
        let agenda = Agenda {
            id: "1".into(),
            name: "Gottesdienst".into(),
            locked: false,
            items: vec![
                item("10", "header", None),
                item("11", "song", Some("9")),
                item("12", "text", None),
            ],
        };
        let da = json!({ "id": "9", "name": "Da", "arrangementId": "90" });
        let titles: Vec<String> = [
            "Da",
            "Großer Gott, wir loben Dich",
            "Unbekannt",
            "Großer Gott, wir loben Dich",
        ]
        .map(String::from)
        .to_vec();
        let plan = plan_agenda(&agenda, &titles, &[Some(da), gott.clone(), None, gott]);
        let status: Vec<&str> = plan["songs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["status"].as_str().unwrap())
            .collect();
        assert_eq!(status, ["present", "add", "missing", "present"]);
        assert_eq!(plan["after"]["id"], "11");
        assert_eq!(plan["agenda"]["items"], 3);
    }
}
