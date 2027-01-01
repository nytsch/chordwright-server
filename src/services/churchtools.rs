//! The ChurchTools module (`services`): dates, who serves at them, songs,
//! agendas. It translates ChurchTools' answers into the server's own shape; the
//! `/api/churchtools/…` routes below hand them on as they are, for apps that
//! know only those (`legacy`).
//!
//! A library can be given the address of a ChurchTools instance and a login
//! token of a ChurchTools user (`ChurchTools`, kept with the members in the
//! add-on's /data/instances.json). Like the assistant's key it stays here:
//! the app asks the server, the server asks ChurchTools with the token, and
//! what comes back is ChurchTools' own answer (`{ data, meta }`), passed on.
//! The token never goes to the app and never into a backup. Only GETs go
//! through, each route by name — and one write: the songs of a set into the
//! agenda a date already has, after the app has shown what would change
//! (`to_agenda`; it only adds, nothing is changed or taken out): what the app sends reaches ChurchTools only
//! as the ids and filters below — and, for `file`, as an address that must be
//! on this ChurchTools instance (the `fileUrl` of an arrangement's file), so
//! the token is never sent anywhere else.
//!
//! ```text
//!   GET /api/churchtools                 → { url, user }: whom the token belongs to — a connection check
//!   GET /api/churchtools/events?from=&to=&person=&page=&limit=
//!                                        → ChurchTools' /events with eventServices
//!   GET /api/churchtools/events/:id      → { event, agenda }: the date, who serves, the songs planned
//!   GET /api/churchtools/songs?q=&page=&limit=
//!                                        → ChurchTools' /songs with their arrangements
//!   GET /api/churchtools/songs/:id       → one song
//!   GET /api/churchtools/file?url=       → a file of an arrangement (ChordPro, SongBeamer, PDF…), as it is
//!   GET /api/churchtools/mine?from=&to=  → the dates the caller serves at
//!   POST /api/churchtools/events/:id/agenda { songs: [{ title }], write }
//!                                        → a set's songs into the date's agenda: a preview, with `write` for real
//! ```
//!
//! A musician is linked to a ChurchTools person by its id (`Member::churchtools`,
//! set in the web UI). Each service at a date then carries `member`: the id of
//! the musician who is that person — so the app can put the people of a date
//! into a set, and a musician find their dates (`mine`) — and `serviceName`,
//! what ChurchTools calls the service, so the app knows the instrument. `person=` keeps only
//! the dates a person serves at. Both look at the page ChurchTools returned.
//!
//! Who may: the owner and whoever leads (`Can::leads`) everything; any
//! musician linked to a person their own dates (`mine`), and every musician the
//! files of an arrangement (`file` with a `filedownload` or
//! `/api/files/song_arrangement/` address), so a block in a set opens on stage. Otherwise 403
//! `leaders only`. Without ChurchTools 503 `churchtools off`; when ChurchTools
//! says no 502 `{ error: "upstream", reason: "token" | "failed" | "unreachable" }`,
//! and 404 when it has no such thing.

use std::any::Any;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use hyper::Request;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::outbound::{self, endpoint_of, Reply};
use crate::services::{
    self, refuse, Agenda, AgendaItem, AgendaSong, Arrangement, Duty, Event, Field, File, Info,
    Kind, Page, Query, Refusal, Service, Song, SongFile, Summary,
};
use crate::Member;

/// One request to ChurchTools.
const TIMEOUT: Duration = Duration::from_secs(30);
/// At most this much comes back, JSON or file.
const MAX_BYTES: usize = 16 << 20;
/// Pages: ChurchTools takes at most 100 per page (more is a 400).
const MAX_LIMIT: u32 = 100;

/// What a library talks to ChurchTools with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChurchTools {
    /// `https://<name>.church.tools`, without `/api` and without `/` at the end.
    pub url: String,
    /// A ChurchTools login token: sent as `Authorization: Login <token>`.
    pub token: String,
    /// Whom the token belonged to when it was saved, for the web UI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
}

impl ChurchTools {
    /// Checked and cleaned; `user` stays empty until `whoami` says.
    pub fn new(url: &str, token: &str) -> Result<ChurchTools, String> {
        let url = clean_url(url)?;
        let token = token.trim();
        if !looks_like_token(token) {
            return Err("Das sieht nicht nach einem ChurchTools-Login-Token aus.".into());
        }
        Ok(ChurchTools {
            url,
            token: token.to_string(),
            user: None,
        })
    }

