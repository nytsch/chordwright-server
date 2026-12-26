//! The feedback inbox hands the owner's calls on to the service, with the
//! service's token, and is absent without one. One test: the settings are
//! environment variables of the whole process. The AI settings work the same
//! way, with variables of their own.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use chordwright_server::{Options, Server};

const OWNER: &str = "owner-token-that-is-long-enough";

/// A stand-in for the service: notes each request, answers `status`.
fn service(seen: Arc<Mutex<Vec<String>>>, status: Arc<Mutex<u16>>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut reader = BufReader::new(stream.unwrap());
            let mut head = String::new();
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                if let Some(v) = line.to_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap();
                }
                head.push_str(&line);
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            head.push_str(&String::from_utf8_lossy(&body));
            seen.lock().unwrap().push(head);
            let answer = r#"{"items":[{"id":1}]}"#;
            write!(
                reader.get_mut(),
                "HTTP/1.1 {} x\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                status.lock().unwrap(),
                answer.len()
            )
            .unwrap();
        }
    });
    port
}

fn ask(port: u16, method: &str, token: &str, path: &str, body: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nhost: x\r\nauthorization: Bearer {token}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    let (head, body) = answer.split_once("\r\n\r\n").unwrap();
    (head[9..12].parse().unwrap(), body.to_string())
}

#[test]
fn the_inbox_forwards_for_the_owner_only() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let status = Arc::new(Mutex::new(200));
    let upstream = service(seen.clone(), status.clone());
    let dir = std::env::temp_dir().join(format!("cw-feedback-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = Server::start(Options {
        dir: dir.clone(),
        token: OWNER.into(),
        port: 0,
        ..Options::default()
    })
    .unwrap();
    let port = server.ready().port;

    // Without the token there is no inbox.
    assert_eq!(ask(port, "GET", OWNER, "/api/admin/feedback", "").0, 404);
    assert!(ask(port, "GET", OWNER, "/api/admin/status", "")
        .1
        .contains(r#""feedback":false"#));

    std::env::set_var("CHORDWRIGHT_FEEDBACK_TOKEN", "service-secret");
    std::env::set_var(
        "CHORDWRIGHT_FEEDBACK_URL",
        format!("http://127.0.0.1:{upstream}"),
    );
    assert!(ask(port, "GET", OWNER, "/api/admin/status", "")
        .1
        .contains(r#""feedback":true"#));

    let (code, body) = ask(port, "GET", OWNER, "/api/admin/feedback", "");
    assert_eq!(code, 200);
    assert!(body.contains(r#""id":1"#));
    let change = r#"{"approved":true}"#;
    assert_eq!(
        ask(port, "POST", OWNER, "/api/admin/feedback/7", change).0,
        200
    );
    assert_eq!(
        ask(port, "DELETE", OWNER, "/api/admin/feedback/7", "").0,
        200
    );
    {
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 3);
        assert!(seen[0].starts_with("GET /api/admin/feedback "));
        assert!(seen[1].starts_with("POST /api/admin/feedback/7 "));
        assert!(seen[1].ends_with(change));
        assert!(seen[2].starts_with("DELETE /api/admin/feedback/7 "));
        for request in seen.iter() {
            assert!(request.contains("Bearer service-secret"));
            assert!(!request.contains(OWNER));
        }
    }

    // Not the owner, or not a call of the inbox: nothing reaches the service.
    assert_eq!(ask(port, "GET", "wrong", "/api/admin/feedback", "").0, 401);
    assert_eq!(ask(port, "GET", OWNER, "/api/admin/feedback/x", "").0, 404);
    assert_eq!(ask(port, "GET", OWNER, "/api/admin/feedback/7", "").0, 405);
    assert_eq!(ask(port, "POST", OWNER, "/api/admin/feedback", "").0, 405);
    assert_eq!(seen.lock().unwrap().len(), 3);

    // The service refusing its token is not the owner's token being refused.
    *status.lock().unwrap() = 401;
    let (code, body) = ask(port, "GET", OWNER, "/api/admin/feedback", "");
    assert_eq!(code, 502);
    assert!(body.contains("Token"));

    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_ai_settings_are_passed_on_for_the_owner_only() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let status = Arc::new(Mutex::new(200));
    let upstream = service(seen.clone(), status.clone());
    let dir = std::env::temp_dir().join(format!("cw-ai-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = Server::start(Options {
        dir: dir.clone(),
        token: OWNER.into(),
        port: 0,
        ..Options::default()
    })
    .unwrap();
    let port = server.ready().port;

    assert_eq!(ask(port, "GET", OWNER, "/api/admin/ai", "").0, 404);
    std::env::set_var("CHORDWRIGHT_AI_TOKEN", "ai-secret");
    std::env::set_var("CHORDWRIGHT_AI_URL", format!("http://127.0.0.1:{upstream}"));
    assert!(ask(port, "GET", OWNER, "/api/admin/status", "")
        .1
        .contains(r#""ai":true"#));
    assert_eq!(ask(port, "GET", "wrong", "/api/admin/ai", "").0, 401);
    assert!(seen.lock().unwrap().is_empty());
    let change = r#"{"passwordRequired":false}"#;
    assert_eq!(ask(port, "POST", OWNER, "/api/admin/ai", change).0, 200);
    let sent = seen.lock().unwrap().last().unwrap().clone();
    assert!(format!("{sent:?}").contains("Bearer ai-secret"));
    assert!(format!("{sent:?}").contains("passwordRequired"));
    *status.lock().unwrap() = 401;
    assert_eq!(ask(port, "GET", OWNER, "/api/admin/ai", "").0, 502);
}
