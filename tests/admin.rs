//! The admin calls answer the owner's token and no one else's.

use std::io::{Read, Write};
use std::net::TcpStream;

use chordwright_server::{Can, Member, Options, Server};
use serde_json::Value;

fn ask(port: u16, method: &str, token: &str, path: &str) -> (String, Vec<u8>) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nhost: x\r\nauthorization: Bearer {token}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
    )
    .unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    let head_end = answer.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    (
        String::from_utf8_lossy(&answer[9..12]).into_owned(),
        answer[head_end..].to_vec(),
    )
}

fn get(port: u16, token: &str, path: &str) -> (String, String, Value) {
    let (status, body) = ask(port, "GET", token, path);
    let body = String::from_utf8_lossy(&body).into_owned();
    let json = serde_json::from_str(&body).unwrap_or(Value::Null);
    (status, body, json)
}

#[test]
fn only_the_owner_reads_the_admin_calls() {
    let dir = std::env::temp_dir().join(format!("cw-admin-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = Server::start(Options {
        dir: dir.clone(),
        token: "owner-token-that-is-long-enough".into(),
        members: vec![Member {
            id: "lea".into(),
            name: "Lea".into(),
            token: "lea-token".into(),
            roles: Vec::new(),
            until: None,
            ai: None,
            plays: true,
            arrangements: vec![],
            groups: vec![],
            people: Default::default(),
            can: Can::Read,
        }],
        port: 0,
        ..Options::default()
    })
    .unwrap();
    let port = server.ready().port;

    let (status, _, status_json) =
        get(port, "owner-token-that-is-long-enough", "/api/admin/status");
    assert_eq!(status, "200");
    assert_eq!(status_json["version"], env!("CARGO_PKG_VERSION"));
    assert!(status_json["security"]
        .as_array()
        .is_some_and(|c| !c.is_empty()));
    assert_eq!(status_json["library"]["members"], 1);

    assert_eq!(get(port, "lea-token", "/api/admin/status").0, "403");
    assert_eq!(get(port, "wrong", "/api/admin/status").0, "401");
    assert_eq!(
        get(port, "owner-token-that-is-long-enough", "/api/admin/nope").0,
        "404"
    );

    // Backups through the admin path: take one, list it, fetch it as a zip.
    const OWNER: &str = "owner-token-that-is-long-enough";
    std::fs::create_dir_all(dir.join("library")).unwrap();
    std::fs::write(dir.join("library/song.chordpro"), "{title: Song}\n").unwrap();
    let (status, made) = ask(port, "POST", OWNER, "/api/admin/backups");
    assert_eq!(status, "201");
    let made: Value = serde_json::from_slice(&made).unwrap();
    let id = made["id"].as_str().unwrap().to_string();
    let (_, _, list) = get(port, OWNER, "/api/admin/backups");
    assert_eq!(list["backups"][0]["id"], id.as_str());
    let (status, zip) = ask(port, "GET", OWNER, &format!("/api/admin/backups/{id}/zip"));
    assert_eq!(status, "200");
    assert_eq!(&zip[..4], b"PK\x03\x04");
    let name = format!("chordwright-{id}/library/song.chordpro");
    assert!(zip.windows(name.len()).any(|w| w == name.as_bytes()));
    assert_eq!(
        get(port, OWNER, "/api/admin/backups/20000101-000000/zip").0,
        "404"
    );
    assert_eq!(get(port, "lea-token", "/api/admin/backups").0, "403");

    // Recordings: listed, and an orphan can be deleted by the owner only.
    let id = format!("{}.m4a", "c".repeat(64));
    std::fs::create_dir_all(dir.join("audio")).unwrap();
    std::fs::write(dir.join("audio").join(&id), b"abcd").unwrap();
    let (status, _, audio) = get(port, OWNER, "/api/admin/audio");
    assert_eq!(status, "200");
    assert_eq!(audio["files"][0]["id"], id.as_str());
    assert_eq!(audio["files"][0]["orphan"], true);
    assert_eq!(get(port, "lea-token", "/api/admin/audio").0, "403");
    assert_eq!(
        ask(
            port,
            "DELETE",
            "lea-token",
            &format!("/api/admin/audio/{id}")
        )
        .0,
        "403"
    );
    assert_eq!(
        ask(port, "DELETE", OWNER, &format!("/api/admin/audio/{id}")).0,
        "200"
    );
    assert!(!dir.join("audio").join(&id).exists());

    // The log: kept lines, the owner's token blotted out; the change journal.
    assert_eq!(get(port, "wrong", "/api/admin/status").0, "401");
    let (status, _, log) = get(port, OWNER, "/api/admin/log");
    assert_eq!(status, "200");
    let lines = log["lines"].as_array().unwrap();
    assert!(lines
        .iter()
        .any(|l| l["text"].as_str().unwrap().contains("Abgewiesen")));
    assert!(!log.to_string().contains(OWNER));
    let (status, _, changes) = get(port, OWNER, "/api/admin/changes?limit=5");
    assert_eq!(status, "200");
    assert!(changes["changes"].is_array());
    assert_eq!(get(port, "lea-token", "/api/admin/log").0, "403");
    // The library inside a test (or the desktop app) never ends its process.
    assert_eq!(ask(port, "POST", OWNER, "/api/admin/restart").0, "409");
    assert_eq!(
        ask(port, "POST", "lea-token", "/api/admin/restart").0,
        "403"
    );

    let (status, html, _) = get(port, "", "/admin");
    assert_eq!(status, "200");
    assert!(html.contains("Verwaltung"));

    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}
