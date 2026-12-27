//! ChurchTools, through the server: dates, who serves at them, songs.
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

use std::collections::HashMap;
use std::time::Duration;

use bytes::Bytes;
use hyper::Request;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::outbound::{self, endpoint_of, Reply};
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

/// What went wrong, as `{ status, body }` for the app.
#[derive(Debug)]
pub struct Refusal {
    pub status: u16,
    pub body: Value,
}

fn refuse(status: u16, error: &str) -> Refusal {
    Refusal {
        status,
        body: json!({ "error": error }),
    }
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

/// What the app gets.
pub enum Answer {
    Json(Value),
    /// A file, as ChurchTools sent it.
    File {
        content_type: String,
        body: Bytes,
    },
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
            .find(|m| {
                m.churchtools
                    .is_some_and(|p| i64::try_from(p) == Ok(person))
            })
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

fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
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
                if !is_date(&d) {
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

async fn file_reply(config: &ChurchTools, path: &str) -> Result<Answer, Refusal> {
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
    Ok(Answer::File {
        content_type: reply
            .content_type
            .unwrap_or_else(|| "application/octet-stream".into()),
        body: reply.body,
    })
}

/// `GET file?url=` for the owner and who leads: any file of this instance.
async fn file(config: &ChurchTools, url: Option<String>) -> Result<Answer, Refusal> {
    let url = url.ok_or_else(|| refuse(400, "url missing"))?;
    let path =
        file_path(config, &url).ok_or_else(|| refuse(400, "not a file of this ChurchTools"))?;
    file_reply(config, path).await
}

/// The same for a musician: only a file of an arrangement.
async fn file_of_arrangement(config: &ChurchTools, url: Option<String>) -> Result<Answer, Refusal> {
    let url = url.ok_or_else(|| refuse(400, "url missing"))?;
    let path =
        file_path(config, &url).ok_or_else(|| refuse(400, "not a file of this ChurchTools"))?;
    if !is_arrangement_file(path) {
        return Err(refuse(403, "leaders only"));
    }
    file_reply(config, path).await
}

/// One request of the app to `/api/churchtools/<parts>`. `caller`: None the
/// owner, else the musician.
pub async fn answer(
    config: Option<ChurchTools>,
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
    let config = config.ok_or_else(|| refuse(503, "churchtools off"))?;
    let part = |i: usize| parts.get(i).map(String::as_str);
    let member_of = members_by_person(members);
    let leads = caller.is_none_or(|m| m.can.leads());
    if part(0) == Some("mine") && parts.len() == 1 {
        let person = caller
            .and_then(|m| m.churchtools)
            .and_then(|p| i64::try_from(p).ok())
            .ok_or_else(|| refuse(404, "no person"))?;
        let query = paging(&param, true)?;
        return events(&config, &member_of, &query, Some(person))
            .await
            .map(Answer::Json);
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
    Ok(Answer::Json(json))
}

/// Most songs one set may put into an agenda at once.
const MAX_SONGS: usize = 100;

/// `Großer Gott, wir loben Dich!` → `großer gott wir loben dich`: how a title
/// in a set is matched to a song in ChurchTools.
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

/// Of a page of ChurchTools' songs, the one called `title`, with the
/// arrangement it would bring: the default one, else the first.
fn match_song(songs: &Value, title: &str) -> Option<Value> {
    let key = title_key(title);
    let song = songs
        .as_array()?
        .iter()
        .find(|s| title_key(s["name"].as_str().unwrap_or("")) == key)?;
    let arrangement = song["arrangements"]
        .as_array()
        .and_then(|a| a.iter().find(|a| a["isDefault"] == true).or(a.first()))
        .cloned()
        .unwrap_or(Value::Null);
    Some(json!({
        "id": song["id"],
        "name": song["name"],
        "arrangementId": arrangement["id"],
        "arrangement": arrangement["name"],
    }))
}

/// What a set would do to an agenda: each song of the set `add`, `present`
/// (the agenda has that song already, or the set has it twice) or `missing`
/// (no song of that title in ChurchTools, or one without an arrangement).
/// `found`: per title what `match_song` gave. Nothing in the agenda is
/// changed or taken out.
pub fn plan_agenda(agenda: &Value, titles: &[String], found: &[Option<Value>]) -> Value {
    let items = agenda["items"].as_array().cloned().unwrap_or_default();
    let mut there: Vec<i64> = items
        .iter()
        .filter(|i| i["type"] == "song")
        .filter_map(|i| i["song"]["songId"].as_i64())
        .collect();
    let songs: Vec<Value> = titles
        .iter()
        .zip(found)
        .map(|(title, song)| match song {
            None => json!({ "title": title, "status": "missing" }),
            Some(song) => {
                let id = song["id"].as_i64().unwrap_or(0);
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
    let after = items
        .iter()
        .rev()
        .find(|i| i["type"] == "song")
        .or(items.last());
    json!({
        "agenda": {
            "id": agenda["id"],
            "name": agenda["name"],
            "locked": agenda["isLocked"] == true,
            "items": items.len(),
        },
        "after": after.map(|i| json!({ "id": i["id"], "title": i["title"] })),
        "songs": songs,
    })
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

/// `POST events/:id/agenda { songs: [{ title }], write }`: the songs of a set
/// into the agenda of a date that already has one. Without `write` only what
/// would happen (`plan_agenda`); with it the songs marked `add` go in, in the
/// set's order, and `written` says how many.
async fn to_agenda(config: &ChurchTools, id: &str, body: &Value) -> Result<Value, Refusal> {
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
    let agenda = match get_json(config, &format!("/api/events/{id}/agenda")).await {
        Ok(a) if !a["data"].is_null() => a["data"].clone(),
        Ok(_) => return Err(refuse(404, "no agenda")),
        Err(no) if no.status == 404 => return Err(refuse(404, "no agenda")),
        Err(no) => return Err(no),
    };
    let mut found = Vec::with_capacity(titles.len());
    for title in &titles {
        let songs = get_json(config, &format!("/api/songs?name={}&limit=50", enc(title))).await?;
        found.push(match_song(&songs["data"], title));
    }
    let mut plan = plan_agenda(&agenda, &titles, &found);
    if body["write"] != true {
        return Ok(plan);
    }
    if plan["agenda"]["locked"] == true {
        return Err(refuse(409, "agenda locked"));
    }
    let mut after = plan["after"]["id"].as_i64();
    let mut written = 0;
    for entry in plan["songs"].as_array().cloned().unwrap_or_default() {
        if entry["status"] != "add" {
            continue;
        }
        let path = match after {
            Some(a) => format!("/api/events/{id}/agenda/items?after_id={a}"),
            None => format!("/api/events/{id}/agenda/items"),
        };
        let item = json!({
            "type": "song",
            "arrangementId": entry["song"]["arrangementId"],
            "title": entry["song"]["name"],
        });
        match post_json(config, &path, &item).await {
            Ok(made) => after = made["data"]["id"].as_i64().or(after),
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

/// A write of the app to `/api/churchtools/<parts>`: only
/// `events/:id/agenda` (`to_agenda`), only for the owner and who leads.
pub async fn write(
    config: Option<ChurchTools>,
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
            to_agenda(&config, id, body).await
        }
        // Everything else only reads.
        _ => Err(refuse(405, "method not allowed")),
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
        assert!(is_date("2026-12-24") && !is_date("24.12.2026") && !is_date("2026-12-2x"));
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

    #[test]
    fn agenda_plan() {
        assert_eq!(
            title_key("Großer Gott, wir loben Dich!"),
            "großer gott wir loben dich"
        );
        let page = json!([
            { "id": 7, "name": "Großer Gott wir loben dich", "arrangements": [
                { "id": 70, "name": "Alt", "isDefault": false },
                { "id": 71, "name": "Standard", "isDefault": true } ] },
            { "id": 8, "name": "Anderes", "arrangements": [] },
        ]);
        let gott = match_song(&page, "Großer Gott, wir loben Dich");
        assert_eq!(gott.as_ref().unwrap()["arrangementId"], 71);
        assert!(match_song(&page, "Großer").is_none());
        let agenda = json!({ "id": 1, "name": "Gottesdienst", "isLocked": false, "items": [
            { "id": 10, "type": "header", "title": "Beginn" },
            { "id": 11, "type": "song", "title": "Da", "song": { "songId": 9 } },
            { "id": 12, "type": "text", "title": "Predigt" },
        ] });
        let da = json!({ "id": 9, "name": "Da", "arrangementId": 90 });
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
        assert_eq!(plan["after"]["id"], 11);
        assert_eq!(plan["agenda"]["items"], 3);
    }
}
