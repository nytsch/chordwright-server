//! ChurchTools through the server: the token stays here, only named reading
//! routes go through, and a musician sees only their own dates.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use chordwright_server::{Can, ChurchTools, Member, Options, Server};
use serde_json::{json, Value};

fn request(port: u16, token: &str, path: &str) -> (String, String, Vec<u8>) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nhost: x\r\nauthorization: Bearer {token}\r\nconnection: close\r\n\r\n"
    )
    .unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    let at = answer.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&answer[..at]).to_string();
    (head[9..12].to_string(), head, answer[at + 4..].to_vec())
}

fn get(port: u16, token: &str, path: &str) -> (String, Value) {
    let (status, _, body) = request(port, token, path);
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

/// ChurchTools, as far as the server sees it: an answer by path, every request kept.
struct Fake {
    port: u16,
    seen: Arc<Mutex<Vec<String>>>,
}

fn fake(answer: fn(&str) -> (u16, &'static str, String)) -> Fake {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut head = String::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" || line.is_empty() {
                    break;
                }
                head.push_str(&line);
            }
            let path = head.split(' ').nth(1).unwrap_or("").to_string();
            // A write carries a body: read it, keep it with the head.
            let length = head
                .lines()
                .find_map(|l| {
                    l.to_lowercase()
                        .strip_prefix("content-length:")
                        .map(|n| n.trim().parse::<usize>().unwrap_or(0))
                })
                .unwrap_or(0);
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let head = format!("{head}\r\n{}", String::from_utf8_lossy(&body));
            kept.lock().unwrap().push(head);
            let (status, kind, body) = answer(&path);
            write!(
                stream,
                "HTTP/1.1 {status} X\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    Fake { port, seen }
}

fn event(id: u64, name: &str, people: &[u64]) -> Value {
    let services: Vec<Value> = people
        .iter()
        .map(|p| json!({ "id": p * 10, "personId": p, "name": "Band", "serviceId": p + 100, "agreed": true }))
        .collect();
    json!({ "id": id, "name": name, "startDate": "2026-12-06T09:30:00Z", "eventServices": services })
}

fn churchtools(path: &str) -> (u16, &'static str, String) {
    let json = "application/json";
    let path_only = path.split('?').next().unwrap();
    match path_only {
        "/api/whoami" => (
            200,
            json,
            json!({ "data": { "id": 5, "firstName": "Chordwright", "lastName": "Leser" } })
                .to_string(),
        ),
        "/api/events" => (
            200,
            json,
            json!({
                "data": [event(1, "Gottesdienst", &[11, 12]), event(2, "Lobpreisabend", &[11])],
                "meta": { "pagination": { "total": 2 } },
            })
            .to_string(),
        ),
        // Only one of the two services has a name the token may read.
        "/api/services" => (
            200,
            json,
            json!({ "data": [{ "id": 111, "name": "Schlagzeug" }, { "id": 5, "name": "Technik" }] }).to_string(),
        ),
        "/api/events/1" => (200, json, json!({ "data": event(1, "Gottesdienst", &[12]) }).to_string()),
        "/api/events/1/agenda" => (
            200,
            json,
            json!({ "data": { "id": 40, "isLocked": false, "items": [{ "id": 41, "type": "song", "title": "Lord I Need You", "song": { "songId": 77, "arrangementId": 3, "title": "Lord I Need You", "key": "A" } }] } })
                .to_string(),
        ),
        "/api/events/2" => (200, json, json!({ "data": event(2, "Lobpreisabend", &[]) }).to_string()),
        "/api/events/2/agenda" => (404, json, json!({ "message": "no agenda" }).to_string()),
        "/api/songs" if path.contains("name=Way%20Maker") => (
            200,
            json,
            json!({ "data": [{ "id": 88, "name": "Way Maker", "arrangements": [
                { "id": 80, "name": "Alt", "isDefault": false },
                { "id": 81, "name": "Standard", "isDefault": true } ] }] })
            .to_string(),
        ),
        "/api/events/1/agenda/items" => (201, json, json!({ "data": { "id": 500 } }).to_string()),
        "/api/songs" => (
            200,
            json,
            json!({ "data": [{ "id": 77, "name": "Lord I Need You", "arrangements": [{ "id": 3, "key": "A", "files": [] }] }] })
                .to_string(),
        ),
        "/api/songs/77" => (200, json, json!({ "data": { "id": 77, "name": "Lord I Need You" } }).to_string()),
        "/" if path.contains("filedownload") => (
            200,
            "text/plain; charset=utf-8",
            "{title: Lord I Need You}\n[A]Lord".into(),
        ),
        "/api/songs/66" => (401, json, json!({ "message": "Session expired" }).to_string()),
        _ => (404, json, "{}".into()),
    }
}

fn member(id: &str, can: Can, person: Option<u64>) -> Member {
    Member {
        id: id.into(),
        name: id.to_uppercase(),
        token: format!("{id}-token"),
        roles: Vec::new(),
        until: None,
        can,
        plays: true,
        ai: None,
        arrangements: vec![],
        groups: vec![],
        people: person
            .map(|p| ("churchtools".to_string(), json!(p)))
            .into_iter()
            .collect(),
    }
}

#[test]
fn dates_services_and_songs_come_through_the_server() {
    let dir = std::env::temp_dir().join(format!("cw-churchtools-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = Server::start(Options {
        dir: dir.clone(),
        token: "owner".into(),
        members: vec![
            member("lea", Can::Sets, Some(11)),
            member("max", Can::Read, Some(12)),
            member("ole", Can::Read, None),
        ],
        port: 0,
        ..Options::default()
    })
    .unwrap();
    let port = server.ready().port;

    // Without ChurchTools it is off.
    let (_, health) = get(port, "owner", "/api/health");
    assert_eq!(health["churchtools"], json!(false));
    assert_eq!(get(port, "owner", "/api/churchtools").0, "503");

    let ct = fake(churchtools);
    let token = "geheimer-login-token-0815";
    let mut config = ChurchTools::new(&format!("http://127.0.0.1:{}/", ct.port), token).unwrap();
    config.user = Some("Chordwright Leser".into());
    assert!(server.hub().set_churchtools(None, Some(config)));
    let (_, health) = get(port, "max-token", "/api/health");
    assert_eq!(health["churchtools"], json!(true));
    assert_eq!(health["member"]["churchtools"], json!(12));

    // Whom the token belongs to, asked with `Login <token>`.
    let (status, me) = get(port, "owner", "/api/churchtools");
    assert_eq!(status, "200");
    assert_eq!(me["user"]["firstName"], json!("Chordwright"));
    let first = ct.seen.lock().unwrap()[0].clone();
    assert!(first.starts_with("GET /api/whoami HTTP/1.1"), "{first}");
    assert!(
        first
            .to_lowercase()
            .contains(&format!("authorization: login {token}")),
        "{first}"
    );

    // The dates, each service with the musician who is that person.
    let (status, events) = get(
        port,
        "lea-token",
        "/api/churchtools/events?from=2026-12-01&to=2026-12-31&limit=50",
    );
    assert_eq!(status, "200");
    assert_eq!(events["data"].as_array().unwrap().len(), 2);
    let services = &events["data"][0]["eventServices"];
    assert_eq!(services[0]["member"], json!("lea"));
    assert_eq!(services[1]["member"], json!("max"));
    // And what ChurchTools calls the service, where it says so.
    assert_eq!(services[0]["serviceName"], json!("Schlagzeug"));
    assert_eq!(services[1].get("serviceName"), None);
    assert_eq!(events["meta"]["pagination"]["total"], json!(2));
    let asked = ct
        .seen
        .lock()
        .unwrap()
        .iter()
        .rfind(|r| r.starts_with("GET /api/events"))
        .unwrap()
        .clone();
    assert!(
        asked.starts_with(
            "GET /api/events?include=eventServices&from=2026-12-01&to=2026-12-31&limit=50 "
        ),
        "{asked}"
    );
    // Only the dates a person serves at.
    let (_, only) = get(port, "owner", "/api/churchtools/events?person=12");
    let names: Vec<&str> = only["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Gottesdienst"]);
    assert_eq!(
        get(port, "owner", "/api/churchtools/events?from=morgen").0,
        "400"
    );

    // One date: who serves, and the songs of its agenda; without one, null.
    let (_, one) = get(port, "owner", "/api/churchtools/events/1");
    assert_eq!(one["event"]["eventServices"][0]["member"], json!("max"));
    assert_eq!(one["agenda"]["items"][0]["song"]["songId"], json!(77));
    let (status, two) = get(port, "owner", "/api/churchtools/events/2");
    assert_eq!((status.as_str(), &two["agenda"]), ("200", &Value::Null));
    assert_eq!(get(port, "owner", "/api/churchtools/events/abc").0, "404");
    assert_eq!(get(port, "owner", "/api/churchtools/events/9").0, "404");

    // Songs, searched by name; one song; a file of an arrangement as it is.
    let (_, songs) = get(port, "owner", "/api/churchtools/songs?q=Lord%20I&page=1");
    assert_eq!(songs["data"][0]["id"], json!(77));
    let asked = ct.seen.lock().unwrap().last().unwrap().clone();
    assert!(
        asked.starts_with("GET /api/songs?page=1&name=Lord%20I "),
        "{asked}"
    );
    assert_eq!(
        get(port, "owner", "/api/churchtools/songs/77").1["data"]["name"],
        json!("Lord I Need You")
    );
    let file = format!("http://127.0.0.1:{}/?q=public/filedownload&id=4", ct.port);
    let (status, head, body) = request(
        port,
        "owner",
        &format!(
            "/api/churchtools/file?url={}",
            file.replace('&', "%26").replace('?', "%3F")
        ),
    );
    assert_eq!(status, "200");
    assert!(head.contains("text/plain"));
    assert_eq!(body, b"{title: Lord I Need You}\n[A]Lord");
    // The token goes to this ChurchTools and nowhere else.
    let before = ct.seen.lock().unwrap().len();
    for elsewhere in [
        "http://127.0.0.1:1/x".to_string(),
        format!("http://127.0.0.1:{}0/x", ct.port),
        "https://example.org/".to_string(),
    ] {
        let (status, _) = get(
            port,
            "owner",
            &format!("/api/churchtools/file?url={elsewhere}"),
        );
        assert_eq!(status, "400", "{elsewhere}");
    }
    assert_eq!(ct.seen.lock().unwrap().len(), before);

    // A musician opens the files of an arrangement, and only those.
    let asked = |path: &str| {
        format!(
            "/api/churchtools/file?url={}",
            format!("http://127.0.0.1:{}{path}", ct.port)
                .replace('&', "%26")
                .replace('?', "%3F")
        )
    };
    let (status, _, body) = request(port, "max-token", &asked("/?q=public/filedownload&id=4"));
    assert_eq!(
        (status.as_str(), body.as_slice()),
        ("200", &b"{title: Lord I Need You}\n[A]Lord"[..])
    );
    let before = ct.seen.lock().unwrap().len();
    for other in [
        "/api/persons",
        "/api/files/person/5",
        "/?q=public/filedownload&id=4/../..",
        "/api/files/song_arrangement/../x",
    ] {
        let (status, _, _) = request(port, "max-token", &asked(other));
        assert_eq!(status, "403", "{other}");
    }
    assert_eq!(
        ct.seen.lock().unwrap().len(),
        before,
        "nothing else goes to ChurchTools"
    );
    assert_eq!(
        get(
            port,
            "max-token",
            "/api/churchtools/file?url=https://example.org/"
        )
        .0,
        "400"
    );

    // A token ChurchTools no longer takes.
    let (status, no) = get(port, "owner", "/api/churchtools/songs/66");
    assert_eq!(status, "502");
    assert_eq!(no["reason"], json!("token"));

    // A musician who only reads: their own dates, nothing else.
    assert_eq!(get(port, "max-token", "/api/churchtools/events").0, "403");
    assert_eq!(get(port, "max-token", "/api/churchtools/songs").0, "403");
    let (status, mine) = get(port, "max-token", "/api/churchtools/mine?from=2026-12-01");
    assert_eq!(status, "200");
    assert_eq!(mine["data"].as_array().unwrap().len(), 1);
    assert_eq!(mine["data"][0]["name"], json!("Gottesdienst"));
    assert_eq!(get(port, "ole-token", "/api/churchtools/mine").0, "404");
    // Leaders find theirs the same way.
    let (_, leas) = get(port, "lea-token", "/api/churchtools/mine");
    assert_eq!(leas["data"].as_array().unwrap().len(), 2);
    assert_eq!(get(port, "owner", "/api/churchtools/mine").0, "404");

    // Reading only, and the token is in no answer.
    let (status, _, _) = {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(stream, "POST /api/churchtools/events HTTP/1.1\r\nhost: x\r\nauthorization: Bearer owner\r\nconnection: close\r\ncontent-length: 0\r\n\r\n").unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        (answer[9..12].to_string(), (), ())
    };
    assert_eq!(status, "405");
    for path in [
        "/api/health",
        "/api/band",
        "/api/churchtools",
        "/api/churchtools/events",
    ] {
        let (_, _, body) = request(port, "owner", path);
        assert!(!String::from_utf8_lossy(&body).contains(token), "{path}");
    }

    // Off again.
    assert!(server.hub().set_churchtools(None, None));
    assert_eq!(get(port, "owner", "/api/churchtools/events").0, "503");
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file ChurchTools sends on to its storage still comes through — under its own address; elsewhere it does not go.
#[test]
fn file_redirects_stay_on_the_instance() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let ct_port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            let mut cookie = false;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if first.is_empty() {
                    first = line.clone();
                }
                cookie |=
                    line.to_lowercase().starts_with("cookie: ") && line.contains("language=de");
                if line == "\r\n" || line.is_empty() {
                    break;
                }
            }
            let path = first.split(' ').nth(1).unwrap_or("").to_string();
            let answer = match path.as_str() {
                // Sets a cookie and asks again; with the cookie the file comes.
                "/?q=public/filedownload&id=4" if !cookie => "HTTP/1.1 302 Found\r\nset-cookie: language=de; Max-Age=60; path=/; HttpOnly; secure\r\nlocation: /?q=public/filedownload&id=4\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_string(),
                "/?q=public/filedownload&id=4" => "HTTP/1.1 200 OK\r\ncontent-type: application/pdf\r\ncontent-length: 4\r\nconnection: close\r\n\r\n%PDF".to_string(),
                "/?q=public/filedownload&id=1" => "HTTP/1.1 302 Found\r\nlocation: /storage/a.pdf\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_string(),
                "/?q=public/filedownload&id=2" => "HTTP/1.1 302 Found\r\nlocation: https://example.org/a.pdf\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_string(),
                "/?q=public/filedownload&id=3" => "HTTP/1.1 302 Found\r\nlocation: /?q=public/filedownload&id=3\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_string(),
                "/storage/a.pdf" => "HTTP/1.1 200 OK\r\ncontent-type: application/pdf\r\ncontent-length: 4\r\nconnection: close\r\n\r\n%PDF".to_string(),
                _ => "HTTP/1.1 500 X\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_string(),
            };
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    let dir = std::env::temp_dir().join(format!("cw-ct-redirect-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = Server::start(Options {
        dir: dir.clone(),
        token: "owner".into(),
        port: 0,
        ..Options::default()
    })
    .unwrap();
    let port = server.ready().port;
    let config = ChurchTools::new(
        &format!("http://127.0.0.1:{ct_port}"),
        "geheimer-login-token-0815",
    )
    .unwrap();
    assert!(server.hub().set_churchtools(None, Some(config)));
    let asked = |id: u32| {
        let url = format!("http://127.0.0.1:{ct_port}/?q=public/filedownload&id={id}")
            .replace('&', "%26")
            .replace('?', "%3F");
        request(port, "owner", &format!("/api/churchtools/file?url={url}"))
    };
    let (status, _, body) = asked(1);
    assert_eq!((status.as_str(), body.as_slice()), ("200", &b"%PDF"[..]));
    // Out of the instance: not followed, and the status is told.
    let (status, _, body) = asked(2);
    assert_eq!(status, "502");
    let said: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        (said["reason"].clone(), said["status"].clone()),
        (json!("failed"), json!(302))
    );
    // A circle ends after a few rounds.
    assert_eq!(asked(3).0, "502");
    // Redirected to itself once a cookie is set: the cookie goes along, the file comes.
    let (status, _, body) = asked(4);
    assert_eq!((status.as_str(), body.as_slice()), ("200", &b"%PDF"[..]));
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}

