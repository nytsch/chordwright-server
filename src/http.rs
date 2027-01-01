//! The routes — the same since the Node server up to 1.7.0, so apps of any
//! age talk to this one.
//!
//! ```text
//!   GET    /api/:db                → { key: value } for the whole database
//!   GET    /api/:db?revs=1         → { records, revs, changes }
//!   GET    /api/:db/record/:key    → { value, rev, change } | 404
//!   GET    /api/:db/record/:key?quiet=1 → a miss as 200 { value: null, rev: null, change, missing: true }
//!   PUT    /api/:db/record/:key    → body is the raw value string
//!   DELETE /api/:db/record/:key
//!   GET    /api/events             → SSE: {"db","key","client"} on every change, `event: stage` for the stage
//!   GET    /api/health             → { ok, databases, dir, watching, revisions, backups, changes, stage, pairing }, with a token also { access }
//!   GET    /api/changes?limit=50   → { changes: [...] }, newest first
//!   GET    /api/changes?db=&key=   → { change }
//!   GET    /api/time               → { now }
//!   GET    /api/stage              → { now, rooms }
//!   GET    /api/stage/:room        → the room
//!   PUT    /api/stage/:room        → the leader's state; body { state }
//!   POST   /api/stage/:room/lead   → take or renew the lead; body { name, force }
//!   DELETE /api/stage/:room/lead
//!   POST   /api/stage/:room/here   → a follower is there; body { name, attached }
//!   DELETE /api/stage/:room/here
//!   POST   /api/stage/:room/nudge  → a co-leader asks the leader; body { state, name }
//!   GET    /api/backups            → { backups, everyHours, keep }
//!   POST   /api/backups            → a snapshot now → 201
//!   POST   /api/backups/:id/restore → { restored, safety, changed }
//!   DELETE /api/backups/:id
//!   POST   /api/pair               → body { code } → { token }, a guest token (pairing.rs) | 403 | 429
//!   GET    /ca.crt                 → the authority that signed the certificate, as DER (its SHA-256 is `Lan::pin`)
//!   GET    /*                      → the app, when the server was given one (site.rs)
//! ```
//!
//!   GET    /api/proposals          → { proposals: [...] }, newest first — a musician sees their own
//!   POST   /api/proposals          → body { title, note, changes: [{ db, key, base, value }] } → 201
//!   GET    /api/proposals/:id      → the proposal with its values, and what is there now
//!   POST   /api/proposals/:id/accept → body { keys?, force? } → { proposal, applied, conflicts }
//!   DELETE /api/proposals/:id      → reject (owner) or withdraw (author); a decided one goes
//!   GET    /api/messages           → { messages: [...] }, newest first — what was sent to or by the caller
//!   POST   /api/messages           → body { text, to?, kind? } → 201; `to` a musician, `all` or `leaders`
//!   POST   /api/messages/:id/read  → the caller has read it
//!   DELETE /api/messages/:id       → its sender or the owner removes it
//!   GET    /api/band               → { roles, members: [{ id, name, roles, groups }], me }
//!   POST   /api/assistant          → the AI assistant, with the library's key (assistant.rs)
//!   GET    /api/services/…         → dates, people and songs from a connected service, with the library's access (services)
//!   GET    /api/churchtools/…      → the same as ChurchTools answers it, for older apps (services/churchtools.rs)
//!
//! Started with `stage_only`, the server answers only /api/health (with
//! `stageOnly`), /api/time, /api/stage…, /api/events, /api/pair and /ca.crt;
//! every other route is 404 `stage only`.
//!
//! A musician's token (`Member`) opens the same routes to read, and the
//! stage; it writes only `user/availability.<their id>`, under their name.
//! Any other write, and anything under /api/backups, is 403 `read only`;
//! once their time is up every route is 401 `expired`. One who may do more
//! than read (`can`) may also propose changes to anything (proposals.rs);
//! only the owner accepts them.
//!
//! PUT and DELETE take `If-Match: "<rev>"` or `If-None-Match: *`; when the
//! record is no longer what the writer saw, nothing changes and the answer is
//! 412 with what is there now.

use std::collections::{BTreeMap, HashMap};
use std::convert::Infallible;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use bytes::Bytes;
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Full};
use hyper::body::{Body as _, Frame, Incoming};
use hyper::{HeaderMap, Method, Request, Response, StatusCode};
use serde_json::{json, Value};
use tokio::sync::mpsc;

use crate::assistant::{self, Asker, Desk};
use crate::backups::Backups;
use crate::journal::{Journal, Written};
use crate::messages::{self, Messages};
use crate::pairing::{Attempt, Pairing};
use crate::proposals::{self, Author, Proposals, Status};
use crate::push;
use crate::services::churchtools::{self, ChurchTools};
use crate::services::{self, Service};
use crate::site::{self, Site};
use crate::stage::{clean_room, Answer, Stage};
use crate::store::{is_database, is_valid_key, key_for_path, Expect, Outcome, Store, DATABASES};
use crate::usage::{Caller, Usage};
use crate::util::{decode_component, now_ms, number, parse_query};
use crate::{drops_songs, Member, ROLES};

pub type Body = BoxBody<Bytes, Infallible>;

/// One open /api/events stream.
struct Listener {
    tx: mpsc::UnboundedSender<Bytes>,
    /// A musician's: when their access ends (i64::MAX: when taken back).
    /// None: the owner's.
    member_until: Option<i64>,
}

/// Everyone listening on /api/events.
#[derive(Default)]
pub struct Listeners(Mutex<Vec<Listener>>);

impl Listeners {
    pub fn send(&self, text: String) {
        let bytes = Bytes::from(text);
        let now = now_ms();
        let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        // A listener that went away is noticed here, at the next line for it;
        // a musician whose time is up, too.
        all.retain(|l| l.member_until.is_none_or(|u| now < u) && l.tx.send(bytes.clone()).is_ok());
    }

    fn add(&self, member: Option<&Member>) -> mpsc::UnboundedReceiver<Bytes> {
        let (tx, rx) = mpsc::unbounded_channel();
        let _ = tx.send(Bytes::from_static(b": connected\n\n"));
        let member_until = member.map(|m| m.until.unwrap_or(i64::MAX));
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Listener { tx, member_until });
        rx
    }

    /// Ends the musicians' streams; an app connects again and learns what holds now.
    fn drop_members(&self) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|l| l.member_until.is_none());
    }

    pub fn count(&self) -> usize {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|l| !l.tx.is_closed())
            .count()
    }
}

/// A change to a record (`key` None: the whole database moved).
pub fn change_line(db: &str, key: Option<&str>, client: Option<&str>) -> String {
    format!(
        "data: {}\n\n",
        json!({ "db": db, "key": key, "client": client })
    )
}

/// A named event: an app that only listens with `onmessage` never sees it.
pub fn stage_line(snapshot: &Value) -> String {
    format!("event: stage\ndata: {snapshot}\n\n")
}

pub struct Shared {
    /// When this library was opened, ms since the epoch.
    pub started: i64,
    /// `/i/<id>`: which of the further libraries this is; None: the server's own.
    pub id: Option<String>,
    /// New musicians who scan an invitation (join.rs).
    pub join: crate::join::Join,
    /// Impressum und Datenschutz des Betreibers (legal.rs).
    pub legal: crate::legal::Legal,
    /// Bibliotheken selbst anlegen (signup.rs); nur in der Hauptbibliothek.
    pub signup: crate::signup::Signup,
    /// So viel darf der Ordner fassen, in Bytes; 0: ohne Grenze.
    pub quota: std::sync::atomic::AtomicU64,
    pub root: PathBuf,
    pub token: String,
    pub backup_every: f64,
    pub backup_keep: usize,
    pub ca_der: Option<Vec<u8>>,
    pub site: Option<Site>,
    pub pairing: Option<Pairing>,
    /// Only the shared stage (`Options::stage_only`).
    pub stage_only: bool,
    /// The musicians: each reads, and writes only their answers (`Member`).
    pub members: RwLock<Vec<Member>>,
    /// The assistant: its key and limits, today's counts, the log.
    pub desk: Arc<Desk>,
    /// The connected services by id (services).
    pub services: RwLock<BTreeMap<String, Arc<dyn Service>>>,
    pub store: Store,
    pub backups: Backups,
    pub journal: Journal,
    /// Changes waiting for the owner to accept them (proposals.rs).
    pub proposals: Proposals,
    /// Messages between the band and those who lead it (messages.rs).
    pub messages: Messages,
    /// The band's phones and the relay to reach them (push.rs).
    pub push: crate::push::Push,
    /// Who used the library, and how much (usage.rs).
    pub usage: Usage,
    pub stage: Stage,
    pub listeners: Arc<Listeners>,
    /// A write we just made comes back through the watcher too; the client id
    /// rides along so the tab that wrote is not told about its own change.
    pub self_writes: Mutex<HashMap<String, (Option<String>, Instant)>>,
    /// A restore writes the files itself; the watcher would book each one as
    /// an edit by hand. Until then (ms), it is the restore's.
    pub restoring_until: AtomicI64,
}

