//! Libraries and administrators from `/admin`: the owner of the server makes a
//! library, the one who runs it manages its band and takes in new musicians who
//! scanned an invitation; neither reaches what is not theirs.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};

use chordwright_server::{set_directory, Can, Directory, Hub, Library, Member, Options, Server};
use serde_json::{json, Value};

const OWNER: &str = "owner-token-that-is-long-enough";

struct Fake {
    hub: Hub,
    base: std::path::PathBuf,
    libs: Mutex<Vec<(String, String, String)>>,
    members: Mutex<Vec<(String, Vec<Member>)>>,
}

impl Fake {
    fn change(&self, lib: &str, f: impl FnOnce(&mut Vec<Member>)) {
        let mut all = self.members.lock().unwrap();
        if !all.iter().any(|(l, _)| l == lib) {
            all.push((lib.to_string(), Vec::new()));
        }
        let (_, members) = all.iter_mut().find(|(l, _)| l == lib).unwrap();
        f(members);
        self.hub.set_members(
            if lib.is_empty() { None } else { Some(lib) },
            members.clone(),
        );
    }
}

impl Directory for Fake {
    fn libraries(&self) -> Vec<Value> {
        let mut out = vec![json!({ "id": "", "name": "Hauptbibliothek" })];
        for (id, name, _) in self.libs.lock().unwrap().iter() {
            out.push(json!({ "id": id, "name": name }));
        }
        out
    }
    fn create_library(&self, name: &str) -> Result<Value, String> {
        let id = name.to_lowercase().replace(' ', "-");
        let token = format!("token-of-{id}-0123456789");
        self.hub.add(
            &id,
            Library {
                dir: self.base.join(&id),
                token: token.clone(),
                backup_every: 0.0,
                backup_keep: 3,
            },
        )?;
        self.libs
            .lock()
            .unwrap()
            .push((id.clone(), name.into(), token));
        Ok(json!({ "id": id, "name": name }))
    }
    fn rename_library(&self, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn new_library_token(&self, _: &str) -> Result<String, String> {
        Err("not in the test".into())
    }
    fn remove_library(&self, id: &str) -> Result<(), String> {
        self.hub.remove(id);
        self.libs.lock().unwrap().retain(|(i, _, _)| i != id);
        Ok(())
    }
    fn library_token(&self, id: &str) -> Option<String> {
        self.libs
            .lock()
            .unwrap()
            .iter()
            .find(|(i, _, _)| i == id)
            .map(|l| l.2.clone())
    }
    fn library_name(&self, id: &str) -> Option<String> {
        if id.is_empty() {
            return Some("Hauptbibliothek".into());
        }
        self.libs
            .lock()
            .unwrap()
            .iter()
            .find(|(i, _, _)| i == id)
            .map(|l| l.1.clone())
    }
    fn add_member(
        &self,
        lib: &str,
        name: &str,
        roles: &[String],
        can: Can,
        plays: bool,
        _days: u32,
    ) -> Result<Member, String> {
        if name.trim().is_empty() {
            return Err("Ohne Namen geht es nicht.".into());
        }
        let n = self
            .members
            .lock()
            .unwrap()
            .iter()
            .map(|(_, m)| m.len())
            .sum::<usize>();
        let member = Member {
            id: format!("m{n}"),
            name: name.into(),
            token: format!("member-token-{n}-0123456789"),
            roles: roles.to_vec(),
            until: None,
            can,
            plays,
            ai: None,
            arrangements: vec![],
            groups: vec![],
            people: Default::default(),
        };
        self.change(lib, |m| m.push(member.clone()));
        Ok(member)
    }
    fn edit_member(
        &self,
        lib: &str,
        id: &str,
        name: &str,
        roles: &[String],
        can: Can,
        plays: bool,
        _ai: Option<u32>,
    ) -> Result<(), String> {
        self.change(lib, |m| {
            if let Some(m) = m.iter_mut().find(|m| m.id == id) {
                m.name = name.into();
                m.roles = roles.to_vec();
                m.can = can;
                m.plays = plays;
            }
        });
        Ok(())
    }
    fn set_member_groups(&self, lib: &str, id: &str, groups: &[String]) -> Result<(), String> {
        self.change(lib, |m| {
            if let Some(m) = m.iter_mut().find(|m| m.id == id) {
                m.groups = groups.to_vec();
            }
        });
        Ok(())
    }
    fn remove_member(&self, lib: &str, id: &str) -> Result<(), String> {
        self.change(lib, |m| m.retain(|m| m.id != id));
        Ok(())
    }
}

fn ask(port: u16, token: &str, method: &str, path: &str, body: &Value) -> (u16, String, Value) {
    let body = if body.is_null() {
        String::new()
    } else {
        body.to_string()
    };
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nhost: x\r\nauthorization: Bearer {token}\r\ncontent-type: application/json\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    let (head, text) = answer.split_once("\r\n\r\n").unwrap_or((&answer, ""));
    let status = head[9..12].parse().unwrap();
    (
        status,
        text.to_string(),
        serde_json::from_str(text).unwrap_or(Value::Null),
    )
}

#[test]
fn an_administrator_runs_their_library_and_takes_in_musicians() {
    let base = std::env::temp_dir().join(format!("cw-libadmin-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let server = Server::start(Options {
        dir: base.join("main"),
        token: OWNER.into(),
        port: 0,
        ..Options::default()
    })
    .unwrap();
    let port = server.ready().port;
    set_directory(Arc::new(Fake {
        hub: server.hub(),
        base: base.clone(),
        libs: Mutex::new(vec![]),
        members: Mutex::new(vec![]),
    }));

    // The owner of the server makes a library and fetches its administrator's access.
    let (status, _, made) = ask(
        port,
        OWNER,
        "POST",
        "/api/admin/libraries",
        &json!({ "name": "Gemeinde Nord" }),
    );
    assert_eq!(status, 201, "{made}");
    let id = made["id"].as_str().unwrap().to_string();
    let (_, _, access) = ask(
        port,
        OWNER,
        "GET",
        &format!("/api/admin/libraries/{id}/access"),
        &Value::Null,
    );
    let lib_token = access["token"].as_str().unwrap().to_string();
    let (_, _, all) = ask(port, OWNER, "GET", "/api/admin/libraries", &Value::Null);
    assert_eq!(all["libraries"].as_array().unwrap().len(), 2);

    // The administrator sees only their library, not the server.
    let at = |p: &str| format!("/i/{id}{p}");
    let (status, _, st) = ask(
        port,
        &lib_token,
        "GET",
        &at("/api/admin/status"),
        &Value::Null,
    );
    assert_eq!((status, st["scope"].as_str()), (200, Some("library")));
    for forbidden in [
        "/api/admin/libraries",
        "/api/admin/restart",
        "/api/admin/update",
        "/api/admin/log",
    ] {
        let method = if forbidden.ends_with("restart") || forbidden.ends_with("update") {
            "POST"
        } else {
            "GET"
        };
        assert_eq!(
            ask(port, &lib_token, method, &at(forbidden), &Value::Null).0,
            403,
            "{forbidden}"
        );
    }
    assert_eq!(
        ask(port, OWNER, "GET", &at("/api/admin/members"), &Value::Null).0,
        401,
        "the server's token is not theirs"
    );
    let (_, _, main) = ask(port, OWNER, "GET", "/api/admin/status", &Value::Null);
    assert_eq!(main["scope"], "server");
    assert_eq!(
        ask(port, &lib_token, "GET", "/api/admin/status", &Value::Null).0,
        401
    );

    // They add a musician, who reads but runs nothing.
    let (status, _, added) = ask(
        port,
        &lib_token,
        "POST",
        &at("/api/admin/members"),
        &json!({ "name": "Tom", "roles": ["D"], "can": "suggest" }),
    );
    assert_eq!(status, 201, "{added}");
    let tom = added["token"].as_str().unwrap().to_string();
    assert!(added["member"].get("token").is_none());
    assert_eq!(
        ask(port, &tom, "GET", &at("/api/band"), &Value::Null).0,
        200
    );
    assert_eq!(
        ask(port, &tom, "GET", &at("/api/admin/members"), &Value::Null).0,
        403
    );
    let (_, _, listed) = ask(
        port,
        &lib_token,
        "GET",
        &at("/api/admin/members"),
        &Value::Null,
    );
    assert_eq!(listed["members"][0]["name"], "Tom");
    assert!(!listed.to_string().contains(&tom), "no token in the list");

    // Groups: set on their own, the rest stays; the band sees them.
    let person = listed["members"][0]["id"].as_str().unwrap();
    let (status, _, edited) = ask(
        port,
        &lib_token,
        "POST",
        &at(&format!("/api/admin/members/{person}")),
        &json!({ "groups": ["Leader"] }),
    );
    assert_eq!(status, 200, "{edited}");
    assert_eq!(edited["member"]["groups"], json!(["Leader"]));
    assert_eq!(edited["member"]["can"], "suggest");
    let (_, _, band) = ask(port, &tom, "GET", &at("/api/band"), &Value::Null);
    assert_eq!(band["members"][0]["groups"], json!(["Leader"]));

    // An invitation: nothing without the code, then ask, wait, be let in once.
    let join = |method: &str, path: &str, body: &Value| {
        ask(port, "", method, &at(&format!("/api/join{path}")), body)
    };
    assert_eq!(
        join(
            "POST",
            "",
            &json!({ "code": "x", "name": "Lea", "consent": true })
        )
        .0,
        404,
        "off"
    );
    let (_, _, on) = ask(
        port,
        &lib_token,
        "POST",
        &at("/api/admin/join"),
        &json!({ "enabled": true }),
    );
    let code = on["code"].as_str().unwrap().to_string();
    assert_eq!(join("GET", "", &Value::Null).2["name"], "Gemeinde Nord");
    assert_eq!(
        join(
            "POST",
            "",
            &json!({ "code": "wrong", "name": "Lea", "consent": true })
        )
        .0,
        403
    );
    assert_eq!(
        join(
            "POST",
            "",
            &json!({ "code": code, "name": "Lea", "consent": false })
        )
        .0,
        400,
        "consent needed"
    );
    let (status, _, asked) = join(
        "POST",
        "",
        &json!({ "code": code, "name": "Lea", "roles": ["S"], "consent": true }),
    );
    assert_eq!(status, 201, "{asked}");
    let (rid, secret) = (
        asked["id"].as_str().unwrap().to_string(),
        asked["secret"].as_str().unwrap().to_string(),
    );
    assert_eq!(
        join("GET", &format!("/{rid}?secret={secret}"), &Value::Null).2["status"],
        "pending"
    );
    assert_eq!(
        join("GET", &format!("/{rid}?secret=nope"), &Value::Null).0,
        404
    );
    let (_, _, pending) = ask(
        port,
        &lib_token,
        "GET",
        &at("/api/admin/join"),
        &Value::Null,
    );
    assert_eq!(pending["requests"][0]["name"], "Lea");
    let (status, _, ok) = ask(
        port,
        &lib_token,
        "POST",
        &at(&format!("/api/admin/join/{rid}/approve")),
        &json!({ "can": "sets" }),
    );
    assert_eq!(status, 200, "{ok}");
    let (_, _, let_in) = join("GET", &format!("/{rid}?secret={secret}"), &Value::Null);
    assert_eq!(let_in["status"], "approved");
    let lea = let_in["token"].as_str().unwrap();
    assert_eq!(ask(port, lea, "GET", &at("/api/band"), &Value::Null).0, 200);
    assert!(
        join("GET", &format!("/{rid}?secret={secret}"), &Value::Null).2["token"].is_null(),
        "only once"
    );

    // Imprint and privacy notice: empty at first, public once the leader fills them in.
    let (status, page, _) = ask(port, "", "GET", &at("/impressum"), &Value::Null);
    assert_eq!(status, 200);
    assert!(page.contains("noch nicht eingetragen"));
    assert_eq!(
        ask(
            port,
            lea,
            "POST",
            &at("/api/admin/legal"),
            &json!({ "name": "x" })
        )
        .0,
        403,
        "a musician cannot edit it"
    );
    let (status, _, _) = ask(
        port,
        &lib_token,
        "POST",
        &at("/api/admin/legal"),
        &json!({ "name": "Gemeinde <Nord>", "address": "Weg 1\n12345 Ort", "email": "leitung@example.org", "churchtools": true }),
    );
    assert_eq!(status, 200);
    let (_, page, _) = ask(port, "", "GET", &at("/datenschutz"), &Value::Null);
    assert!(page.contains("Gemeinde &lt;Nord&gt;") && page.contains("ChurchTools"));
    assert!(!page.contains("Anthropic"));
    let (_, page, _) = ask(port, "", "GET", &at("/impressum"), &Value::Null);
    assert!(page.contains("leitung@example.org"));
    let (status, page, _) = ask(port, "", "GET", &at("/nutzungshinweise"), &Value::Null);
    assert_eq!(status, 200);
    assert!(page.contains("mailto:leitung@example.org"));

    // The page, and a QR code to hand it on.
    let (status, page, _) = ask(port, "", "GET", &at("/join"), &Value::Null);
    assert_eq!(status, 200);
    assert!(page.contains("Beitritt anfragen"));
    let (status, svg, _) = ask(
        port,
        &lib_token,
        "POST",
        &at("/api/admin/qr"),
        &json!({ "text": "https://x.test/join" }),
    );
    assert_eq!(status, 200);
    assert!(svg.starts_with("<svg"));

    // Taking the library away ends its administrator's access.
    assert_eq!(
        ask(
            port,
            OWNER,
            "DELETE",
            &format!("/api/admin/libraries/{id}"),
            &Value::Null
        )
        .0,
        204
    );
    assert_ne!(
        ask(
            port,
            &lib_token,
            "GET",
            &at("/api/admin/status"),
            &Value::Null
        )
        .0,
        200
    );
    let _ = std::fs::remove_dir_all(&base);
}
