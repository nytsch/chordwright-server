//! Die Verwaltung des KI-Modus (Lied anlegen mit Claude, `ai/` im
//! App-Repository): API-Schlüssel, Zugangspasswort, Limits und Nutzung. Der
//! Server speichert nichts davon, er reicht die Aufrufe des Besitzers weiter.
//!
//!   GET  /api/admin/ai  → { settings: { … }, usage: { today, month, days } }
//!   POST /api/admin/ai  ← { apiKey?, password?, passwordRequired?, limitResearch?, limitText?, limitDay? }
//!
//! Aus, solange `CHORDWRIGHT_AI_TOKEN` fehlt. Der Token ist das Secret
//! `ADMIN_TOKEN` des Dienstes und kommt nie in den Browser.

use std::time::Duration;

use bytes::Bytes;
use hyper::{Method, Request};
use serde_json::{json, Value};

const SERVICE: &str = "https://ai.chordwright.app";

fn config() -> Option<(String, String)> {
    crate::feedback::service("CHORDWRIGHT_AI_TOKEN", "CHORDWRIGHT_AI_URL", SERVICE)
}

pub fn configured() -> bool {
    config().is_some()
}

/// One call to the service. Whatever goes wrong there is a 502 here (a 400
/// stays a 400: it names the field that does not fit).
pub async fn forward(method: Method, body: Bytes) -> (u16, Value) {
    let Some((url, token)) = config() else {
        return (
            404,
            json!({ "error": "Die KI-Verwaltung ist nicht eingerichtet." }),
        );
    };
    let request = Request::builder()
        .method(method)
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .header("content-length", body.len())
        .header("user-agent", "chordwright-server-admin");
    let answer = crate::outbound::fetch(
        &url,
        request,
        "/api/admin",
        body,
        Duration::from_secs(10),
        1 << 20,
    )
    .await;
    let failed = |why: String| (502, json!({ "error": format!("KI-Dienst: {why}") }));
    match answer {
        Ok(r) if r.status == 200 || r.status == 400 => (r.status, r.json()),
        Ok(r) if r.status == 401 => failed("der Token passt nicht".into()),
        Ok(r) if r.status == 404 => failed("Verwaltung dort nicht eingerichtet".into()),
        Ok(r) => failed(format!("Antwort {}", r.status)),
        Err(e) => failed(e),
    }
}