/// Long enough for the watcher to fire, short enough that a later edit by
/// hand is not mistaken for this client's own write.
const SELF_WRITE_WINDOW: Duration = Duration::from_secs(1);

/// What a request may do.
#[derive(Clone, PartialEq, Eq)]
enum Access {
    /// The library's token, a paired browser, or no token at all.
    Owner,
    /// A musician's: read, the stage, and their own answers.
    Member(Member),
}

impl Access {
    fn member(&self) -> Option<&Member> {
        match self {
            Access::Member(m) => Some(m),
            Access::Owner => None,
        }
    }
}

/// A musician as the band sees them, without their token; `people` (and, for
/// older apps, `churchtools`) only when they are linked to a person somewhere.
fn public(m: &Member) -> Value {
    let mut v = json!({ "id": m.id, "name": m.name, "roles": m.roles, "can": m.can, "plays": m.plays, "arrangements": m.arrangements, "groups": m.groups });
    let people: serde_json::Map<String, Value> = m
        .people
        .keys()
        .filter_map(|service| Some((service.clone(), json!(m.person(service)?))))
        .collect();
    if !people.is_empty() {
        v["people"] = Value::Object(people);
    }
    if let Some(p) = m.people.get(churchtools::ID) {
        v[churchtools::ID] = p.clone();
    }
    v
}

/// Who plays in a library, without anyone's token.
fn roster(members: &[Member]) -> Value {
    Value::Array(members.iter().map(public).collect())
}

impl Shared {
    pub fn members(&self) -> Vec<Member> {
        self.members
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn set_members(&self, members: Vec<Member>) {
        let members = members
            .into_iter()
            .filter(|m| !m.token.is_empty())
            .collect();
        *self.members.write().unwrap_or_else(|e| e.into_inner()) = members;
        self.listeners.drop_members();
    }

    pub fn service(&self, id: &str) -> Option<Arc<dyn Service>> {
        self.services
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
    }

    /// What is turned on, for `/api/health` and `/api/services`.
    pub fn service_infos(&self) -> Value {
        let all = self.services.read().unwrap_or_else(|e| e.into_inner());
        json!(all.values().map(|s| s.info()).collect::<Vec<_>>())
    }

    pub fn churchtools(&self) -> Option<Arc<ChurchTools>> {
        ChurchTools::of(self.service(churchtools::ID))
    }

    /// Who asks the assistant, with their daily limit.
    fn asker(&self, access: &Access) -> Asker {
        let config = self.desk.config();
        match access {
            Access::Owner => Asker {
                id: "owner".into(),
                name: None,
                limit: config.and_then(|c| c.owner_daily),
            },
            Access::Member(m) => Asker {
                id: m.id.clone(),
                name: Some(m.name.clone()),
                limit: Some(m.ai.unwrap_or(config.map_or(0, |c| c.daily))),
            },
        }
    }

    /// Who `given` is: Ok(None) nobody, Err(()) a musician after their time.
    fn access(&self, given: &str) -> Result<Option<Access>, ()> {
        if self.token.is_empty() || given == self.token {
            return Ok(Some(Access::Owner));
        }
        // A guest only while pairing is on with the same code.
        if self
            .pairing
            .as_ref()
            .is_some_and(|p| p.admits(&self.token, given))
        {
            return Ok(Some(Access::Owner));
        }
        if given.is_empty() {
            return Ok(None);
        }
        let members = self.members.read().unwrap_or_else(|e| e.into_inner());
        match members.iter().find(|m| m.token == given) {
            Some(m) if m.expired(now_ms()) => Err(()),
            Some(m) => Ok(Some(Access::Member(m.clone()))),
            None => Ok(None),
        }
    }

    pub fn self_write(&self, stamp: &str) -> Option<Option<String>> {
        let writes = self.self_writes.lock().unwrap_or_else(|e| e.into_inner());
        writes
            .get(stamp)
            .filter(|(_, at)| at.elapsed() < SELF_WRITE_WINDOW)
            .map(|(client, _)| client.clone())
    }

    /// A file changed on disk (`rel` relative to the root).
    pub fn file_changed(&self, rel: &str) {
        let Some((db, key)) = key_for_path(rel) else {
            return;
        };
        let stamp = format!("{db}/{key}");
        let ours = self.self_write(&stamp);
        // Not ours and not a restore: someone saved the file by hand.
        if ours.is_none() && now_ms() > self.restoring_until.load(Ordering::Relaxed) {
            self.journal.record(db, &key, None, "file", true);
        }
        self.listeners
            .send(change_line(db, Some(&key), ours.flatten().as_deref()));
    }
}

/// The SSE stream: whatever the listeners get, as it comes.
struct Stream(mpsc::UnboundedReceiver<Bytes>);

impl hyper::body::Body for Stream {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
        self.0
            .poll_recv(cx)
            .map(|line| line.map(|b| Ok(Frame::data(b))))
    }
}

fn respond(status: u16, body: Option<&Value>, extra: &[(&str, String)]) -> Response<Body> {
    let payload = body.map(Value::to_string).unwrap_or_default();
    let mut res = Response::builder()
        .status(StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR))
        .header("content-type", "application/json; charset=utf-8")
        .header("access-control-allow-origin", "*")
        .header(
            "access-control-allow-headers",
            "authorization, content-type, x-chordwright-client, x-chordwright-user, if-match, if-none-match",
        )
        .header("access-control-expose-headers", "etag")
        .header("access-control-allow-methods", "GET, PUT, POST, DELETE, OPTIONS")
        .header("cache-control", "no-store");
    for (name, value) in extra {
        res = res.header(*name, value.as_str());
    }
    res.body(Full::new(Bytes::from(payload)).boxed())
        .expect("valid response")
}

pub(crate) fn send(status: u16, body: Value) -> Response<Body> {
    respond(status, Some(&body), &[])
}

pub(crate) fn error(status: u16, message: &str) -> Response<Body> {
    send(status, json!({ "error": message }))
}

fn answer(a: Answer) -> Response<Body> {
    send(a.status, a.body)
}

fn header(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned())
}

/// The name the app sends with its writes. Encoded by the client, because a
/// header only carries Latin-1 and people are called Jürgen.
fn user_of(headers: &HeaderMap) -> Option<String> {
    let raw = header(headers, "x-chordwright-user").filter(|r| !r.is_empty())?;
    Some(decode_component(&raw).unwrap_or(raw))
}

/// `If-Match: "abc"` → abc, `If-None-Match: *` → must not exist, neither → no condition.
fn expected_revision(headers: &HeaderMap) -> Expect {
    if let Some(m) = header(headers, "if-match")
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty())
    {
        let m = m.strip_prefix("W/").unwrap_or(&m);
        let m = m.strip_prefix('"').unwrap_or(m);
        return Expect::Rev(Some(m.strip_suffix('"').unwrap_or(m).to_string()));
    }
    if header(headers, "if-none-match").is_some_and(|m| m.trim() == "*") {
        return Expect::Rev(None);
    }
    Expect::Any
}

/// Runs the file work off the async threads.
async fn blocking<T: Send + 'static>(
    s: &Arc<Shared>,
    work: impl FnOnce(&Shared) -> T + Send + 'static,
) -> T {
    let s = s.clone();
    tokio::task::spawn_blocking(move || work(&s))
        .await
        .expect("file work panicked")
}