fn post(port: u16, token: &str, path: &str, body: &Value) -> (String, Value) {
    let body = body.to_string();
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        stream,
        "POST {path} HTTP/1.1\r\nhost: x\r\nauthorization: Bearer {token}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    let at = answer.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&answer[..at]).to_string();
    (
        head[9..12].to_string(),
        serde_json::from_slice(&answer[at + 4..]).unwrap_or(Value::Null),
    )
}

#[test]
fn a_set_goes_into_an_agenda_after_a_preview() {
    let dir = std::env::temp_dir().join(format!("cw-churchtools-agenda-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = Server::start(Options {
        dir: dir.clone(),
        token: "owner".into(),
        members: vec![
            member("lea", Can::Sets, Some(11)),
            member("max", Can::Read, Some(12)),
        ],
        port: 0,
        ..Options::default()
    })
    .unwrap();
    let port = server.ready().port;
    let ct = fake(churchtools);
    let config = ChurchTools::new(
        &format!("http://127.0.0.1:{}/", ct.port),
        "geheimer-login-token-0815",
    )
    .unwrap();
    assert!(server.hub().set_churchtools(None, Some(config)));
    let set = json!({ "songs": [{ "title": "Lord I need you" }, { "title": "Way Maker" }, { "title": "Gibt es nicht" }] });
    let writes = |ct: &Fake| {
        ct.seen
            .lock()
            .unwrap()
            .iter()
            .filter(|h| h.starts_with("POST"))
            .count()
    };

    // Only who leads.
    assert_eq!(
        post(port, "max-token", "/api/churchtools/events/1/agenda", &set).0,
        "403"
    );
    // A date without an agenda gets none.
    assert_eq!(
        post(port, "owner", "/api/churchtools/events/2/agenda", &set).0,
        "404"
    );

    // The preview writes nothing.
    let (status, plan) = post(port, "lea-token", "/api/churchtools/events/1/agenda", &set);
    assert_eq!(status, "200", "{plan}");
    let status: Vec<&str> = plan["songs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["status"].as_str().unwrap())
        .collect();
    assert_eq!(status, ["present", "add", "missing"]);
    assert_eq!(plan["songs"][1]["song"]["arrangementId"], json!(81));
    assert_eq!(plan["after"]["id"], json!(41));
    assert_eq!(writes(&ct), 0);

    // With `write` only the new song goes in, after the last song.
    let mut go = set.clone();
    go["write"] = json!(true);
    let (status, done) = post(port, "lea-token", "/api/churchtools/events/1/agenda", &go);
    assert_eq!(status, "200", "{done}");
    assert_eq!(done["written"], json!(1));
    let seen = ct.seen.lock().unwrap().clone();
    let sent: Vec<&String> = seen.iter().filter(|h| h.starts_with("POST")).collect();
    assert_eq!(sent.len(), 1);
    assert!(
        sent[0].starts_with("POST /api/events/1/agenda/items?after_id=41 HTTP/1.1"),
        "{}",
        sent[0]
    );
    assert!(sent[0].contains("Login geheimer-login-token-0815"));
    let body: Value = serde_json::from_str(sent[0].rsplit("\r\n").next().unwrap()).unwrap();
    assert_eq!(
        body,
        json!({ "type": "song", "arrangementId": 81, "title": "Way Maker" })
    );

    // Nothing else is written.
    assert_eq!(post(port, "owner", "/api/churchtools/songs", &set).0, "405");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The same ChurchTools through the neutral routes: the server's own shape.
#[test]
fn a_service_answers_in_one_shape() {
    let dir = std::env::temp_dir().join(format!("cw-services-ct-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = Server::start(Options {
        dir: dir.clone(),
        token: "owner".into(),
        members: vec![
            member("lea", Can::Sets, Some(11)),
            member("max", Can::Read, Some(12)),
        ],
        port: 0,
        ..Options::default()
    })
    .unwrap();
    let port = server.ready().port;

    // Nothing turned on: no service anywhere.
    assert_eq!(get(port, "owner", "/api/health").1["services"], json!([]));
    assert_eq!(
        get(port, "owner", "/api/services/churchtools/events").0,
        "503"
    );

    let ct = fake(churchtools);
    let config = ChurchTools::new(
        &format!("http://127.0.0.1:{}/", ct.port),
        "geheimer-login-token-0815",
    )
    .unwrap();
    assert!(server.hub().set_churchtools(None, Some(config)));
    let offered = json!([{ "id": "churchtools", "name": "ChurchTools",
        "can": ["events", "people", "songs", "files", "agenda"] }]);
    assert_eq!(get(port, "max-token", "/api/health").1["services"], offered);
    assert_eq!(get(port, "owner", "/api/services").1["services"], offered);

    let at = |path: &str| format!("/api/services/churchtools{path}");
    let (status, events) = get(port, "lea-token", &at("/events?from=2026-12-01"));
    assert_eq!(status, "200", "{events}");
    assert_eq!(
        events["events"][0],
        json!({ "id": "1", "name": "Gottesdienst", "start": "2026-12-06T09:30:00Z", "canceled": false,
            "duties": [
                { "service": "Schlagzeug", "person": "11", "member": "lea", "accepted": true },
                { "service": "", "person": "12", "member": "max", "accepted": true },
            ] })
    );
    assert_eq!(events["more"], json!(false));
    let (_, mine) = get(port, "max-token", &at("/mine"));
    assert_eq!(mine["events"].as_array().unwrap().len(), 1);

    let (_, one) = get(port, "owner", &at("/events/1"));
    assert_eq!(
        one["agenda"]["items"][0],
        json!({ "id": "41", "kind": "song", "title": "Lord I Need You", "songId": "77", "arrangementId": "3" })
    );
    assert_eq!(
        get(port, "owner", &at("/events/2")).1["agenda"],
        Value::Null
    );
    let (_, songs) = get(port, "owner", &at("/songs?q=Lord%20I"));
    assert_eq!(songs["songs"][0]["id"], json!("77"));
    assert_eq!(songs["songs"][0]["title"], json!("Lord I Need You"));
    assert_eq!(
        get(port, "owner", &at("/songs/77")).1["song"]["id"],
        json!("77")
    );
    // An id is an id: nothing else reaches the service.
    let before = ct.seen.lock().unwrap().len();
    assert_eq!(get(port, "owner", &at("/songs/7a")).0, "404");
    assert_eq!(ct.seen.lock().unwrap().len(), before);

    let (status, plan) = post(
        port,
        "lea-token",
        &at("/events/1/agenda"),
        &json!({ "songs": [{ "title": "Way Maker" }], "write": true }),
    );
    assert_eq!(status, "200", "{plan}");
    assert_eq!(plan["songs"][0]["song"]["arrangementId"], json!("81"));
    assert_eq!(plan["written"], json!(1));

    assert_eq!(get(port, "max-token", &at("/songs")).0, "403");
    assert_eq!(get(port, "owner", "/api/services/nix/events").0, "503");
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}
