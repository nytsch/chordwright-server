//! The admin calls answer the owner's token and no one else's.

use std::io::{Read, Write};
use std::net::TcpStream;

use chordwright_server::{Can, Member, Options, Server};
use serde_json::Value;

fn get(port: u16, token: &str, path: &str) -> (String, String, Value) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nhost: x\r\nauthorization: Bearer {token}\r\nconnection: close\r\n\r\n"
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    let (_, body) = answer.split_once("\r\n\r\n").unwrap_or(("", ""));
    (
        answer[9..12].to_string(),
        body.to_string(),
        serde_json::from_str(body).unwrap_or(Value::Null),
    )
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
            churchtools: None,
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

    let (status, html, _) = get(port, "", "/admin");
    assert_eq!(status, "200");
    assert!(html.contains("Verwaltung"));

    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}