/// What `handle` books for a request once it is answered (usage.rs).
#[derive(Default)]
struct Seen {
    caller: Option<Caller>,
    kind: &'static str,
    name: Option<String>,
    client: Option<String>,
}

pub async fn handle(s: Arc<Shared>, req: Request<Incoming>) -> Result<Response<Body>, Infallible> {
    let start = Instant::now();
    let bytes_in = header(req.headers(), "content-length")
        .and_then(|n| n.parse::<u64>().ok())
        .unwrap_or(0);
    let mut seen = Seen::default();
    let res = route(s.clone(), req, &mut seen).await;
    if let Some(caller) = &seen.caller {
        let bytes_out = res.body().size_hint().exact().unwrap_or(0);
        s.usage.record(
            caller,
            seen.name.as_deref(),
            seen.client.as_deref(),
            seen.kind,
            start.elapsed().as_micros() as u64,
            bytes_in + bytes_out,
        );
    }
    Ok(res)
}

/// Eine selbst angelegte Bibliothek hat eine Grenze: Was sie darüber brächte,
/// wird nicht angenommen. Die Verwaltung (aufräumen) geht immer, nur neue
/// Sicherungen nicht: Sie liegen im Ordner und werden von Hand nie ausgedünnt.
fn over_quota(
    s: &Shared,
    part: Option<&str>,
    area: Option<&str>,
    method: &Method,
    headers: &hyper::HeaderMap,
) -> Option<Response<Body>> {
    let quota = s.quota.load(Ordering::Relaxed);
    let tidying = part == Some("admin") && area != Some("backups");
    if quota == 0 || tidying || (method != Method::PUT && method != Method::POST) {
        return None;
    }
    let length = header(headers, "content-length").and_then(|n| n.parse::<u64>().ok());
    // Ohne Längenangabe ließe sich eine große Aufnahme nicht vorher prüfen.
    if length.is_none() && part == Some("audio") {
        return Some(error(411, "length required"));
    }
    (disk_use(&s.root).saturating_add(length.unwrap_or(0)) > quota)
        .then(|| error(507, "library is full"))
}

fn disk_use(dir: &std::path::Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => disk_use(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map_or(0, |m| m.len()),
            _ => 0,
        })
        .sum()
}

/// What a request to `/api/<part>` is for, in the usage figures.
fn kind_of(part: Option<&str>, method: &Method) -> &'static str {
    match part {
        Some("events") => "live",
        Some("health" | "time") => "check",
        Some("stage") => "stage",
        Some("assistant") => "assistant",
        Some("churchtools" | "services") if method == Method::GET => "read",
        Some("churchtools" | "services") => "write",
        Some("backups") => "backups",
        Some("audio") if method == Method::GET || method == Method::HEAD => "read",
        Some("audio") => "write",
        Some("proposals" | "messages") if method == Method::GET => "read",
        Some("proposals" | "messages") => "write",
        Some("band" | "changes" | "admin") => "read",
        _ if method == Method::GET || method == Method::HEAD => "read",
        _ => "write",
    }
}