    /// `…abcd`, for the web UI.
    pub fn masked(&self) -> String {
        let tail: Vec<char> = self.token.chars().rev().take(4).collect();
        format!("…{}", tail.into_iter().rev().collect::<String>())
    }
}

/// Whether `token` could be a login token: one word, not too short or long.
pub fn looks_like_token(token: &str) -> bool {
    (8..=500).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_graphic())
}

/// `feg-ettlingen.church.tools`, `https://…/api/`, … → `https://feg-ettlingen.church.tools`.
/// https only, but for this machine (for the tests).
pub fn clean_url(text: &str) -> Result<String, String> {
    let bad = || {
        format!(
            "„{}“ ist keine Adresse einer ChurchTools-Instanz.",
            text.trim()
        )
    };
    let mut url = text.trim().trim_end_matches('/').to_string();
    if url.is_empty()
        || url
            .chars()
            .any(|c| c.is_whitespace() || c == '?' || c == '#' || c == '@')
    {
        return Err(bad());
    }
    if let Some(rest) = url.strip_suffix("/api") {
        url = rest.to_string();
    }
    if !url.contains("://") {
        url = format!("https://{url}");
    }
    let (tls, host, port, prefix) = endpoint_of(&url).map_err(|_| bad())?;
    let local = host == "localhost" || host == "127.0.0.1";
    if !tls && !local {
        return Err("ChurchTools nur über https.".into());
    }
    if !host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    {
        return Err(bad());
    }
    let scheme = if tls { "https" } else { "http" };
    let authority = match (tls, port) {
        (true, 443) | (false, 80) => host.to_lowercase(),
        _ => format!("{}:{port}", host.to_lowercase()),
    };
    Ok(format!("{scheme}://{authority}{prefix}"))
}

fn upstream(reason: &str) -> Refusal {
    Refusal {
        status: 502,
        body: json!({ "error": "upstream", "reason": reason }),
    }
}

/// ChurchTools answered with a status nothing here knows what to do with:
/// it goes along, so the web UI and the log can say what it was.
fn upstream_status(status: u16) -> Refusal {
    Refusal {
        status: 502,
        body: json!({ "error": "upstream", "reason": "failed", "status": status }),
    }
}

/// `a b/ä` → `a%20b%2F%C3%A4`.
fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// One GET to ChurchTools at `path` (from the instance's root), with the token.
async fn get(config: &ChurchTools, path: &str, json: bool) -> Result<Reply, Refusal> {
    let reply = get_raw(config, path, json, &[]).await?;
    checked(reply, path)
}

/// The answer as it came, whatever its status.
/// `cookies`: what ChurchTools set on the way here, `name=value` each.
async fn get_raw(
    config: &ChurchTools,
    path: &str,
    json: bool,
    cookies: &[String],
) -> Result<Reply, Refusal> {
    let accept = if json { "application/json" } else { "*/*" };
    let mut request = Request::get("/")
        .header("authorization", format!("Login {}", config.token))
        .header("accept", accept)
        .header(
            "user-agent",
            concat!("chordwright-server/", env!("CARGO_PKG_VERSION")),
        );
    if !cookies.is_empty() {
        request = request.header("cookie", cookies.join("; "));
    }
    let reply = outbound::fetch(&config.url, request, path, Bytes::new(), TIMEOUT, MAX_BYTES)
        .await
        .map_err(|e| {
            crate::shout!("churchtools: {e}");
            upstream("unreachable")
        })?;
    Ok(reply)
}

/// 2xx goes on; what else ChurchTools says is told as it is.
fn checked(reply: Reply, path: &str) -> Result<Reply, Refusal> {
    match reply.status {
        200..=299 => Ok(reply),
        401 | 403 => Err(upstream("token")),
        404 => Err(refuse(404, "not found")),
        status => {
            // What ChurchTools says is why: the log keeps the start of it.
            let said =
                String::from_utf8_lossy(&reply.body[..reply.body.len().min(300)]).into_owned();
            crate::shout!("churchtools: {path}: {status} {said}");
            Err(upstream_status(status))
        }
    }
}

async fn get_json(config: &ChurchTools, path: &str) -> Result<Value, Refusal> {
    let reply = get(config, path, true).await?;
    match reply.json() {
        Value::Null => Err(upstream("failed")),
        v => Ok(v),
    }
}

