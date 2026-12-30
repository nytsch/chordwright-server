//! A service that only knows dates, as a shared calendar would: what it does
//! not offer is not there.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;

use chordwright_server::services::{Event, Info, Page, Query, Reply, Service, EVENTS};
use chordwright_server::{Options, Server};
use serde_json::{json, Value};

struct Calendar;

impl Service for Calendar {
    fn info(&self) -> Info {
        Info {
            id: "calendar",
            name: "Kalender",
            can: &[EVENTS],
        }
    }

    fn address(&self) -> String {
        "https://example.org/band.ics".into()
    }

    fn events<'a>(&'a self, _query: &'a Query) -> Reply<'a, Page<Event>> {
        Box::pin(async {
            Ok(Page {
                list: vec![Event {
                    id: "a@b.example".into(),
                    name: "Probe".into(),
                    start: "2026-12-06T18:00:00Z".into(),
                    ..Event::default()
                }],
                more: false,
            })
        })
    }

    fn event<'a>(&'a self, id: &'a str) -> Reply<'a, Event> {
        let id = id.to_string();
        Box::pin(async {
            Ok(Event {
                id,
                ..Event::default()
            })
        })
    }
}

fn get(port: u16, path: &str) -> (String, Value) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nhost: x\r\nauthorization: Bearer owner\r\nconnection: close\r\n\r\n"
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    let body = answer.split_once("\r\n\r\n").unwrap().1;
    (
        answer[9..12].to_string(),
        serde_json::from_str(body).unwrap_or(Value::Null),
    )
}

#[test]
fn a_calendar_offers_dates_and_nothing_else() {
    let dir = std::env::temp_dir().join(format!("cw-services-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = Server::start(Options {
        dir: dir.clone(),
        token: "owner".into(),
        port: 0,
        ..Options::default()
    })
    .unwrap();
    let port = server.ready().port;
    assert!(server
        .hub()
        .set_service(None, "calendar", Some(Arc::new(Calendar))));

    let (_, health) = get(port, "/api/health");
    assert_eq!(
        health["services"],
        json!([{ "id": "calendar", "name": "Kalender", "can": ["events"] }])
    );
    // Older apps know only ChurchTools, and it is not on.
    assert_eq!(health["churchtools"], json!(false));

    let (status, events) = get(port, "/api/services/calendar/events");
    assert_eq!(status, "200");
    assert_eq!(events["events"][0]["name"], json!("Probe"));
    let (_, one) = get(port, "/api/services/calendar/events/a.b");
    assert_eq!(one["agenda"], Value::Null);
    for path in ["mine", "songs", "songs/1", "file?url=https://example.org/x"] {
        let (status, no) = get(port, &format!("/api/services/calendar/{path}"));
        assert_eq!(
            (status.as_str(), &no["error"]),
            ("404", &json!("unsupported")),
            "{path}"
        );
    }

    assert!(server.hub().set_service(None, "calendar", None));
    assert_eq!(get(port, "/api/services/calendar/events").0, "503");
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}