async fn route(s: Arc<Shared>, req: Request<Incoming>, seen: &mut Seen) -> Response<Body> {
    // Chrome asks before a public page may reach a private address (Private
    // Network Access); this header is the server's yes.
    if req.method() == Method::OPTIONS {
        return respond(
            204,
            None,
            &[("access-control-allow-private-network", "true".into())],
        );
    }
    let path = req.uri().path().to_string();
    let query = parse_query(req.uri().query().unwrap_or(""));
    let param = |name: &str| {
        query
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
    };
    let parts: Vec<String> = path
        .split('/')
        .filter(|p| !p.is_empty())
        .map(String::from)
        .collect();
    let part = |i: usize| parts.get(i).map(String::as_str);
    let method = req.method().clone();

    // The certificate authority, for a device to install once. Public, like
    // /api/health: a CA certificate is not a secret.
    if let Some(der) = s
        .ca_der
        .as_ref()
        .filter(|_| method == Method::GET && path == "/ca.crt")
    {
        return Response::builder()
            .status(200)
            .header("content-type", "application/x-x509-ca-cert")
            .header(
                "content-disposition",
                "attachment; filename=\"chordwright-ca.crt\"",
            )
            .header("cache-control", "no-store")
            .body(Full::new(Bytes::from(der.clone())).boxed())
            .expect("valid response");
    }
    if !s.stage_only && method == Method::GET && path == "/admin" {
        return Response::builder()
            .status(200)
            .header("content-type", "text/html; charset=utf-8")
            .header("cache-control", "no-store")
            .header("x-frame-options", "DENY")
            .header("referrer-policy", "no-referrer")
            .header("content-security-policy", "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src blob:; connect-src 'self'; base-uri 'none'; form-action 'none'")
            .body(Full::new(Bytes::from(crate::admin::PAGE)).boxed())
            .expect("valid response");
    }
    if !s.stage_only
        && (method == Method::GET || method == Method::HEAD)
        && (path == "/datenschutz" || path == "/impressum" || path == "/nutzungshinweise")
    {
        let base = s.id.as_ref().map(|i| format!("/i/{i}")).unwrap_or_default();
        let d = s.legal.get();
        let html = if path == "/datenschutz" {
            crate::legal::privacy(&d, &base)
        } else if path == "/nutzungshinweise" {
            crate::legal::terms(&d, &base)
        } else {
            crate::legal::imprint(&d, &base)
        };
        return Response::builder()
            .status(200)
            .header("content-type", "text/html; charset=utf-8")
            .header("cache-control", "no-store")
            .header("x-frame-options", "DENY")
            .header("referrer-policy", "no-referrer")
            .header("content-security-policy", "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'")
            .body(Full::new(Bytes::from(html)).boxed())
            .expect("valid response");
    }
    if !s.stage_only
        && s.id.is_none()
        && (method == Method::GET || method == Method::HEAD)
        && (path == "/signup" || path == "/bibliothek-bedingungen")
    {
        let d = s.legal.get();
        let html = if path == "/signup" {
            crate::legal::signup_page(&d)
        } else {
            crate::legal::hosting_terms(&d, s.signup.quota_mb())
        };
        return Response::builder()
            .status(200)
            .header("content-type", "text/html; charset=utf-8")
            .header("cache-control", "no-store")
            .header("x-frame-options", "DENY")
            .header("referrer-policy", "no-referrer")
            .header("content-security-policy", "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'")
            .body(Full::new(Bytes::from(html)).boxed())
            .expect("valid response");
    }
    if !s.stage_only && method == Method::GET && path == "/join" {
        return Response::builder()
            .status(200)
            .header("content-type", "text/html; charset=utf-8")
            .header("cache-control", "no-store")
            .header("x-frame-options", "DENY")
            .header("referrer-policy", "no-referrer")
            .header("content-security-policy", "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; base-uri 'none'; form-action 'none'")
            .body(Full::new(Bytes::from(crate::manage::JOIN_PAGE)).boxed())
            .expect("valid response");
    }
    if !s.stage_only && (path == "/admin/panel" || path.starts_with("/admin/panel/")) {
        return panel(req, &path).await;
    }
    if part(0) != Some("api") {
        let page = s
            .site
            .as_ref()
            .filter(|_| method == Method::GET || method == Method::HEAD)
            .and_then(|site| site::respond(site, &path, method == Method::HEAD));
        return page.unwrap_or_else(|| error(404, "not found"));
    }
    let given = header(req.headers(), "authorization")
        .and_then(|h| h.strip_prefix("Bearer ").map(String::from))
        .or_else(|| param("token"))
        .unwrap_or_default();
    seen.kind = kind_of(part(1), &method);
    seen.name = user_of(req.headers());
    seen.client = header(req.headers(), "x-chordwright-client").or_else(|| param("client"));
    let caller = |access: &Access| match access {
        Access::Member(m) => Caller::Member(m.id.clone(), m.name.clone()),
        Access::Owner if s.token.is_empty() || given == s.token => Caller::Owner,
        Access::Owner => Caller::Guest,
    };
    if part(1) == Some("health") {
        let mut health = json!({
                "ok": true,
                "databases": DATABASES,
                "dir": s.root.to_string_lossy(),
                "watching": s.listeners.count(),
                "revisions": true,
                "backups": true,
                "changes": true,
                "stage": true,
                "stageNudge": true,
                "pairing": s.pairing.is_some(),
                "proposals": true,
                "messages": true,
                "audio": true,
                "assistant": s.desk.config().is_some(),
                "churchtools": s.churchtools().is_some(),
                "services": s.service_infos(),
        });
        // Only the stage: no library behind this token, and nothing that
        // would make an app look for one.
        if s.stage_only {
            for flag in [
                "revisions",
                "backups",
                "changes",
                "proposals",
                "messages",
                "audio",
                "assistant",
                "churchtools",
            ] {
                health[flag] = json!(false);
            }
            health["databases"] = json!([]);
            health["services"] = json!([]);
            health["stageOnly"] = json!(true);
            if let Some(o) = health.as_object_mut() {
                o.remove("dir");
            }
        }
        // With a token, what it may do — so a musician's app knows who it is
        // and what not to write.
        if !given.is_empty() {
            if let Ok(Some(who)) = s.access(&given) {
                seen.caller = Some(caller(&who));
            }
            health["access"] = match s.access(&given) {
                Ok(Some(Access::Owner)) => json!("owner"),
                Ok(Some(Access::Member(m))) => {
                    health["member"] = public(&m);
                    health["until"] = json!(m.until);
                    json!("member")
                }
                Ok(None) => json!("none"),
                Err(()) => json!("expired"),
            };
            if let (Some(_), Ok(Some(who))) = (s.desk.config(), s.access(&given)) {
                health["assistantQuota"] = s.desk.quota(&s.asker(&who));
            }
        }
        // Push: the relay and the id a device binds its handle to. Until the
        // relay has signed us up, nothing — the sign-up runs on its own.
        if let Some(relay) = s.push.relay() {
            match s.push.server_id() {
                Some(id) => health["push"] = json!({ "relay": relay, "serverId": id }),
                None => {
                    let s = s.clone();
                    tokio::spawn(async move { push::ensure_account(&s).await });
                }
            }
        }
        return send(200, health);
    }
    if part(1) == Some("pair") && parts.len() == 2 {
        return pair(&s, req).await;
    }
    // Whoever scans an invitation has no token yet; the code is what counts.
    if part(1) == Some("join") && !s.stage_only {
        return crate::manage::join(&s, req, &parts[2..], &query).await;
    }
    // Wer mit einem Einladungscode eine Bibliothek anlegt, hat noch keinen Token.
    if part(1) == Some("signup") && parts.len() == 2 && !s.stage_only {
        return crate::manage::signup(&s, req).await;
    }
    let access = match s.access(&given) {
        Ok(Some(who)) => who,
        denied => {
            seen.caller = Some(Caller::Denied);
            seen.kind = "denied";
            // Into the log, for the admin page — at most one line in 5 s, so
            // someone guessing tokens does not wash out everything else.
            static LAST: AtomicI64 = AtomicI64::new(0);
            let now = now_ms();
            if now - LAST.load(Ordering::Relaxed) > 5_000 {
                LAST.store(now, Ordering::Relaxed);
                let from = header(req.headers(), "x-forwarded-for").unwrap_or_else(|| "?".into());
                crate::shout!(
                    "Abgewiesen ({}): {method} {path} von {from}",
                    if denied.is_err() {
                        "abgelaufen"
                    } else {
                        "falscher Token"
                    }
                );
            }
            return error(
                401,
                if denied.is_err() {
                    "expired"
                } else {
                    "unauthorised"
                },
            );
        }
    };
    seen.caller = Some(caller(&access));
    let read_only = || error(403, "read only");
    if s.stage_only && !matches!(part(1), Some("events" | "time" | "stage")) {
        return error(404, "stage only");
    }

    if let Some(full) = over_quota(&s, part(1), part(2), &method, req.headers()) {
        return full;
    }

    match part(1) {
        Some("events") => {
            let rx = s.listeners.add(access.member());
            return Response::builder()
                .status(200)
                .header("content-type", "text/event-stream")
                .header("cache-control", "no-store")
                .header("access-control-allow-origin", "*")
                .body(BodyExt::boxed(Stream(rx)))
                .expect("valid response");
        }
        Some("time") if parts.len() == 2 && method == Method::GET => {
            return send(200, json!({ "now": now_ms() }))
        }
        Some("stage") => return stage(&s, req, &parts[2..]).await,
        // The backups, under the admin path too: a cloud session whose token
        // only reaches /api/admin/ can take and fetch them the same way.
        Some("admin") if part(2) == Some("backups") => {
            if access != Access::Owner || s.token.is_empty() || given != s.token {
                return error(403, "owner only");
            }
            return backups(&s, req, &parts[3..]).await;
        }
        // The recordings: what lies in audio/, and clearing it out.
        Some("admin") if part(2) == Some("audio") => {
            if access != Access::Owner || s.token.is_empty() || given != s.token {
                return error(403, "owner only");
            }
            return match (method.clone(), parts.len()) {
                (Method::GET, 3) => send(200, crate::audio::list(&s.root, &s.store)),
                (Method::DELETE, 4) => {
                    crate::audio::remove(&s.root, &s.store, &parts[3], param("force").is_some())
                }
                (_, 3 | 4) => error(405, "method not allowed"),
                _ => error(404, "not found"),
            };
        }
        Some("admin") if part(2) == Some("session") && parts.len() == 3 => {
            if access != Access::Owner || s.token.is_empty() || given != s.token {
                return error(403, "owner only");
            }
            let https = header(req.headers(), "x-forwarded-proto").as_deref() == Some("https")
                || s.ca_der.is_some();
            let secure = if https { "; Secure" } else { "" };
            let base = format!("Path=/admin/panel; HttpOnly; SameSite=Strict{secure}");
            return match (
                method.clone(),
                crate::admin::panel_for(&given),
                crate::admin::panel_cookie(),
            ) {
                (Method::POST, Some(_), Some(value)) => respond(
                    200,
                    Some(&json!({ "panel": "/admin/panel/" })),
                    &[(
                        "set-cookie",
                        format!(
                            "{}={value}; Max-Age=43200; {base}",
                            crate::admin::PANEL_COOKIE
                        ),
                    )],
                ),
                (Method::POST, _, _) => error(404, "no panel here"),
                (Method::DELETE, _, _) => respond(
                    204,
                    None,
                    &[(
                        "set-cookie",
                        format!("{}=; Max-Age=0; {base}", crate::admin::PANEL_COOKIE),
                    )],
                ),
                _ => error(405, "method not allowed"),
            };
        }
        // The feedback inbox: only for the owner of the server itself.
        Some("admin") if part(2) == Some("feedback") => {
            if access != Access::Owner || s.token.is_empty() || given != s.token || s.id.is_some() {
                return error(403, "owner of the server only");
            }
            let id = match parts.len() {
                3 => None,
                4 => match parts[3].parse::<u32>() {
                    Ok(id) => Some(id),
                    Err(_) => return error(404, "not found"),
                },
                _ => return error(404, "not found"),
            };
            let allowed = match id {
                None => method == Method::GET,
                Some(_) => method == Method::POST || method == Method::DELETE,
            };
            if !allowed {
                return error(405, "method not allowed");
            }
            let limited = http_body_util::Limited::new(req.into_body(), 16 << 10);
            let Ok(body) = limited.collect().await else {
                return error(413, "too large");
            };
            let (code, answer) = crate::feedback::forward(method, id, body.to_bytes()).await;
            return send(code, answer);
        }
        // The AI mode's service (key, password, limits, usage): the same owner.
        Some("admin") if part(2) == Some("ai") && parts.len() == 3 => {
            if access != Access::Owner || s.token.is_empty() || given != s.token || s.id.is_some() {
                return error(403, "owner of the server only");
            }
            if method != Method::GET && method != Method::POST {
                return error(405, "method not allowed");
            }
            let limited = http_body_util::Limited::new(req.into_body(), 4 << 10);
            let Ok(body) = limited.collect().await else {
                return error(413, "too large");
            };
            let (code, answer) = crate::ai_mode::forward(method, body.to_bytes()).await;
            return send(code, answer);
        }
        // Libraries and the band: for whoever holds this library's token.
        Some("admin")
            if matches!(
                part(2),
                Some("members" | "join" | "libraries" | "qr" | "legal" | "signup" | "account")
            ) =>
        {
            if access != Access::Owner || s.token.is_empty() || given != s.token {
                return error(403, "owner only");
            }
            return crate::manage::admin(&s, req, &parts[2..]).await;
        }
        Some("admin") if parts.len() == 3 && (method == Method::GET || method == Method::POST) => {
            // Only the owner's own token: not a musician, not a paired
            // browser, and never when the library has none.
            if access != Access::Owner || s.token.is_empty() || given != s.token {
                return error(403, "owner only");
            }
            // The server itself (restart, update, its log) is for the owner of
            // the main library, not for whoever runs one of the others.
            if s.id.is_some() && matches!(part(2), Some("restart" | "update" | "log")) {
                return error(403, "owner of the server only");
            }
            return match part(2) {
                Some("restart") if method == Method::POST => {
                    if !crate::admin::restartable() {
                        return error(
                            409,
                            "Neustart geht hier nicht (nur im Container auf dem VPS).",
                        );
                    }
                    crate::say!("Neustart über die Verwaltung");
                    tokio::spawn(async {
                        tokio::time::sleep(Duration::from_millis(500)).await;
                        std::process::exit(0);
                    });
                    send(202, json!({ "restarting": true }))
                }
                Some("update") if method == Method::POST => {
                    let (code, body) = crate::admin::request_update().await;
                    send(code, body)
                }
                _ if method == Method::POST => error(404, "unknown admin call"),
                Some("status") => {
                    let https = header(req.headers(), "x-forwarded-proto").as_deref()
                        == Some("https")
                        || s.ca_der.is_some();
                    let mut st = crate::admin::status(&s, https, s.started);
                    st["panel"] = json!(crate::admin::panel_for(&given).is_some());
                    st["restartable"] = json!(crate::admin::restartable() && s.id.is_none());
                    st["scope"] = json!(if s.id.is_some() { "library" } else { "server" });
                    st["libraryId"] = json!(s.id);
                    st["feedback"] = json!(s.id.is_none() && crate::feedback::configured());
                    st["ai"] = json!(s.id.is_none() && crate::ai_mode::configured());
                    st["legalFilled"] = json!(s.legal.is_filled());
                    st["libraryName"] = json!(s
                        .id
                        .as_deref()
                        .and_then(|id| crate::directory::directory()?.library_name(id)));
                    st["directory"] = json!(crate::directory::directory().is_some());
                    st["hosted"] = json!(s.id.as_deref().is_some_and(|id| {
                        crate::directory::directory().is_some_and(|d| d.is_hosted(id))
                    }));
                    send(200, st)
                }
                Some("update") => send(200, crate::admin::update_with_job().await),
                Some("log") => {
                    let limit = param("limit")
                        .and_then(|l| l.trim().parse::<usize>().ok())
                        .unwrap_or(300)
                        .clamp(1, 1000);
                    let members = s.members();
                    let mut hide: Vec<&str> = vec![s.token.as_str()];
                    hide.extend(members.iter().map(|m| m.token.as_str()));
                    send(200, json!({ "lines": crate::log::recent(limit, &hide) }))
                }
                Some("changes") => {
                    let limit = param("limit")
                        .and_then(|l| l.trim().parse::<usize>().ok())
                        .unwrap_or(100)
                        .clamp(1, 500);
                    send(200, json!({ "changes": s.journal.recent(limit) }))
                }
                _ => error(404, "unknown admin call"),
            };
        }
        Some("band") if parts.len() == 2 && method == Method::GET => {
            let roles: Vec<Value> = ROLES
                .iter()
                .map(|(l, name)| json!({ "id": l, "name": name }))
                .collect();
            return send(
                200,
                json!({
                    "roles": roles,
                    "members": roster(&s.members()),
                    "me": access.member().map(|m| m.id.clone()),
                }),
            );
        }
        Some("assistant") if parts.len() == 2 && method == Method::POST => {
            let who = s.asker(&access);
            let limited = http_body_util::Limited::new(req.into_body(), 8 << 20);
            let body = match limited.collect().await {
                Ok(b) => serde_json::from_slice::<Value>(&b.to_bytes()).unwrap_or(Value::Null),
                Err(_) => return error(413, "too large"),
            };
            return match assistant::ask(s.desk.clone(), who, body).await {
                Ok(reply) => send(200, reply),
                Err(no) => send(no.status, no.body),
            };
        }
        Some("assistant") => return error(405, "method not allowed"),
        Some("services") if parts.len() == 2 && method == Method::GET => {
            return send(200, json!({ "services": s.service_infos() }));
        }
        Some("services" | "churchtools") if method == Method::GET => {
            let members = s.members();
            let answer = if parts[1] == churchtools::ID {
                churchtools::legacy(
                    s.churchtools().map(|c| c.as_ref().clone()),
                    &members,
                    access.member(),
                    &parts[2..],
                    &query,
                )
                .await
            } else {
                services::answer(
                    s.service(parts.get(2).map(String::as_str).unwrap_or("")),
                    &members,
                    access.member(),
                    &parts[3..],
                    &query,
                )
                .await
            };
            return match answer {
                Ok(services::Answer::Json(v)) => send(200, v),
                Ok(services::Answer::File(services::File { content_type, body })) => {
                    Response::builder()
                        .status(200)
                        .header("content-type", content_type)
                        .header("access-control-allow-origin", "*")
                        .header("cache-control", "no-store")
                        .body(Full::new(body).boxed())
                        .expect("valid response")
                }
                Err(no) => send(no.status, no.body),
            };
        }
        Some("services" | "churchtools") if method == Method::POST => {
            let limited = http_body_util::Limited::new(req.into_body(), 1 << 20);
            let body = match limited.collect().await {
                Ok(b) => serde_json::from_slice::<Value>(&b.to_bytes()).unwrap_or(Value::Null),
                Err(_) => return error(413, "too large"),
            };
            let answer = if parts[1] == churchtools::ID {
                churchtools::legacy_write(s.churchtools(), access.member(), &parts[2..], &body)
                    .await
            } else {
                let id = parts.get(2).map(String::as_str).unwrap_or("");
                let rest = parts.get(3..).unwrap_or_default();
                services::write(s.service(id), access.member(), rest, &body).await
            };
            return match answer {
                Ok(v) => send(200, v),
                Err(no) => send(no.status, no.body),
            };
        }
        Some("services" | "churchtools") => return error(405, "method not allowed"),
        Some("proposals") => return proposals_route(&s, req, &parts[2..], &access).await,
        Some("messages") => return messages_route(&s, req, &parts[2..], &access).await,
        Some("push") => return push_route(&s, req, &parts[2..], &access).await,
        Some("audio") => {
            // Whoever may change songs may add their recordings.
            let may_upload = access
                .member()
                .is_none_or(|m| m.may_write("library", "audio", false));
            let (head, body) = req.into_parts();
            return crate::audio::route(
                &s.root,
                &head.method,
                &head.headers,
                param("ext"),
                body,
                &parts[2..],
                may_upload,
            )
            .await;
        }
        Some("backups") if access.member().is_some() => return read_only(),
        Some("backups") => return backups(&s, req, &parts[2..]).await,
        Some("changes") if parts.len() == 2 && method == Method::GET => {
            let (db, key) = (param("db"), param("key"));
            if db.is_some() || key.is_some() {
                let (db, key) = (db.unwrap_or_default(), key.unwrap_or_default());
                if !is_database(&db) || !is_valid_key(&key) {
                    return error(400, "bad db or key");
                }
                return send(200, json!({ "change": s.journal.of(&db, &key) }));
            }
            let limit = param("limit")
                .map(|l| l.trim().parse::<f64>().unwrap_or(f64::NAN))
                .filter(|l| l.is_finite() && *l != 0.0)
                .unwrap_or(50.0)
                .clamp(1.0, 500.0);
            return send(200, json!({ "changes": s.journal.recent(limit as usize) }));
        }
        _ => {}
    }

    let db = part(1).unwrap_or_default().to_string();
    if !is_database(&db) {
        return error(404, "unknown database");
    }
    if parts.len() == 2 && method == Method::GET {
        if param("revs").as_deref() == Some("1") {
            let body = blocking(&s, move |s| {
                let (records, revs) = s.store.read_all_versioned(&db);
                json!({ "records": records, "revs": revs, "changes": s.journal.for_db(&db) })
            })
            .await;
            return send(200, body);
        }
        let records = blocking(&s, move |s| s.store.read_all_versioned(&db).0).await;
        return send(200, Value::Object(records));
    }
    if part(2) != Some("record") || parts.len() != 4 {
        return error(404, "not found");
    }
    let Some(key) = decode_component(&parts[3]).filter(|k| is_valid_key(k)) else {
        return error(400, "bad key");
    };
    let client = header(req.headers(), "x-chordwright-client");

    if method == Method::GET {
        let quiet = query.iter().any(|(k, _)| k == "quiet");
        let (db2, key2) = (db.clone(), key.clone());
        let read = blocking(&s, move |s| s.store.read_versioned(&db2, &key2)).await;
        // The last change goes along either way: a removed record was removed by someone.
        let change = s.journal.of(&db, &key);
        return match read.value {
            Some(value) => {
                let rev = read.rev.unwrap_or_default();
                respond(
                    200,
                    Some(&json!({ "value": value, "rev": rev, "change": change })),
                    &[("etag", format!("\"{rev}\""))],
                )
            }
            // A miss is an answer, not an error — but a browser logs every 404
            // in red, and an app asks for a dozen records nobody has set yet.
            None if quiet => send(
                200,
                json!({ "value": null, "rev": null, "change": change, "missing": true }),
            ),
            None => send(
                404,
                json!({ "error": "no such record", "rev": null, "change": change }),
            ),
        };
    }

    // A musician writes their own answers, and what `can` allows.
    let mut arrangements_only: Option<Member> = None;
    if let (true, Some(m)) = (
        method == Method::PUT || method == Method::DELETE,
        access.member(),
    ) {
        if !m.may_write(&db, &key, method == Method::DELETE) {
            // Below `All`: their own arrangements and the standard ones they
            // were given, nothing else of the record (`may_write_arrangements`).
            if !(method == Method::PUT && db == "user" && key == "songSettings") {
                return read_only();
            }
            arrangements_only = Some(m.clone());
        }
    }
    let guard_index = access.member().is_some() && db == "library" && key == "index";
    if method == Method::PUT || method == Method::DELETE {
        let stamp = format!("{db}/{key}");
        s.self_writes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(stamp.clone(), (client.clone(), Instant::now()));
        let expect = expected_revision(req.headers());
        // A musician writes under their own name, whatever the app sends.
        let by = match access.member() {
            Some(m) => Some(m.name.clone()),
            None => user_of(req.headers()),
        };
        let put = method == Method::PUT;
        let value = if put {
            match req.into_body().collect().await {
                Ok(body) => String::from_utf8_lossy(&body.to_bytes()).into_owned(),
                Err(e) => return error(400, &e.to_string()),
            }
        } else {
            String::new()
        };
        let (db2, key2) = (db.clone(), key.clone());
        if let Some(m) = arrangements_only {
            let (new, db3, key3) = (value.clone(), db.clone(), key.clone());
            let ok = blocking(&s, move |s| {
                let before = s.store.read_versioned(&db3, &key3).value;
                m.may_write_arrangements(before.as_deref(), &new)
            })
            .await;
            if !ok {
                s.self_writes
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&stamp);
                return read_only();
            }
        }
        if guard_index {
            let (new, db3, key3) = (value.clone(), db.clone(), key.clone());
            let drops = blocking(&s, move |s| {
                let before = s
                    .store
                    .read_versioned(&db3, &key3)
                    .value
                    .unwrap_or_default();
                drops_songs(&before, &new)
            })
            .await;
            if drops {
                s.self_writes
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&stamp);
                return read_only();
            }
        }
        let result = blocking(&s, move |s| {
            if put {
                s.store.write(&db2, &key2, &value, expect)
            } else {
                s.store.remove(&db2, &key2, expect)
            }
        })
        .await;
        return match result {
            Ok(Outcome::Conflict(current)) => {
                s.self_writes
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&stamp);
                send(412, json!({ "value": current.value, "rev": current.rev }))
            }
            Ok(Outcome::Done { rev, before, after }) => {
                if db == "user" && (key == "lineups" || key == "setlists") {
                    let by = access
                        .member()
                        .map_or("owner".to_string(), |m| m.id.clone());
                    let (b, a, k) = (before.clone(), after.clone(), key.clone());
                    let notes = blocking(&s, move |s| {
                        let today = push::today();
                        let read = |key: &str| {
                            s.store
                                .read_versioned("user", key)
                                .value
                                .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                                .map(|v| match v {
                                    Value::Object(mut m) if m.contains_key("data") => {
                                        m.remove("data").unwrap_or(Value::Null)
                                    }
                                    other => other,
                                })
                                .unwrap_or(Value::Null)
                        };
                        if k == "lineups" {
                            push::after_lineups(
                                b.as_deref(),
                                a.as_deref(),
                                &read("setlists"),
                                &by,
                                &today,
                            )
                        } else {
                            let answered = |member: &str, day: &str| {
                                !read(&format!("availability.{member}"))[day].is_null()
                            };
                            push::after_setlists(
                                b.as_deref(),
                                a.as_deref(),
                                &read("lineups"),
                                &s.members(),
                                &answered,
                                &by,
                                &today,
                            )
                        }
                    })
                    .await;
                    push::notify(&s, notes);
                }
                let titles = std::cell::OnceCell::new();
                let title = |id: &str| {
                    titles
                        .get_or_init(|| s.store.song_titles())
                        .get(id)
                        .cloned()
                };
                let describe = |b: Option<&str>, a: Option<&str>| {
                    crate::describe::change(&db, &key, b, a, &title)
                };
                s.journal.record_write(
                    &db,
                    &key,
                    by.as_deref(),
                    if put { "write" } else { "remove" },
                    Written {
                        before,
                        after,
                        describe: &describe,
                    },
                );
                s.listeners
                    .send(change_line(&db, Some(&key), client.as_deref()));
                let etag: Vec<(&str, String)> = rev
                    .map(|r| ("etag", format!("\"{r}\"")))
                    .into_iter()
                    .collect();
                respond(204, None, &etag)
            }
            Err(e) => {
                crate::shout!("{e}");
                error(500, &e)
            }
        };
    }
    error(405, "method not allowed")
}