/// Whom the token belongs to: ChurchTools' person (`id`, `firstName`, `lastName`, …).
pub async fn whoami(config: &ChurchTools) -> Result<Value, Refusal> {
    let me = get_json(config, "/api/whoami").await?;
    let me = me["data"].clone();
    // Without a login ChurchTools answers as the anonymous user, id -1.
    if me["id"].as_i64().is_none_or(|id| id <= 0) {
        return Err(upstream("token"));
    }
    Ok(me)
}

/// `Vorname Nachname` of a person as ChurchTools has it.
pub fn person_name(p: &Value) -> String {
    let name = format!(
        "{} {}",
        p["firstName"].as_str().unwrap_or(""),
        p["lastName"].as_str().unwrap_or("")
    );
    let name = name.trim();
    if name.is_empty() {
        format!("#{}", p["id"])
    } else {
        name.to_string()
    }
}

/// What a person (by ChurchTools id) is called in the band.
fn members_by_person(members: &[Member]) -> impl Fn(i64) -> Option<String> + Sync + '_ {
    move |person| {
        members
            .iter()
            .find(|m| m.person(ID) == Some(person.to_string()))
            .map(|m| m.id.clone())
    }
}

/// What ChurchTools calls each service (`Schlagzeug`, `Gesang`…), by its id.
/// Without the right to read them the dates still come, only without names.
async fn service_names(config: &ChurchTools) -> HashMap<i64, String> {
    let answer = match get_json(config, "/api/services").await {
        Ok(v) => v,
        Err(_) => return HashMap::new(),
    };
    answer["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| Some((s["id"].as_i64()?, s["name"].as_str()?.trim().to_string())))
        .filter(|(_, name)| !name.is_empty())
        .collect()
}

/// The services of one event, each with `member` where a musician is that
/// person, and `serviceName` where ChurchTools says what the service is.
fn mark_services(
    event: &mut Value,
    member_of: &(dyn Fn(i64) -> Option<String> + Sync),
    names: &HashMap<i64, String>,
) {
    for service in event["eventServices"].as_array_mut().into_iter().flatten() {
        if let Some(name) = service["serviceId"].as_i64().and_then(|id| names.get(&id)) {
            service["serviceName"] = json!(name);
        }
        if let Some(id) = service["personId"].as_i64().and_then(member_of) {
            service["member"] = json!(id);
        }
    }
}

fn serves(event: &Value, person: i64) -> bool {
    event["eventServices"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|s| s["personId"].as_i64() == Some(person))
}

fn is_id(s: &str) -> bool {
    (1..=12).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
}

/// `from`, `to`, `page`, `limit` from the app's query, checked, as ChurchTools takes them.
fn paging(param: &dyn Fn(&str) -> Option<String>, dates: bool) -> Result<String, Refusal> {
    let mut out = String::new();
    if dates {
        for name in ["from", "to"] {
            if let Some(d) = param(name) {
                if !services::is_date(&d) {
                    return Err(refuse(400, "dates as YYYY-MM-DD"));
                }
                out.push_str(&format!("&{name}={d}"));
            }
        }
    }
    for name in ["page", "limit"] {
        if let Some(n) = param(name) {
            let n: u32 = n
                .parse()
                .ok()
                .filter(|n| *n >= 1)
                .ok_or_else(|| refuse(400, "page and limit are numbers"))?;
            let n = if name == "limit" { n.min(MAX_LIMIT) } else { n };
            out.push_str(&format!("&{name}={n}"));
        }
    }
    Ok(out)
}

/// The events between `from` and `to`, with who serves; `person`: only theirs.
async fn events(
    config: &ChurchTools,
    member_of: &(dyn Fn(i64) -> Option<String> + Sync),
    query: &str,
    person: Option<i64>,
) -> Result<Value, Refusal> {
    let mut answer = get_json(config, &format!("/api/events?include=eventServices{query}")).await?;
    if let Some(list) = answer["data"].as_array_mut() {
        if let Some(person) = person {
            list.retain(|e| serves(e, person));
        }
        let names = if list.is_empty() {
            HashMap::new()
        } else {
            service_names(config).await
        };
        for event in list.iter_mut() {
            mark_services(event, member_of, &names);
        }
    }
    Ok(answer)
}

/// `file=` as the path on this instance, or None: the token goes nowhere else.
fn file_path<'a>(config: &ChurchTools, url: &'a str) -> Option<&'a str> {
    url.strip_prefix(&config.url)
        .filter(|rest| rest.starts_with('/'))
        .filter(|_| !url.contains(['\r', '\n', ' ', '#']))
}

