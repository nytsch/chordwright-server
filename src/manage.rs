//! Die Verwaltung der Bibliotheken und der Band, für `/admin`:
//!
//! ```text
//!   Mit dem Token der Bibliothek (die Verwalter der Bibliothek, `/i/<id>/admin`):
//!   GET    /api/admin/members            → { members: [{ id, name, roles, can, plays, groups, until }] }
//!   POST   /api/admin/members            ← { name, roles?, can?, plays?, days? } → 201 { member, token }
//!   POST   /api/admin/members/:id        ← { name?, roles?, can?, plays?, groups? } → { member }
//!   DELETE /api/admin/members/:id                                                → 204
//!   GET    /api/admin/join               → { enabled, code, requests: [...] }
//!   POST   /api/admin/join               ← { enabled?, rotate? }                 → { enabled, code }
//!   POST   /api/admin/join/:id/approve   ← { can?, days?, plays? }               → { member }
//!   DELETE /api/admin/join/:id                                                   → 204 (offen: abgelehnt)
//!   POST   /api/admin/qr                 ← { text }  → ein QR-Code als SVG (im Body, nie in der Adresse: der Text kann einen Token tragen)
//!
//!   Nur mit dem Token des Besitzers der Hauptbibliothek (`/admin`):
//!   GET    /api/admin/libraries          → { libraries: [{ id, name, songs, sets, members, devices }] }
//!   POST   /api/admin/libraries          ← { name }                              → 201 { id, name }
//!   POST   /api/admin/libraries/:id/rename ← { name }                            → 204
//!   POST   /api/admin/libraries/:id/token                                        → { token }
//!   GET    /api/admin/libraries/:id/access                                       → { id, name, token }
//!   DELETE /api/admin/libraries/:id                                              → 204
//!
//!   Ohne Anmeldung (wer den QR-Code scannt):
//!   GET    /api/join                     → { enabled, name }
//!   POST   /api/join                     ← { code, name, roles?, consent }       → 201 { id, secret } | 403 | 429 | 404
//!   GET    /api/join/:id?secret=         → { status, token? }   (der Token genau einmal)
//!   GET    /join                         → die Seite dazu
//! ```
//!
//! Wer eine Bibliothek verwaltet, hält ihren Token (der darf in ihr alles).
//! Er sieht nur sie: Bibliotheken, Neustart, Update und das Log des ganzen
//! Servers bleiben dem Besitzer der Hauptbibliothek.

use std::sync::Arc;

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::{Method, Request, Response};
use qrcodegen::{QrCode, QrCodeEcc};
use serde_json::{json, Value};

use crate::directory::directory;
use crate::http::{error, send, Body, Shared};
use crate::join::{clean_roles, Polled, Status, Submitted};
use crate::{Can, Member};

pub const JOIN_PAGE: &str = include_str!("join.html");

fn no_content() -> Response<Body> {
    Response::builder()
        .status(204)
        .header("access-control-allow-origin", "*")
        .header("cache-control", "no-store")
        .body(Full::new(Bytes::new()).boxed())
        .expect("valid response")
}

#[allow(clippy::result_large_err)]
async fn json_body(req: Request<Incoming>) -> Result<Value, Response<Body>> {
    let limited = http_body_util::Limited::new(req.into_body(), 16 * 1024);
    match limited.collect().await {
        Ok(b) => {
            let bytes = b.to_bytes();
            if bytes.is_empty() {
                return Ok(json!({}));
            }
            serde_json::from_slice(&bytes).map_err(|_| error(400, "body is not JSON"))
        }
        Err(_) => Err(error(413, "too large")),
    }
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

fn roles(v: &Value) -> Vec<String> {
    v.get("roles")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|r| r.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

fn days(v: &Value) -> u32 {
    v.get("days")
        .and_then(Value::as_u64)
        .map_or(0, |d| d.min(3650) as u32)
}

/// Wen die Leitung sieht: alles außer dem Token.
fn shown(m: &Member) -> Value {
    json!({ "id": m.id, "name": m.name, "roles": m.roles, "can": m.can, "plays": m.plays, "groups": m.groups,
            "until": m.until, "ai": m.ai })
}

pub fn qr_svg(text: &str) -> Option<String> {
    let qr = QrCode::encode_text(text, QrCodeEcc::Medium).ok()?;
    let border = 2;
    let size = qr.size() + 2 * border;
    let mut path = String::new();
    for y in 0..qr.size() {
        for x in 0..qr.size() {
            if qr.get_module(x, y) {
                path.push_str(&format!("M{} {}h1v1h-1z", x + border, y + border));
            }
        }
    }
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {size} {size}\" shape-rendering=\"crispEdges\">\
         <rect width=\"{size}\" height=\"{size}\" fill=\"#fff\"/><path d=\"{path}\" fill=\"#000\"/></svg>"
    ))
}