async fn pair(s: &Arc<Shared>, req: Request<Incoming>) -> Response<Body> {
    let Some(pairing) = s.pairing.as_ref() else {
        return error(404, "pairing is off");
    };
    if req.method() != Method::POST {
        return error(405, "method not allowed");
    }
    let body = match req.into_body().collect().await {
        Ok(b) => serde_json::from_slice::<Value>(&b.to_bytes()).unwrap_or(Value::Null),
        Err(e) => return error(400, &e.to_string()),
    };
    let code = body.get("code").and_then(Value::as_str).unwrap_or("");
    match pairing.attempt(&s.token, code) {
        Attempt::Paired(token) => send(200, json!({ "token": token })),
        Attempt::Wrong => error(403, "wrong code"),
        Attempt::Locked(wait) => respond(
            429,
            Some(&json!({ "error": "too many wrong codes", "retryAfter": wait.as_secs() + 1 })),
            &[("retry-after", (wait.as_secs() + 1).to_string())],
        ),
    }
}

async fn stage(s: &Arc<Shared>, req: Request<Incoming>, rest: &[String]) -> Response<Body> {
    let method = req.method().clone();
    if rest.is_empty() {
        return if method == Method::GET {
            send(200, json!({ "now": now_ms(), "rooms": s.stage.list() }))
        } else {
            error(405, "method not allowed")
        };
    }
    let Some(room) = decode_component(&rest[0]).and_then(|r| clean_room(&r)) else {
        return error(400, "bad room");
    };
    let client = header(req.headers(), "x-chordwright-client");
    let user = user_of(req.headers());

    let mut body = json!({});
    if method == Method::PUT || method == Method::POST {
        let raw = match req.into_body().collect().await {
            Ok(b) => String::from_utf8_lossy(&b.to_bytes()).into_owned(),
            Err(e) => return error(400, &e.to_string()),
        };
        if !raw.is_empty() {
            match serde_json::from_str::<Value>(&raw) {
                Ok(v) if v.is_object() || v.is_array() => body = v,
                Ok(_) => return error(400, "body must be an object"),
                Err(_) => return error(400, "body is not JSON"),
            }
        }
    }
    // `body.name ?? userOf(req)`: a name in the body wins, even one that is no string.
    let name = match body.get("name") {
        None | Some(Value::Null) => user,
        Some(v) => v.as_str().map(String::from),
    };
    let (c, n) = (client.as_deref(), name.as_deref());

    match (rest.get(1).map(String::as_str), rest.len()) {
        (None, 1) if method == Method::GET => send(200, s.stage.read(&room)),
        (None, 1) if method == Method::PUT => answer(s.stage.publish(&room, c, body.get("state"))),
        (None, 1) => error(405, "method not allowed"),
        (Some("lead"), 2) if method == Method::POST => {
            answer(
                s.stage
                    .lead(&room, c, n, body.get("force") == Some(&Value::Bool(true))),
            )
        }
        (Some("lead"), 2) if method == Method::DELETE => answer(s.stage.release(&room, c)),
        (Some("here"), 2) if method == Method::POST => answer(s.stage.here(
            &room,
            c,
            n,
            body.get("attached") != Some(&Value::Bool(false)),
        )),
        (Some("here"), 2) if method == Method::DELETE => answer(s.stage.leave(&room, c)),
        (Some("nudge"), 2) if method == Method::POST => {
            answer(s.stage.nudge(&room, c, n, body.get("state")))
        }
        (Some("lead" | "here" | "nudge"), 2) => error(405, "method not allowed"),
        _ => error(404, "not found"),
    }
}