/// Where ChurchTools keeps the files of a song's arrangement: the public
/// download of a file (its `fileUrl`, hashed per file) and the arrangement's
/// own files. Nothing else of the instance is a musician's to fetch.
fn is_arrangement_file(path: &str) -> bool {
    let path = path.split('#').next().unwrap_or(path);
    !path.contains("..")
        && (path.starts_with("/?q=public/filedownload&")
            || path.starts_with("/api/files/song_arrangement/"))
}

/// Where a redirect leads, as a path on this instance: ChurchTools sends a
/// file on to its storage under its own address; anywhere else it does not go,
/// the token would go with it.
fn redirect_path(config: &ChurchTools, location: &str) -> Option<String> {
    if let Some(rest) = location.strip_prefix(&config.url) {
        return rest.starts_with('/').then(|| rest.to_string());
    }
    if location.starts_with('/') && !location.starts_with("//") {
        return Some(location.to_string());
    }
    None
}

/// What was set replaces what was there under the same name.
fn remember(jar: &mut Vec<String>, set: &[String]) {
    for cookie in set {
        let name = cookie.split('=').next().unwrap_or_default();
        jar.retain(|c| c.split('=').next().unwrap_or_default() != name);
        jar.push(cookie.clone());
    }
}

async fn file_reply(config: &ChurchTools, path: &str) -> Result<services::Answer, Refusal> {
    let mut path = path.to_string();
    let mut cookies: Vec<String> = Vec::new();
    let mut reply = get_raw(config, &path, false, &cookies).await?;
    // A file is sometimes a redirect — to where ChurchTools keeps it, or to the
    // same address once it has set a cookie. Cookies go back only to this instance.
    for _ in 0..3 {
        let Some(next) = matches!(reply.status, 301 | 302 | 303 | 307 | 308)
            .then(|| reply.location.as_deref())
            .flatten()
            .and_then(|l| redirect_path(config, l))
        else {
            break;
        };
        remember(&mut cookies, &reply.cookies);
        path = next;
        reply = get_raw(config, &path, false, &cookies).await?;
    }
    let reply = checked(reply, &path)?;
    Ok(services::Answer::File(File {
        content_type: reply
            .content_type
            .unwrap_or_else(|| "application/octet-stream".into()),
        body: reply.body,
    }))
}

/// `GET file?url=` for the owner and who leads: any file of this instance.
async fn file(config: &ChurchTools, url: Option<String>) -> Result<services::Answer, Refusal> {
    let url = url.ok_or_else(|| refuse(400, "url missing"))?;
    let path =
        file_path(config, &url).ok_or_else(|| refuse(400, "not a file of this ChurchTools"))?;
    file_reply(config, path).await
}

/// The same for a musician: only a file of an arrangement.
async fn file_of_arrangement(
    config: &ChurchTools,
    url: Option<String>,
) -> Result<services::Answer, Refusal> {
    let url = url.ok_or_else(|| refuse(400, "url missing"))?;
    let path =
        file_path(config, &url).ok_or_else(|| refuse(400, "not a file of this ChurchTools"))?;
    if !is_arrangement_file(path) {
        return Err(refuse(403, "leaders only"));
    }
    file_reply(config, path).await
}

