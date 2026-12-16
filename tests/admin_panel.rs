//! `/admin/panel/`: the add-on's web UI, handed through for the owner after a
//! login on the admin page — never without the session cookie.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

use chordwright_server::{set_admin_panel, Options, Server};

const OWNER: &str = "owner-token-that-is-long-enough";

/// Status, head and body of one request.
fn ask(port: u16, method: &str, path: &str, headers: &str, body: &str) -> (String, String, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nhost: x\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    let (head, body) = answer.split_once("\r\n\r\n").unwrap_or((&answer, ""));
    (
        answer[9..12].to_string(),
        head.to_lowercase(),
        body.to_string(),
    )
}

/// A stand-in for panel.rs: answers each request with its first line and body.
fn fake_panel() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut buf = vec![0u8; 16384];
            let n = stream.read(&mut buf).unwrap_or(0);
            let mut text = String::from_utf8_lossy(&buf[..n]).into_owned();
            if let Some(len) = text.lines().find_map(|l| {
                l.to_lowercase()
                    .strip_prefix("content-length:")
                    .map(|v| v.trim().parse::<usize>().unwrap_or(0))
            }) {
                while text.split_once("\r\n\r\n").map_or(0, |(_, b)| b.len()) < len {
                    let n = stream.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    text.push_str(&String::from_utf8_lossy(&buf[..n]));
                }
            }
            let first = text.lines().next().unwrap_or_default().to_string();
            let body = text
                .split_once("\r\n\r\n")
                .map(|(_, b)| b.to_string())
                .unwrap_or_default();
            let reply = format!("{first}|{body}");
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: text/html; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
                reply.len()
            );
        }
    });
    port
}

#[test]
fn the_panel_needs_the_owners_session() {
    let dir = std::env::temp_dir().join(format!("cw-admin-panel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = Server::start(Options {
        dir: dir.clone(),
        token: OWNER.into(),
        port: 0,
        ..Options::default()
    })
    .unwrap();
    let port = server.ready().port;
    let auth = format!("authorization: Bearer {OWNER}\r\n");

    // Before the program names the panel: no session, and status says so.
    assert_eq!(ask(port, "POST", "/api/admin/session", &auth, "").0, "404");
    set_admin_panel(fake_panel(), OWNER);

    // Without the cookie: back to the login.
    let (status, head, _) = ask(port, "GET", "/admin/panel/", "", "");
    assert_eq!(status, "303");
    assert!(head.contains("location: /admin"));
    let (status, ..) = ask(
        port,
        "GET",
        "/admin/panel/",
        "cookie: cw_panel=forged\r\n",
        "",
    );
    assert_eq!(status, "303");

    // A wrong token gets no session.
    assert_eq!(
        ask(
            port,
            "POST",
            "/api/admin/session",
            "authorization: Bearer nope\r\n",
            ""
        )
        .0,
        "401"
    );

    let (status, head, _) = ask(port, "POST", "/api/admin/session", &auth, "");
    assert_eq!(status, "200");
    let cookie = head
        .lines()
        .find_map(|l| l.strip_prefix("set-cookie: "))
        .unwrap()
        .to_string();
    assert!(cookie.contains("httponly") && cookie.contains("samesite=strict"));
    assert!(!cookie.contains(OWNER));
    let pair = cookie.split(';').next().unwrap().to_string();
    let with = format!("cookie: other=1; {pair}\r\n");

    let (status, _, body) = ask(port, "GET", "/admin/panel/?i=abc", &with, "");
    assert_eq!(status, "200");
    assert!(body.starts_with("GET /?i=abc HTTP/1.1|"), "{body}");
    let (status, _, body) = ask(
        port,
        "POST",
        "/admin/panel/",
        &format!("{with}content-type: application/x-www-form-urlencoded\r\n"),
        "do=member-add&name=Lea",
    );
    assert_eq!(status, "200");
    assert!(body.ends_with("|do=member-add&name=Lea"), "{body}");
    assert_eq!(ask(port, "GET", "/admin/panel", &with, "").0, "308");
    assert_eq!(ask(port, "GET", "/admin/panel/x", &with, "").0, "404");

    let (_, _, status) = ask(port, "GET", "/api/admin/status", &auth, "");
    assert!(status.contains("\"panel\":true"));

    let (status, head, _) = ask(port, "DELETE", "/api/admin/session", &auth, "");
    assert_eq!(status, "204");
    assert!(head.contains("max-age=0"));

    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}