async fn backups(s: &Arc<Shared>, req: Request<Incoming>, rest: &[String]) -> Response<Body> {
    let method = req.method().clone();
    let fail = |e: std::io::Error| {
        crate::shout!("{e}");
        error(500, &e.to_string())
    };
    if rest.is_empty() && method == Method::GET {
        let all = blocking(s, |s| s.backups.list()).await;
        return send(
            200,
            json!({ "backups": all, "everyHours": number(s.backup_every), "keep": s.backup_keep }),
        );
    }
    if rest.is_empty() && method == Method::POST {
        return match blocking(s, |s| s.backups.create("manual")).await {
            Ok(entry) => {
                crate::say!(
                    "Backup {} (manual): {} songs, {} sets",
                    entry.id,
                    entry.songs,
                    entry.sets
                );
                send(201, json!(entry))
            }
            Err(e) => fail(e),
        };
    }
    if rest.len() == 2 && rest[1] == "restore" && method == Method::POST {
        let id = decode_component(&rest[0]).unwrap_or_default();
        s.restoring_until.store(i64::MAX, Ordering::Relaxed);
        let result = blocking(s, move |s| s.backups.restore(&id)).await;
        // The watcher reports a little after the write; give it that long.
        s.restoring_until.store(now_ms() + 2_000, Ordering::Relaxed);
        let restored = match result {
            Ok(Some(r)) => r,
            Ok(None) => return error(404, "no such backup"),
            Err(e) => return fail(e),
        };
        let by = user_of(req.headers());
        for path in &restored.changed {
            if let Some((db, key)) = key_for_path(path) {
                s.journal.record(db, &key, by.as_deref(), "restore", false);
            }
        }
        s.journal
            .record("*", &restored.restored.id, by.as_deref(), "restore", true);
        crate::say!(
            "Restored backup {}; what was there before is backup {}",
            restored.restored.id,
            restored.safety.id
        );
        // The watcher reports every file on its own; this tells each app that
        // the whole database moved, so it reads it again in one go.
        let client = header(req.headers(), "x-chordwright-client");
        for db in DATABASES {
            s.listeners.send(change_line(db, None, client.as_deref()));
        }
        return send(200, json!(restored));
    }
    if rest.len() == 2 && rest[1] == "zip" && method == Method::GET {
        let id = decode_component(&rest[0]).unwrap_or_default();
        let name = format!("chordwright-{id}.zip");
        return match blocking(s, move |s| s.backups.archive(&id)).await {
            Ok(Some(zip)) => Response::builder()
                .status(200)
                .header("content-type", "application/zip")
                .header(
                    "content-disposition",
                    format!("attachment; filename=\"{name}\""),
                )
                .header("access-control-allow-origin", "*")
                .header("cache-control", "no-store")
                .body(Full::new(Bytes::from(zip)).boxed())
                .expect("valid response"),
            Ok(None) => error(404, "no such backup"),
            Err(e) => fail(e),
        };
    }
    if rest.len() == 1 && method == Method::DELETE {
        let id = decode_component(&rest[0]).unwrap_or_default();
        return match blocking(s, move |s| s.backups.remove(&id)).await {
            Ok(true) => respond(204, None, &[]),
            Ok(false) => error(404, "no such backup"),
            Err(e) => fail(e),
        };
    }
    if rest.len() > 2 {
        error(404, "not found")
    } else {
        error(405, "method not allowed")
    }
}