/// One request of an older app to `/api/churchtools/<parts>`: ChurchTools' own
/// answers. `caller`: None the owner, else the musician.
pub async fn legacy(
    config: Option<ChurchTools>,
    members: &[Member],
    caller: Option<&Member>,
    parts: &[String],
    query: &[(String, String)],
) -> Result<services::Answer, Refusal> {
    let param = |name: &str| {
        query
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
    };
    let config = config.ok_or_else(|| refuse(503, "churchtools off"))?;
    let part = |i: usize| parts.get(i).map(String::as_str);
    let member_of = members_by_person(members);
    let leads = caller.is_none_or(|m| m.can.leads());
    if part(0) == Some("mine") && parts.len() == 1 {
        let person = caller
            .and_then(|m| m.person(ID))
            .and_then(|p| p.parse::<i64>().ok())
            .ok_or_else(|| refuse(404, "no person"))?;
        let query = paging(&param, true)?;
        return events(&config, &member_of, &query, Some(person))
            .await
            .map(services::Answer::Json);
    }
    // A file of a song's arrangement is for everyone who plays: what a set
    // block links to has to open on stage, whoever holds the phone.
    if part(0) == Some("file") && parts.len() == 1 && !leads {
        return file_of_arrangement(&config, param("url")).await;
    }
    if !leads {
        return Err(refuse(403, "leaders only"));
    }
    let json = match (part(0), part(1), parts.len()) {
        (None, _, 0) => {
            let me = whoami(&config).await?;
            json!({ "url": config.url, "user": me })
        }
        (Some("events"), None, 1) => {
            let person = match param("person") {
                Some(p) if is_id(&p) => p.parse().ok(),
                Some(_) => return Err(refuse(400, "bad person")),
                None => None,
            };
            let query = paging(&param, true)?;
            events(&config, &member_of, &query, person).await?
        }
        (Some("events"), Some(id), 2) if is_id(id) => {
            let mut event =
                get_json(&config, &format!("/api/events/{id}?include=eventServices")).await?;
            let names = service_names(&config).await;
            mark_services(&mut event["data"], &member_of, &names);
            // Not every date has an agenda; then there is none.
            let agenda = match get_json(&config, &format!("/api/events/{id}/agenda")).await {
                Ok(a) => a["data"].clone(),
                Err(no) if no.status == 404 => Value::Null,
                Err(no) => return Err(no),
            };
            json!({ "event": event["data"], "agenda": agenda })
        }
        (Some("songs"), None, 1) => {
            let mut query = paging(&param, false)?;
            if let Some(q) = param("q").filter(|q| !q.trim().is_empty()) {
                if q.len() > 200 {
                    return Err(refuse(400, "query too long"));
                }
                query.push_str(&format!("&name={}", enc(q.trim())));
            }
            let query = query.strip_prefix('&').unwrap_or(&query);
            let path = if query.is_empty() {
                "/api/songs".to_string()
            } else {
                format!("/api/songs?{query}")
            };
            get_json(&config, &path).await?
        }
        (Some("songs"), Some(id), 2) if is_id(id) => {
            get_json(&config, &format!("/api/songs/{id}")).await?
        }
        (Some("file"), None, 1) => return file(&config, param("url")).await,
        _ => return Err(refuse(404, "not found")),
    };
    Ok(services::Answer::Json(json))
}

/// One write to ChurchTools: `POST` with a JSON body.
async fn post_json(config: &ChurchTools, path: &str, body: &Value) -> Result<Value, Refusal> {
    let request = Request::post("/")
        .header("authorization", format!("Login {}", config.token))
        .header("accept", "application/json")
        .header("content-type", "application/json")
        .header(
            "user-agent",
            concat!("chordwright-server/", env!("CARGO_PKG_VERSION")),
        );
    let body = Bytes::from(serde_json::to_vec(body).unwrap_or_default());
    let reply = outbound::fetch(&config.url, request, path, body, TIMEOUT, MAX_BYTES)
        .await
        .map_err(|e| {
            crate::shout!("churchtools: {e}");
            upstream("unreachable")
        })?;
    // A locked agenda, a song ChurchTools no longer has: ChurchTools says no.
    if matches!(reply.status, 409 | 422) {
        crate::shout!("churchtools: {path}: {}", reply.status);
        return Err(Refusal {
            status: 409,
            body: json!({ "error": "refused", "status": reply.status }),
        });
    }
    Ok(checked(reply, path)?.json())
}

/// A write of an older app: only `events/:id/agenda`, only for the owner and
/// who leads, with ChurchTools' numbers in the answer.
pub async fn legacy_write(
    config: Option<Arc<ChurchTools>>,
    caller: Option<&Member>,
    parts: &[String],
    body: &Value,
) -> Result<Value, Refusal> {
    let config = config.ok_or_else(|| refuse(503, "churchtools off"))?;
    if !caller.is_none_or(|m| m.can.leads()) {
        return Err(refuse(403, "leaders only"));
    }
    match parts {
        [events, id, agenda] if events == "events" && is_id(id) && agenda == "agenda" => {
            let mut plan = services::to_agenda(config.as_ref(), id, body).await?;
            numbers(&mut plan);
            Ok(plan)
        }
        // Everything else only reads.
        _ => Err(refuse(405, "method not allowed")),
    }
}

/// The ids of a plan as ChurchTools has them: numbers.
fn numbers(value: &mut Value) {
    match value {
        Value::Array(list) => list.iter_mut().for_each(numbers),
        Value::Object(map) => {
            for (key, v) in map.iter_mut() {
                match v.as_str().and_then(|s| s.parse::<i64>().ok()) {
                    Some(n) if key == "id" || key == "arrangementId" => *v = json!(n),
                    _ => numbers(v),
                }
            }
        }
        _ => {}
    }
}

