//! A library somebody makes for themselves with an invitation: only with the
//! code and the consent, and held to its storage.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};

use chordwright_server::{
    set_directory, Can, Directory, Hub, Library, Member, Options, Server, TERMS_VERSION,
};
use serde_json::{json, Value};

const OWNER: &str = "owner-token-that-is-long-enough";
const LEADER: &str = "leader-token-that-is-long-enough";

/// One hosted library at most; everything else is not asked here.
struct One {
    hub: Hub,
    dir: std::path::PathBuf,
    made: Mutex<usize>,
}

impl Directory for One {
    fn hosted_count(&self) -> usize {
        *self.made.lock().unwrap()
    }
    fn create_hosted(&self, name: &str, _: &str, _: u64) -> Result<Value, String> {
        self.hub.add(
            "neu",
            Library {
                dir: self.dir.clone(),
                token: LEADER.into(),
                backup_every: 0.0,
                backup_keep: 3,
            },
        )?;
        self.hub.set_quota("neu", 2000);
        *self.made.lock().unwrap() += 1;
        Ok(json!({ "id": "neu", "name": name, "token": LEADER }))
    }
    fn libraries(&self) -> Vec<Value> {
        vec![]
    }
    fn create_library(&self, _: &str) -> Result<Value, String> {
        Err("no".into())
    }
    fn rename_library(&self, _: &str, _: &str) -> Result<(), String> {
        Err("no".into())
    }
    fn new_library_token(&self, _: &str) -> Result<String, String> {
        Err("no".into())
    }
    fn remove_library(&self, _: &str) -> Result<(), String> {
        Err("no".into())
    }
    fn library_token(&self, _: &str) -> Option<String> {
        None
    }
    fn library_name(&self, _: &str) -> Option<String> {
        None
    }
    fn add_member(
        &self,
        _: &str,
        _: &str,
        _: &[String],
        _: Can,
        _: bool,
        _: u32,
    ) -> Result<Member, String> {
        Err("no".into())
    }
    fn edit_member(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: &[String],
        _: Can,
        _: bool,
        _: Option<u32>,
    ) -> Result<(), String> {
        Err("no".into())
    }
    fn set_member_groups(&self, _: &str, _: &str, _: &[String]) -> Result<(), String> {
        Err("no".into())
    }
    fn remove_member(&self, _: &str, _: &str) -> Result<(), String> {
        Err("no".into())
    }
}

fn ask(port: u16, token: &str, method: &str, path: &str, body: &str) -> (u16, Value) {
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
    (
        head[9..12].parse().unwrap(),
        serde_json::from_str(text).unwrap_or(Value::Null),
    )
}

#[test]
fn only_an_invitation_and_the_consent_make_a_library() {
    let base = std::env::temp_dir().join(format!("cw-signup-http-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let server = Server::start(Options {
        dir: base.join("main"),
        token: OWNER.into(),
        port: 0,
        ..Options::default()
    })
    .unwrap();
    let port = server.ready().port;
    set_directory(Arc::new(One {
        hub: server.hub(),
        dir: base.join("neu"),
        made: Mutex::new(0),
    }));
    let owner =
        |method: &str, path: &str, body: Value| ask(port, OWNER, method, path, &body.to_string());

    // Off until the operator has said who they are.
    assert_eq!(ask(port, "", "GET", "/api/signup", "").1["enabled"], false);
    let on = json!({ "enabled": true });
    assert_eq!(owner("POST", "/api/admin/signup", on.clone()).0, 409);
    let legal = json!({ "name": "Ich", "address": "Weg 1", "email": "a@b.de" });
    let r = owner("POST", "/api/admin/legal", legal);
    assert_eq!(r.0, 200, "{}", r.1);
    assert_eq!(owner("POST", "/api/admin/signup", on).0, 200);
    let code = owner("POST", "/api/admin/signup/codes", json!({})).1["code"]
        .as_str()
        .unwrap()
        .to_string();

    let wanted = |code: &str, consent: bool| {
        json!({ "code": code, "library": "Neu", "email": "x@y.de",
                "consent": consent, "terms": TERMS_VERSION })
        .to_string()
    };
    let signup = |body: String| ask(port, "", "POST", "/api/signup", &body);
    assert_eq!(signup(wanted(&code, false)).0, 400);
    assert_eq!(signup(wanted("wrong", true)).0, 403);
    let (status, made) = signup(wanted(&code, true));
    assert_eq!((status, made["token"].as_str()), (201, Some(LEADER)));
    assert_eq!(signup(wanted(&code, true)).0, 403);

    // Held to its storage; the main library is not.
    let big = json!({ "chordpro": "x".repeat(3000) }).to_string();
    assert_eq!(
        ask(port, LEADER, "PUT", "/i/neu/api/library/a", &big).0,
        507
    );
    // Auch eine Sicherung von Hand füllt keine volle Bibliothek weiter.
    std::fs::write(base.join("neu/voll"), [0u8; 3000]).unwrap();
    assert_eq!(
        ask(port, LEADER, "POST", "/i/neu/api/admin/backups", "").0,
        507
    );
}