/// `/api/admin/<rest>` für den Besitzer dieser Bibliothek; `rest` ist der
/// Pfad hinter `admin`. Die Prüfung des Tokens liegt beim Aufrufer.
pub async fn admin(s: &Arc<Shared>, req: Request<Incoming>, rest: &[String]) -> Response<Body> {
    let method = req.method().clone();
    let lib = s.id.clone().unwrap_or_default();
    if rest.first().map(String::as_str) == Some("qr") {
        // Auch ohne Verzeichnis (Desktop-App, einzelner Server).
        if method != Method::POST {
            return error(405, "method not allowed");
        }
        return match json_body(req).await {
            Ok(body) => qr(text(&body, "text")),
            Err(no) => no,
        };
    }
    if rest.first().map(String::as_str) == Some("legal") && rest.len() == 1 {
        return match method {
            Method::GET => send(200, json!(s.legal.get())),
            Method::POST => match json_body(req).await {
                Ok(body) => match s.legal.set(&body) {
                    Ok(d) => send(200, json!(d)),
                    Err(e) => error(400, &e),
                },
                Err(no) => no,
            },
            _ => error(405, "method not allowed"),
        };
    }
    let Some(dir) = directory() else {
        return error(404, "not available here");
    };
    match (rest.first().map(String::as_str), rest.len()) {
        (Some("members"), 1) if method == Method::GET => {
            let list: Vec<Value> = s.members().iter().map(shown).collect();
            send(200, json!({ "members": list }))
        }
        (Some("members"), 1) if method == Method::POST => {
            let body = match json_body(req).await {
                Ok(b) => b,
                Err(no) => return no,
            };
            let can = Can::parse(text(&body, "can"));
            let plays = body.get("plays") != Some(&Value::Bool(false));
            match dir.add_member(
                &lib,
                text(&body, "name"),
                &roles(&body),
                can,
                plays,
                days(&body),
            ) {
                Ok(m) => send(201, json!({ "member": shown(&m), "token": m.token })),
                Err(e) => error(400, &e),
            }
        }
        (Some("members"), 2) if method == Method::POST => {
            let body = match json_body(req).await {
                Ok(b) => b,
                Err(no) => return no,
            };
            let id = rest[1].clone();
            let Some(m) = s.members().into_iter().find(|m| m.id == id) else {
                return error(404, "no such member");
            };
            let name = body.get("name").and_then(Value::as_str).unwrap_or(&m.name);
            let new_roles = if body.get("roles").is_some() {
                roles(&body)
            } else {
                m.roles.clone()
            };
            let can = body
                .get("can")
                .and_then(Value::as_str)
                .map_or(m.can, Can::parse);
            let plays = body
                .get("plays")
                .and_then(Value::as_bool)
                .unwrap_or(m.plays);
            let groups = body.get("groups").and_then(Value::as_array).map(|list| {
                list.iter()
                    .filter_map(|g| g.as_str().map(String::from))
                    .collect::<Vec<_>>()
            });
            let done = dir
                .edit_member(&lib, &id, name, &new_roles, can, plays, m.ai)
                .and_then(|()| match &groups {
                    Some(g) => dir.set_member_groups(&lib, &id, g),
                    None => Ok(()),
                });
            match done {
                Ok(()) => match s.members().iter().find(|m| m.id == id) {
                    Some(m) => send(200, json!({ "member": shown(m) })),
                    None => error(404, "no such member"),
                },
                Err(e) => error(400, &e),
            }
        }
        (Some("members"), 2) if method == Method::DELETE => {
            match dir.remove_member(&lib, &rest[1]) {
                Ok(()) => no_content(),
                Err(e) => error(404, &e),
            }
        }

        (Some("join"), 1) if method == Method::GET => {
            let code = s.join.code();
            send(
                200,
                json!({ "enabled": code.is_some(), "code": code, "requests": s.join.list() }),
            )
        }
        (Some("join"), 1) if method == Method::POST => {
            let body = match json_body(req).await {
                Ok(b) => b,
                Err(no) => return no,
            };
            let enabled = body
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or_else(|| s.join.code().is_some());
            let rotate = body.get("rotate") == Some(&Value::Bool(true));
            let code = s.join.set(enabled, rotate);
            send(200, json!({ "enabled": code.is_some(), "code": code }))
        }
        (Some("join"), 3) if method == Method::POST && rest[2] == "approve" => {
            let body = match json_body(req).await {
                Ok(b) => b,
                Err(no) => return no,
            };
            let Some(r) = s.join.get(&rest[1]).filter(|r| r.status == Status::Pending) else {
                return error(404, "no such request");
            };
            let can = Can::parse(text(&body, "can"));
            let plays = body.get("plays") != Some(&Value::Bool(false));
            match dir.add_member(&lib, &r.name, &r.roles, can, plays, days(&body)) {
                Ok(m) => {
                    s.join.approve(&r.id, &m);
                    send(200, json!({ "member": shown(&m) }))
                }
                Err(e) => error(400, &e),
            }
        }
        (Some("join"), 2) if method == Method::DELETE => {
            match s.join.get(&rest[1]) {
                Some(r) if r.status == Status::Pending => {
                    s.join.reject(&r.id);
                }
                Some(r) => s.join.dismiss(&r.id),
                None => return error(404, "no such request"),
            }
            no_content()
        }

        (Some("libraries"), _) => libraries(s, req, rest).await,
        _ => error(404, "unknown admin call"),
    }
}