/// The module's id: its routes, its settings and a musician's person there.
pub const ID: &str = "churchtools";

const INFO: Info = Info {
    id: ID,
    name: "ChurchTools",
    can: &[
        services::EVENTS,
        services::PEOPLE,
        services::SONGS,
        services::FILES,
        services::AGENDA,
    ],
};

pub const KIND: Kind = Kind {
    id: ID,
    name: "ChurchTools",
    fields: &[
        Field {
            name: "url",
            label: "Adresse von ChurchTools",
            placeholder: "gemeinde.church.tools",
            secret: false,
        },
        Field {
            name: "token",
            label: "Login-Token",
            placeholder: "Login-Token",
            secret: true,
        },
    ],
    intro: "Mit der Adresse deiner ChurchTools-Instanz und dem Login-Token eines ChurchTools-Benutzers holt die App Termine, wer dabei Dienst hat, und Songs über diesen Server. \
            Den Token findest du in ChurchTools beim Benutzer unter <b>Berechtigungen → Login-Token</b>. Am besten ein eigener Benutzer, der nur lesen darf, was die Band braucht.",
    person_hint: "die Nummer aus der Adresse der Person in ChurchTools",
    person: |text| {
        text.parse::<u64>()
            .ok()
            .filter(|p| *p > 0)
            .map(|p| json!(p))
            .ok_or_else(|| "Die Person-ID ist eine Zahl.".into())
    },
    connect: |field, runtime| {
        let mut config = ChurchTools::new(&field("url"), &field("token"))?;
        let me = runtime.block_on(whoami(&config)).map_err(|no| why(&no))?;
        config.user = Some(person_name(&me));
        serde_json::to_value(config).map_err(|e| e.to_string())
    },
    load: |saved| {
        let config: ChurchTools = serde_json::from_value(saved.clone()).ok()?;
        Some(Arc::new(config))
    },
    summary: |saved| {
        let config: ChurchTools = serde_json::from_value(saved.clone()).ok()?;
        Some(Summary {
            masked: config.masked(),
            address: config.url,
            account: config.user,
        })
    },
};

/// Why ChurchTools would not say who the token is, for the web UI.
fn why(no: &Refusal) -> String {
    match (no.status, no.body["reason"].as_str()) {
        (_, Some("token")) => "ChurchTools nimmt den Token nicht an.",
        (_, Some("unreachable")) => "ChurchTools ist unter dieser Adresse nicht erreichbar.",
        (404, _) => "Unter dieser Adresse antwortet kein ChurchTools.",
        _ => "ChurchTools hat nicht geantwortet, wie es sollte.",
    }
    .to_string()
}

/// A number or a text of ChurchTools as an id.
fn id_of(v: &Value) -> Option<String> {
    v.as_i64()
        .map(|n| n.to_string())
        .or_else(|| v.as_str().map(str::to_string))
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").trim().to_string()
}

fn event_of(e: &Value, names: &HashMap<i64, String>) -> Option<Event> {
    let id = id_of(&e["id"])?;
    let name = [text(&e["name"]), text(&e["caption"])]
        .into_iter()
        .find(|n| !n.is_empty())
        .unwrap_or_else(|| format!("#{id}"));
    let duties = e["eventServices"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| Duty {
            service: s["serviceId"]
                .as_i64()
                .and_then(|id| names.get(&id).cloned())
                .unwrap_or_default(),
            person: id_of(&s["personId"]),
            member: None,
            accepted: s["agreed"] == true,
        })
        .collect();
    Some(Event {
        id,
        name,
        start: text(&e["startDate"]),
        canceled: e["isCanceled"] == true,
        duties,
    })
}

fn song_of(s: &Value) -> Option<Song> {
    let arrangements = s["arrangements"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let files = a["files"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|f| {
                    let url = [text(&f["fileUrl"]), text(&f["url"])]
                        .into_iter()
                        .find(|u| !u.is_empty())?;
                    let name = [text(&f["name"]), text(&f["filename"])]
                        .into_iter()
                        .find(|n| !n.is_empty())
                        .unwrap_or_default();
                    Some(SongFile { name, url })
                })
                .collect();
            Some(Arrangement {
                id: id_of(&a["id"])?,
                name: text(&a["name"]),
                is_default: a["isDefault"] == true,
                files,
            })
        })
        .collect();
    Some(Song {
        id: id_of(&s["id"])?,
        title: text(&s["name"]),
        arrangements,
    })
}

