//! Das Postfach in der Verwaltung: die Rückmeldungen aus App und Webseite,
//! die der Feedback-Dienst (`feedback/` im App-Repository) sammelt. Der Server
//! speichert nichts davon, er reicht die Aufrufe des Besitzers weiter.
//!
//!   GET    /api/admin/feedback        → { items: [{ id, created, kind, message, name, publish, approved, … }] }
//!   POST   /api/admin/feedback/<id>   ← { approved?, reply? }
//!   DELETE /api/admin/feedback/<id>
//!
//! Aus, solange `CHORDWRIGHT_FEEDBACK_TOKEN` fehlt. Der Token ist das Secret
//! `ADMIN_TOKEN` des Dienstes und kommt nie in den Browser.

use std::time::Duration;

use bytes::Bytes;
use hyper::{Method, Request};
use serde_json::{json, Value};

const SERVICE: &str = "https://feedback.chordwright.app";

fn env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Address and token of the service; None leaves the inbox off. The token
/// only ever leaves over https, or to this machine.
fn config() -> Option<(String, String)> {
    service(
        "CHORDWRIGHT_FEEDBACK_TOKEN",
        "CHORDWRIGHT_FEEDBACK_URL",
        SERVICE,
    )
}

/// Address and token of one of the operator's services, from the environment.
pub(crate) fn service(token: &str, url: &str, default: &str) -> Option<(String, String)> {
    let token = env(token)?;
    let url = env(url).unwrap_or_else(|| default.into());
    let (tls, host, ..) = crate::outbound::endpoint_of(&url).ok()?;
    (tls || host == "127.0.0.1" || host == "localhost").then_some((url, token))
}

pub fn configured() -> bool {
    config().is_some()
}

/// One call to the service. Whatever goes wrong there is a 502 here: a 401 or
/// 403 of the service must not look like the owner's token being refused.
pub async fn forward(method: Method, id: Option<u32>, body: Bytes) -> (u16, Value) {
    let Some((url, token)) = config() else {
        return (
            404,
            json!({ "error": "Das Postfach ist nicht eingerichtet." }),
        );
    };
    let path = match id {
        Some(id) => format!("/api/admin/feedback/{id}"),
        None => "/api/admin/feedback".into(),
    };
    let request = Request::builder()
        .method(method)
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .header("content-length", body.len())
        .header("user-agent", "chordwright-server-admin");
    let answer =
        crate::outbound::fetch(&url, request, &path, body, Duration::from_secs(10), 1 << 21).await;
    let failed = |why: String| (502, json!({ "error": format!("Feedback-Dienst: {why}") }));
    match answer {
        Ok(r) if r.status == 200 => (200, r.json()),
        Ok(r) if r.status == 401 => failed("der Token passt nicht".into()),
        Ok(r) => failed(format!("Antwort {}", r.status)),
        Err(e) => failed(e),
    }
}