fn qr(wanted: &str) -> Response<Body> {
    match qr_svg(wanted).filter(|_| !wanted.is_empty() && wanted.len() <= 1000) {
        Some(svg) => Response::builder()
            .status(200)
            .header("content-type", "image/svg+xml")
            .header("cache-control", "no-store")
            .body(Full::new(Bytes::from(svg)).boxed())
            .expect("valid response"),
        None => error(400, "no QR code for that"),
    }
}

/// Bibliotheken anlegen und verwalten: nur der Besitzer der Hauptbibliothek.
async fn libraries(s: &Arc<Shared>, req: Request<Incoming>, rest: &[String]) -> Response<Body> {
    if s.id.is_some() {
        return error(403, "owner of the server only");
    }
    let Some(dir) = directory() else {
        return error(404, "not available here");
    };
    let method = req.method().clone();
    match (rest.len(), rest.get(2).map(String::as_str)) {
        (1, _) if method == Method::GET => send(200, json!({ "libraries": dir.libraries() })),
        (1, _) if method == Method::POST => {
            let body = match json_body(req).await {
                Ok(b) => b,
                Err(no) => return no,
            };
            match dir.create_library(text(&body, "name")) {
                Ok(v) => send(201, v),
                Err(e) => error(400, &e),
            }
        }
        (2, _) if method == Method::DELETE => match dir.remove_library(&rest[1]) {
            Ok(()) => no_content(),
            Err(e) => error(404, &e),
        },
        (3, Some("rename")) if method == Method::POST => {
            let body = match json_body(req).await {
                Ok(b) => b,
                Err(no) => return no,
            };
            match dir.rename_library(&rest[1], text(&body, "name")) {
                Ok(()) => no_content(),
                Err(e) => error(400, &e),
            }
        }
        (3, Some("token")) if method == Method::POST => match dir.new_library_token(&rest[1]) {
            Ok(token) => send(200, json!({ "token": token })),
            Err(e) => error(400, &e),
        },
        (3, Some("access")) if method == Method::GET => {
            match (dir.library_token(&rest[1]), dir.library_name(&rest[1])) {
                (Some(token), Some(name)) => {
                    send(200, json!({ "id": rest[1], "name": name, "token": token }))
                }
                _ => error(404, "no such library"),
            }
        }
        _ => error(404, "unknown admin call"),
    }
}

/// `/api/join…`: ohne Anmeldung, aber nur mit dem Einladungscode.
pub async fn join(
    s: &Arc<Shared>,
    req: Request<Incoming>,
    rest: &[String],
    query: &[(String, String)],
) -> Response<Body> {
    let Some(dir) = directory() else {
        return error(404, "join is off");
    };
    let lib = s.id.clone().unwrap_or_default();
    let method = req.method().clone();
    match (rest.len(), method) {
        (0, Method::GET) => send(
            200,
            json!({ "enabled": s.join.code().is_some(), "name": dir.library_name(&lib) }),
        ),
        (0, Method::POST) => {
            let body = match json_body(req).await {
                Ok(b) => b,
                Err(no) => return no,
            };
            let consent = body.get("consent") == Some(&Value::Bool(true));
            match s.join.submit(
                text(&body, "code"),
                text(&body, "name"),
                &clean_roles(&roles(&body)),
                consent,
            ) {
                Submitted::Ok { id, secret } => {
                    crate::say!("Neue Anfrage zum Beitritt");
                    send(201, json!({ "id": id, "secret": secret }))
                }
                Submitted::Wrong => error(403, "wrong code"),
                Submitted::Locked(wait) => send(
                    429,
                    json!({ "error": "too many tries", "retryAfter": wait.as_secs() + 1 }),
                ),
                Submitted::Off => error(404, "join is off"),
                Submitted::Refused(why) => error(400, why),
            }
        }
        (1, Method::GET) => {
            let secret = query
                .iter()
                .find(|(k, _)| k == "secret")
                .map(|(_, v)| v.as_str())
                .unwrap_or("");
            match s.join.poll(&rest[0], secret) {
                Polled::Unknown => error(404, "no such request"),
                Polled::Pending => send(200, json!({ "status": "pending" })),
                Polled::Rejected => send(200, json!({ "status": "rejected" })),
                Polled::Approved { token } => {
                    send(200, json!({ "status": "approved", "token": token }))
                }
            }
        }
        _ => error(404, "not found"),
    }
}