/// Whether ChurchTools has another page (`meta.pagination`).
fn more(answer: &Value, page: u32) -> bool {
    answer["meta"]["pagination"]["lastPage"]
        .as_u64()
        .is_some_and(|last| u64::from(page) < last)
}

fn number(id: &str) -> Result<&str, Refusal> {
    Some(id)
        .filter(|id| is_id(id))
        .ok_or_else(|| refuse(404, "not found"))
}

/// `&from=…&limit=…` as ChurchTools takes them.
fn search(query: &Query) -> String {
    let mut out = Vec::new();
    for (name, date) in [("from", &query.from), ("to", &query.to)] {
        if let Some(d) = date {
            out.push(format!("{name}={d}"));
        }
    }
    if let Some(page) = query.page {
        out.push(format!("page={page}"));
    }
    if let Some(limit) = query.limit {
        out.push(format!("limit={}", limit.min(MAX_LIMIT)));
    }
    if let Some(text) = &query.text {
        out.push(format!("name={}", enc(text)));
    }
    out.join("&")
}

impl Service for ChurchTools {
    fn info(&self) -> Info {
        INFO
    }

    fn address(&self) -> String {
        self.url.clone()
    }

    fn account(&self) -> services::Reply<'_, String> {
        Box::pin(async move { Ok(person_name(&whoami(self).await?)) })
    }

    fn events<'a>(&'a self, query: &'a Query) -> services::Reply<'a, Page<Event>> {
        Box::pin(async move {
            let asked = search(query);
            let amp = if asked.is_empty() { "" } else { "&" };
            let answer = get_json(
                self,
                &format!("/api/events?include=eventServices{amp}{asked}"),
            )
            .await?;
            let raw = answer["data"].as_array().cloned().unwrap_or_default();
            let names = if raw.is_empty() {
                HashMap::new()
            } else {
                service_names(self).await
            };
            Ok(Page {
                list: raw.iter().filter_map(|e| event_of(e, &names)).collect(),
                more: more(&answer, query.page.unwrap_or(1)),
            })
        })
    }

    fn event<'a>(&'a self, id: &'a str) -> services::Reply<'a, Event> {
        Box::pin(async move {
            let id = number(id)?;
            let answer = get_json(self, &format!("/api/events/{id}?include=eventServices")).await?;
            let names = service_names(self).await;
            event_of(&answer["data"], &names).ok_or_else(|| upstream("failed"))
        })
    }

    fn agenda<'a>(&'a self, event: &'a str) -> services::Reply<'a, Option<Agenda>> {
        Box::pin(async move {
            let id = number(event)?;
            let answer = match get_json(self, &format!("/api/events/{id}/agenda")).await {
                Ok(a) => a,
                Err(no) if no.status == 404 => return Ok(None),
                Err(no) => return Err(no),
            };
            let data = &answer["data"];
            if data.is_null() {
                return Ok(None);
            }
            let items = data["items"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|item| {
                    let song = &item["song"];
                    let is_song = item["type"] == "song" && song.is_object();
                    let title = Some(text(&song["title"]))
                        .filter(|t| is_song && !t.is_empty())
                        .unwrap_or_else(|| text(&item["title"]));
                    Some(AgendaItem {
                        id: id_of(&item["id"])?,
                        kind: match item["type"].as_str() {
                            _ if is_song => "song",
                            Some("header") => "header",
                            _ => "text",
                        },
                        title,
                        song_id: is_song.then(|| id_of(&song["songId"])).flatten(),
                        arrangement_id: is_song.then(|| id_of(&song["arrangementId"])).flatten(),
                    })
                })
                .collect();
            Ok(Some(Agenda {
                id: id_of(&data["id"]).unwrap_or_default(),
                name: text(&data["name"]),
                locked: data["isLocked"] == true,
                items,
            }))
        })
    }

    fn songs<'a>(&'a self, query: &'a Query) -> services::Reply<'a, Page<Song>> {
        Box::pin(async move {
            let asked = search(query);
            let path = if asked.is_empty() {
                "/api/songs".to_string()
            } else {
                format!("/api/songs?{asked}")
            };
            let answer = get_json(self, &path).await?;
            Ok(Page {
                list: answer["data"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(song_of)
                    .collect(),
                more: more(&answer, query.page.unwrap_or(1)),
            })
        })
    }

    fn song<'a>(&'a self, id: &'a str) -> services::Reply<'a, Song> {
        Box::pin(async move {
            let id = number(id)?;
            let answer = get_json(self, &format!("/api/songs/{id}")).await?;
            song_of(&answer["data"]).ok_or_else(|| upstream("failed"))
        })
    }

    fn file<'a>(&'a self, url: &'a str, any: bool) -> services::Reply<'a, File> {
        Box::pin(async move {
            let url = Some(url.to_string());
            let answer = if any {
                file(self, url).await?
            } else {
                file_of_arrangement(self, url).await?
            };
            match answer {
                services::Answer::File(file) => Ok(file),
                services::Answer::Json(_) => Err(upstream("failed")),
            }
        })
    }

    fn add_song<'a>(
        &'a self,
        event: &'a str,
        song: &'a AgendaSong,
        after: Option<&'a str>,
    ) -> services::Reply<'a, Option<String>> {
        Box::pin(async move {
            let id = number(event)?;
            let path = match after.filter(|a| is_id(a)) {
                Some(a) => format!("/api/events/{id}/agenda/items?after_id={a}"),
                None => format!("/api/events/{id}/agenda/items"),
            };
            let arrangement: i64 = song.arrangement.parse().map_err(|_| upstream("failed"))?;
            let item = json!({
                "type": "song",
                "arrangementId": arrangement,
                "title": song.title,
            });
            let made = post_json(self, &path, &item).await?;
            Ok(id_of(&made["data"]["id"]))
        })
    }
}

