//! Playalong recordings: uploaded once under their content hash, served to
//! anyone with access, with ranges for players that seek.

use std::io::{Read, Write};
use std::net::TcpStream;

use chordwright_server::{Can, Member, Options, Server};
use serde_json::Value;

struct Answer {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Answer {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
    fn header(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case(name).then(|| v.trim().to_string())
        })
    }
}

fn request(port: u16, method: &str, path: &str, extra: &[(&str, &str)], body: &[u8]) -> Answer {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nhost: x\r\nconnection: close\r\ncontent-length: {}\r\n",
        body.len()
    );
    for (k, v) in extra {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).unwrap();
    stream.write_all(body).unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    let status = head[9..12].parse().unwrap();
    Answer {
        status,
        head,
        body: raw[split + 4..].to_vec(),
    }
}

fn member(id: &str, can: Can) -> Member {
    Member {
        id: id.into(),
        name: id.to_uppercase(),
        token: format!("{id}-token"),
        roles: Vec::new(),
        until: None,
        ai: None,
        plays: true,
        arrangements: vec![],
        groups: vec![],
        people: Default::default(),
        can,
    }
}

#[test]
fn recordings_go_up_once_and_come_back_in_ranges() {
    let dir = std::env::temp_dir().join(format!("cw-audio-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = Server::start(Options {
        dir: dir.clone(),
        token: "owner".into(),
        members: vec![member("lea", Can::Read), member("ben", Can::All)],
        port: 0,
        ..Options::default()
    })
    .unwrap();
    let port = server.ready().port;
    let owner = [
        ("authorization", "Bearer owner"),
        ("content-type", "audio/mp4"),
    ];
    let file: Vec<u8> = (0..300_000u32).map(|i| (i * 7 % 251) as u8).collect();

    let health = request(port, "GET", "/api/health", &[], b"");
    assert_eq!(health.json()["audio"], true);

    let up = request(port, "POST", "/api/audio", &owner, &file);
    assert_eq!(up.status, 200, "{}", String::from_utf8_lossy(&up.body));
    let id = up.json()["id"].as_str().unwrap().to_string();
    assert!(id.ends_with(".m4a") && id.len() == 64 + 4);
    assert_eq!(up.json()["href"], format!("/api/audio/{id}"));
    assert_eq!(up.json()["size"], 300_000);
    assert!(dir.join("audio").join(&id).exists());

    // The same bytes again: the same id, still one file.
    let again = request(port, "POST", "/api/audio", &owner, &file);
    assert_eq!(again.json()["id"], id.as_str());
    let files: Vec<_> = std::fs::read_dir(dir.join("audio")).unwrap().collect();
    assert_eq!(files.len(), 1);

    // A musician who may change songs uploads too (ending from the query);
    // one who only reads does not.
    let ben = request(
        port,
        "POST",
        "/api/audio?ext=flac",
        &[("authorization", "Bearer ben-token")],
        b"fLaC....",
    );
    assert_eq!(ben.status, 200);
    assert!(ben.json()["id"].as_str().unwrap().ends_with(".flac"));
    let lea = request(
        port,
        "POST",
        "/api/audio",
        &[
            ("authorization", "Bearer lea-token"),
            ("content-type", "audio/mp4"),
        ],
        b"x",
    );
    assert_eq!(lea.status, 403);
    let unknown = request(
        port,
        "POST",
        "/api/audio",
        &[
            ("authorization", "Bearer owner"),
            ("content-type", "text/plain"),
        ],
        b"x",
    );
    assert_eq!(unknown.status, 415);
    let nobody = request(
        port,
        "POST",
        "/api/audio",
        &[
            ("content-type", "audio/mp4"),
            ("authorization", "Bearer nope"),
        ],
        b"x",
    );
    assert_eq!(nobody.status, 401);

    // Anyone with access reads it, the token may come in the query.
    let path = format!("/api/audio/{id}?token=lea-token");
    let whole = request(port, "GET", &path, &[], b"");
    assert_eq!(whole.status, 200);
    assert_eq!(whole.header("content-type").as_deref(), Some("audio/mp4"));
    assert_eq!(whole.header("accept-ranges").as_deref(), Some("bytes"));
    assert_eq!(whole.body, file);

    let part = request(port, "GET", &path, &[("range", "bytes=1000-1999")], b"");
    assert_eq!(part.status, 206);
    assert_eq!(
        part.header("content-range").as_deref(),
        Some("bytes 1000-1999/300000")
    );
    assert_eq!(part.body, file[1000..2000]);

    let tail = request(port, "GET", &path, &[("range", "bytes=-10")], b"");
    assert_eq!(tail.body, file[299_990..]);

    let outside = request(port, "GET", &path, &[("range", "bytes=400000-")], b"");
    assert_eq!(outside.status, 416);

    let head = request(port, "HEAD", &path, &[], b"");
    assert_eq!(head.status, 200);
    assert_eq!(head.header("content-length").as_deref(), Some("300000"));

    assert_eq!(
        request(
            port,
            "GET",
            "/api/audio/..%2Fuser%2Fsettings.json?token=owner",
            &[],
            b""
        )
        .status,
        404
    );
    assert_eq!(
        request(
            port,
            "GET",
            &format!("/api/audio/{}.m4a?token=owner", "0".repeat(64)),
            &[],
            b""
        )
        .status,
        404
    );
    assert_eq!(
        request(port, "GET", &format!("/api/audio/{id}"), &[], b"").status,
        401
    );

    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}