/// `/admin/panel/…`: the add-on's web UI, for a browser with the admin
/// session cookie. The UI answers only this machine (panel.rs `allowed`), so
/// the server asks it on 127.0.0.1 and hands the answer back. Its links and
/// forms are relative (it is made for Home Assistant's ingress), so they stay
/// under this path.
async fn panel(req: Request<Incoming>, path: &str) -> Response<Body> {
    let cookies = header(req.headers(), "cookie").unwrap_or_default();
    let Some(port) = crate::admin::panel_by_cookie(&cookies) else {
        return Response::builder()
            .status(303)
            .header("location", "/admin")
            .header("cache-control", "no-store")
            .body(Full::new(Bytes::new()).boxed())
            .expect("valid response");
    };
    if path == "/admin/panel" {
        return Response::builder()
            .status(308)
            .header("location", "/admin/panel/")
            .body(Full::new(Bytes::new()).boxed())
            .expect("valid response");
    }
    if path != "/admin/panel/" {
        return error(404, "not found");
    }
    let method = req.method().clone();
    if method != Method::GET && method != Method::POST {
        return error(405, "method not allowed");
    }
    let query = req
        .uri()
        .query()
        .map(|q| format!("?{q}"))
        .unwrap_or_default();
    let content_type = header(req.headers(), "content-type");
    let limited = http_body_util::Limited::new(req.into_body(), 16 * 1024);
    let body = match limited.collect().await {
        Ok(b) => b.to_bytes(),
        Err(_) => return error(413, "too large"),
    };
    let mut ask = Request::builder().method(method);
    if let Some(ct) = content_type {
        ask = ask.header("content-type", ct);
    }
    let reply = match crate::outbound::fetch(
        &format!("http://127.0.0.1:{port}"),
        ask,
        &format!("/{query}"),
        body,
        Duration::from_secs(15),
        8 << 20,
    )
    .await
    {
        Ok(r) => r,
        Err(e) => return error(502, &format!("Web-UI antwortet nicht: {e}")),
    };
    let mut res = Response::builder()
        .status(StatusCode::from_u16(reply.status).unwrap_or(StatusCode::BAD_GATEWAY))
        .header("cache-control", "no-store")
        .header("x-frame-options", "DENY")
        .header("referrer-policy", "no-referrer");
    if let Some(ct) = reply.content_type {
        res = res.header("content-type", ct);
    }
    if let Some(location) = reply.location {
        res = res.header("location", location);
    }
    let html = reply.body.starts_with(b"<") || reply.body.windows(5).any(|w| w == b"<html");
    let mut out = reply.body.to_vec();
    if html {
        if let Some(at) = out.windows(7).rposition(|w| w == b"</body>") {
            let foot = crate::legal::footer("");
            out.splice(at..at, foot.into_bytes());
        }
    }
    res.body(Full::new(Bytes::from(out)).boxed())
        .expect("valid response")
}