impl ChurchTools {
    /// The module of `service`, when it is this one.
    pub fn of(service: Option<Arc<dyn Service>>) -> Option<Arc<ChurchTools>> {
        let service: Arc<dyn Any + Send + Sync> = service?;
        service.downcast().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        let ok = |s: &str| clean_url(s).unwrap();
        assert_eq!(
            ok("feg-ettlingen.church.tools"),
            "https://feg-ettlingen.church.tools"
        );
        assert_eq!(
            ok(" https://FEG-Ettlingen.church.tools/api/ "),
            "https://feg-ettlingen.church.tools"
        );
        assert_eq!(ok("https://example.org/ct/"), "https://example.org/ct");
        assert_eq!(ok("http://127.0.0.1:9"), "http://127.0.0.1:9");
        assert!(clean_url("http://feg-ettlingen.church.tools").is_err());
        assert!(clean_url("https://evil@feg.church.tools").is_err());
        assert!(clean_url("https://x.church.tools/?q=1").is_err());
        assert!(clean_url("").is_err());
    }

    #[test]
    fn tokens_and_names() {
        assert!(ChurchTools::new("feg-ettlingen.church.tools", "kurz").is_err());
        assert!(ChurchTools::new("feg-ettlingen.church.tools", "mit leerzeichen drin").is_err());
        let ct = ChurchTools::new("feg-ettlingen.church.tools", " AbCdEf123456wxyz ").unwrap();
        assert_eq!(ct.token, "AbCdEf123456wxyz");
        assert_eq!(ct.masked(), "…wxyz");
        assert_eq!(
            person_name(&json!({ "id": 7, "firstName": "Anna", "lastName": "Berg" })),
            "Anna Berg"
        );
        assert_eq!(person_name(&json!({ "id": 7 })), "#7");
    }

    #[test]
    fn queries() {
        assert_eq!(
            enc("Herr, ich komme / ä"),
            "Herr%2C%20ich%20komme%20%2F%20%C3%A4"
        );
        assert!(
            services::is_date("2026-12-24")
                && !services::is_date("24.12.2026")
                && !services::is_date("2026-12-2x")
        );
        let given = |pairs: &'static [(&'static str, &'static str)]| {
            move |name: &str| {
                pairs
                    .iter()
                    .find(|(k, _)| *k == name)
                    .map(|(_, v)| v.to_string())
            }
        };
        assert_eq!(
            paging(&given(&[("from", "2026-12-01"), ("limit", "9999")]), true).unwrap(),
            "&from=2026-12-01&limit=100"
        );
        assert_eq!(
            paging(&given(&[("to", "morgen")]), true)
                .unwrap_err()
                .status,
            400
        );
        assert_eq!(
            paging(&given(&[("page", "0")]), false).unwrap_err().status,
            400
        );
    }
}