async fn proposals_route(
    s: &Arc<Shared>,
    req: Request<Incoming>,
    rest: &[String],
    access: &Access,
) -> Response<Body> {
    let method = req.method().clone();
    let member = access.member().cloned();
    let client = header(req.headers(), "x-chordwright-client");
    let user = user_of(req.headers());
    // A musician under their own name, whatever the app sends.
    let me = match &member {
        Some(m) => Author {
            id: m.id.clone(),
            name: Some(m.name.clone()),
        },
        None => Author {
            id: "owner".into(),
            name: user.clone(),
        },
    };
    let refused = |r: proposals::Refused| error(r.status, &r.message);
    // The owner and an admin decide; everyone else sees their own.
    let reviews = member.as_ref().is_none_or(|m| m.can.may_review());
    let mine = |p: &proposals::Proposal| reviews || p.by.id == me.id;
    let read_body = |req: Request<Incoming>| async move {
        let limited = http_body_util::Limited::new(req.into_body(), 16 << 20);
        match limited.collect().await {
            Ok(b) => {
                let bytes = b.to_bytes();
                if bytes.is_empty() {
                    return Ok(json!({}));
                }
                serde_json::from_slice::<Value>(&bytes).map_err(|_| error(400, "body is not JSON"))
            }
            Err(_) => Err(error(413, "too large")),
        }
    };

    match (rest.len(), rest.get(1).map(String::as_str)) {
        (0, _) if method == Method::GET => {
            let all = blocking(s, |s| s.proposals.list()).await;
            let list: Vec<Value> = all
                .iter()
                .filter(|p| mine(p))
                .map(proposals::summary)
                .collect();
            send(200, json!({ "proposals": list }))
        }
        (0, _) if method == Method::POST => {
            if member.as_ref().is_some_and(|m| !m.can.may_propose()) {
                return error(403, "read only");
            }
            let body = match read_body(req).await {
                Ok(b) => b,
                Err(no) => return no,
            };
            // Someone who does not play has no answers to propose either.
            let own = member.as_ref().filter(|m| m.plays).map(Member::answers_key);
            let by = me.clone();
            match blocking(s, move |s| proposals::create(s, by, own, &body)).await {
                Ok(p) => send(201, proposals::summary(&p)),
                Err(r) => refused(r),
            }
        }
        (0, _) => error(405, "method not allowed"),
        (1, _) | (2, Some("accept")) => {
            let id = decode_component(&rest[0]).unwrap_or_default();
            let id2 = id.clone();
            let Some(p) = blocking(s, move |s| s.proposals.get(&id2))
                .await
                .filter(|p| mine(p))
            else {
                return error(404, "no such proposal");
            };
            match (rest.len(), method) {
                (1, Method::GET) => {
                    let body = blocking(s, move |s| proposals::detail(s, &p)).await;
                    send(200, body)
                }
                (1, Method::DELETE) => {
                    // Their own is taken back; anyone else's the owner turns down.
                    let status = if p.by.id == me.id {
                        Status::Withdrawn
                    } else {
                        Status::Rejected
                    };
                    let by = me.name.clone();
                    match blocking(s, move |s| proposals::close(s, &id, status, by.as_deref()))
                        .await
                    {
                        Ok(_) => respond(204, None, &[]),
                        Err(r) => refused(r),
                    }
                }
                (2, Method::POST) => {
                    if !reviews {
                        return error(403, "read only");
                    }
                    let body = match read_body(req).await {
                        Ok(b) => b,
                        Err(no) => return no,
                    };
                    let force = body.get("force") == Some(&Value::Bool(true));
                    let only: Option<Vec<String>> = match body.get("keys") {
                        None | Some(Value::Null) => None,
                        Some(Value::Array(keys)) => Some(
                            keys.iter()
                                .filter_map(|k| k.as_str().map(String::from))
                                .collect(),
                        ),
                        Some(_) => return error(400, "keys: a list of db/key"),
                    };
                    let (by, c) = (me.name.clone(), client.clone());
                    // Removing songs stays the owner's, also by way of a proposal.
                    let may_remove = member.is_none();
                    let result = blocking(s, move |s| {
                        proposals::accept(
                            s,
                            &id,
                            only.as_deref(),
                            force,
                            may_remove,
                            by.as_deref(),
                            c.as_deref(),
                        )
                    })
                    .await;
                    match result {
                        Ok(done) => send(
                            200,
                            json!({
                                "proposal": proposals::summary(&done.proposal),
                                "applied": done.applied,
                                "conflicts": done.conflicts,
                                "held": done.held,
                            }),
                        ),
                        Err(r) => refused(r),
                    }
                }
                _ => error(405, "method not allowed"),
            }
        }
        _ => error(404, "not found"),
    }
}

async fn messages_route(
    s: &Arc<Shared>,
    req: Request<Incoming>,
    rest: &[String],
    access: &Access,
) -> Response<Body> {
    let method = req.method().clone();
    // A musician under their own name, whatever the app sends.
    let who = match access.member() {
        Some(m) => messages::Reader {
            id: m.id.clone(),
            name: Some(m.name.clone()),
            owner: false,
            leads: m.can.leads(),
        },
        None => messages::Reader {
            id: "owner".into(),
            name: user_of(req.headers()),
            owner: true,
            leads: true,
        },
    };
    let done = |r: Result<Value, proposals::Refused>, ok: u16| match r {
        Ok(body) => send(ok, body),
        Err(r) => error(r.status, &r.message),
    };
    let id = rest.first().and_then(|id| decode_component(id));
    match (rest.len(), rest.get(1).map(String::as_str), id) {
        (0, _, _) if method == Method::GET => {
            let list = blocking(s, move |s| messages::list(s, &who)).await;
            send(200, json!({ "messages": list }))
        }
        (0, _, _) if method == Method::POST => {
            let limited = http_body_util::Limited::new(req.into_body(), 64 << 10);
            let body = match limited.collect().await {
                Ok(b) => serde_json::from_slice::<Value>(&b.to_bytes()).unwrap_or(Value::Null),
                Err(_) => return error(413, "too large"),
            };
            let made = blocking(s, move |s| messages::create(s, &who, &body)).await;
            if let Ok(message) = &made {
                push::notify(s, push::after_message(message, &s.members()));
            }
            done(made, 201)
        }
        (2, Some("read"), Some(id)) if method == Method::POST => done(
            blocking(s, move |s| messages::mark_read(s, &who, &id)).await,
            200,
        ),
        (1, _, Some(id)) if method == Method::DELETE => {
            match blocking(s, move |s| messages::remove(s, &who, &id)).await {
                Ok(()) => respond(204, None, &[]),
                Err(r) => error(r.status, &r.message),
            }
        }
        (0 | 1, _, _) | (2, Some("read"), _) => error(405, "method not allowed"),
        _ => error(404, "not found"),
    }
}

/// `/api/push/<device>`: PUT `{ handle, key, kinds? }` signs a phone up for
/// its musician (the owner's token: `owner`), DELETE signs it off.
async fn push_route(
    s: &Arc<Shared>,
    req: Request<Incoming>,
    rest: &[String],
    access: &Access,
) -> Response<Body> {
    let method = req.method().clone();
    let member = access
        .member()
        .map_or("owner".to_string(), |m| m.id.clone());
    let Some(device) = rest
        .first()
        .and_then(|d| decode_component(d))
        .filter(|_| rest.len() == 1)
    else {
        return error(404, "not found");
    };
    match method {
        Method::PUT => {
            let limited = http_body_util::Limited::new(req.into_body(), 16 << 10);
            let body = match limited.collect().await {
                Ok(b) => serde_json::from_slice::<Value>(&b.to_bytes()).unwrap_or(Value::Null),
                Err(_) => return error(413, "too large"),
            };
            match blocking(s, move |s| push::register(s, &member, &device, &body)).await {
                Ok(body) => send(200, body),
                Err(r) => error(r.status, &r.message),
            }
        }
        Method::DELETE => match blocking(s, move |s| push::unregister(s, &member, &device)).await {
            Ok(()) => respond(204, None, &[]),
            Err(r) => error(r.status, &r.message),
        },
        _ => error(405, "method not allowed"),
    }
}
