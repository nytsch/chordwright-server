//! Audio files for playalongs: `/api/audio`.
//!
//! A file is kept under its content hash (`<sha256>.<ext>` in `audio/` next to
//! the databases), so the same recording uploaded twice is one file, a name
//! never points at other bytes, and a device may keep a copy for good. Nothing
//! here changes or removes a file; a song points at one by its address in a
//! playalong cue (`href`), which is a record like any other.
//!
//! - `POST /api/audio` with the file as body (`content-type: audio/…`, or
//!   `?ext=m4a`): owner, or a musician who may change songs. Answers
//!   `{ id, href, size, type }`.
//! - `GET`/`HEAD /api/audio/<id>`: anyone with access, `?token=` works for an
//!   audio element; `Range` is honoured, as players seek with it.
//!
//! - Admin (owner only, `/api/admin/audio`): `GET` lists the files with size,
//!   date and the songs that point at them (none: orphaned); `DELETE
//!   /<id>` removes one — a file still in use only with `?force=1`.
//!
//! Not part of the backups: they hold records, and a stem set is gigabytes.

use std::convert::Infallible;
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::task::{Context, Poll};

use bytes::Bytes;
use http_body_util::BodyExt;
use hyper::body::{Body as HttpBody, Frame, Incoming, SizeHint};
use hyper::{HeaderMap, Method, Response};
use serde_json::json;
use tokio::sync::mpsc;

use crate::http::{error, send, Body};

/// The largest file taken: a long stereo AAC is tens of MB, a FLAC stem of a
/// long song a few hundred.
pub const MAX_BYTES: u64 = 512 << 20;
const DIR: &str = "audio";
const CHUNK: usize = 256 << 10;

/// Endings taken, and how they are served.
const TYPES: &[(&str, &str)] = &[
    ("m4a", "audio/mp4"),
    ("aac", "audio/aac"),
    ("mp3", "audio/mpeg"),
    ("flac", "audio/flac"),
    ("wav", "audio/wav"),
    ("ogg", "audio/ogg"),
    ("opus", "audio/ogg"),
];

fn type_of(ext: &str) -> Option<&'static str> {
    TYPES.iter().find(|(e, _)| *e == ext).map(|(_, t)| *t)
}

fn ext_of(content_type: &str) -> Option<&'static str> {
    let t = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match t.as_str() {
        "audio/mp4" | "audio/x-m4a" | "audio/m4a" => Some("m4a"),
        "audio/aac" => Some("aac"),
        "audio/mpeg" | "audio/mp3" => Some("mp3"),
        "audio/flac" | "audio/x-flac" => Some("flac"),
        "audio/wav" | "audio/x-wav" | "audio/wave" => Some("wav"),
        "audio/ogg" => Some("ogg"),
        _ => None,
    }
}

/// `<64 hex>.<known ending>`, nothing else — so an id is never a path.
pub fn valid_id(id: &str) -> Option<(&str, &'static str)> {
    let (hash, ext) = id.split_once('.')?;
    let ok = hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    let content_type = type_of(ext)?;
    ok.then_some((hash, content_type))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Every file in `audio/` with what points at it, newest first. A file counts
/// as used when a record of either database holds its address; the names are
/// the songs (or, for a record that is no song map, the record) that hold it.
pub fn list(root: &Path, store: &crate::store::Store) -> serde_json::Value {
    let mut files: Vec<(String, u64, i64)> = Vec::new();
    if let Ok(dir) = fs::read_dir(root.join(DIR)) {
        for entry in dir.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if valid_id(&name).is_none() {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            let at = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as i64);
            files.push((name, meta.len(), at));
        }
    }
    files.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)));
    let ids: Vec<&str> = files.iter().map(|f| f.0.as_str()).collect();
    let used = references(store, &ids);
    let total: u64 = files.iter().map(|f| f.1).sum();
    let orphans: u64 = files
        .iter()
        .filter(|f| used.get(&f.0).is_none_or(Vec::is_empty))
        .map(|f| f.1)
        .sum();
    let list: Vec<serde_json::Value> = files
        .iter()
        .map(|(id, size, at)| {
            let by = used.get(id).cloned().unwrap_or_default();
            json!({
                "id": id,
                "href": format!("/api/audio/{id}"),
                "size": size,
                "modifiedAt": at,
                "usedBy": by,
                "orphan": by.is_empty(),
            })
        })
        .collect();
    json!({ "files": list, "bytes": total, "orphanBytes": orphans })
}

/// Which names hold each of `ids`.
fn references(
    store: &crate::store::Store,
    ids: &[&str],
) -> std::collections::HashMap<String, Vec<String>> {
    let mut used: std::collections::HashMap<String, Vec<String>> = Default::default();
    if ids.is_empty() {
        return used;
    }
    let titles = store.song_titles();
    for db in crate::store::DATABASES {
        let (records, _) = store.read_all_versioned(db);
        for (key, value) in &records {
            let Some(text) = value.as_str() else { continue };
            if !ids.iter().any(|id| text.contains(id)) {
                continue;
            }
            // A record that maps song ids to settings: name each song.
            let parsed: Option<serde_json::Value> = serde_json::from_str(text).ok();
            let map = parsed.as_ref().and_then(|v| {
                let v = v.get("data").unwrap_or(v);
                v.as_object().cloned()
            });
            let mut hits: Vec<(String, String)> = Vec::new();
            match map {
                Some(map) if db == "user" => {
                    for (entry, v) in &map {
                        let blob = v.to_string();
                        let name = titles.get(entry).cloned().unwrap_or_else(|| entry.clone());
                        for id in ids.iter().filter(|id| blob.contains(*id)) {
                            hits.push((id.to_string(), name.clone()));
                        }
                    }
                }
                _ => {
                    let name = store.label(db, key);
                    for id in ids.iter().filter(|id| text.contains(*id)) {
                        hits.push((id.to_string(), name.clone()));
                    }
                }
            }
            for (id, name) in hits {
                let names = used.entry(id).or_default();
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
    }
    used
}

/// `DELETE /api/admin/audio/<id>[?force=1]`.
pub fn remove(root: &Path, store: &crate::store::Store, id: &str, force: bool) -> Response<Body> {
    if valid_id(id).is_none() {
        return error(404, "not found");
    }
    let path = root.join(DIR).join(id);
    let Ok(size) = fs::metadata(&path).map(|m| m.len()) else {
        return error(404, "not found");
    };
    let by = references(store, &[id]).remove(id).unwrap_or_default();
    if !by.is_empty() && !force {
        return send(409, json!({ "error": "in use", "usedBy": by }));
    }
    match fs::remove_file(&path) {
        Ok(()) => send(200, json!({ "id": id, "freed": size, "wasUsedBy": by })),
        Err(e) => error(500, &e.to_string()),
    }
}

/// `/api/audio[/<id>]`.
pub async fn route(
    root: &Path,
    method: &Method,
    headers: &HeaderMap,
    query_ext: Option<String>,
    body: Incoming,
    rest: &[String],
    may_upload: bool,
) -> Response<Body> {
    match (rest, method) {
        ([], &Method::POST) if !may_upload => error(403, "read only"),
        ([], &Method::POST) => upload(root, headers, query_ext, body).await,
        ([id], &Method::GET | &Method::HEAD) => serve(root, id, headers, method == Method::HEAD),
        ([], _) | ([_], _) => error(405, "method not allowed"),
        _ => error(404, "not found"),
    }
}

async fn upload(
    root: &Path,
    headers: &HeaderMap,
    query_ext: Option<String>,
    mut body: Incoming,
) -> Response<Body> {
    let from_type = headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .and_then(ext_of);
    let ext = match query_ext.as_deref().map(str::to_ascii_lowercase) {
        Some(e) => match TYPES.iter().find(|(t, _)| *t == e) {
            Some((t, _)) => *t,
            None => return error(415, "unsupported audio type"),
        },
        None => match from_type {
            Some(e) => e,
            None => return error(415, "unsupported audio type"),
        },
    };
    let dir = root.join(DIR);
    if let Err(e) = fs::create_dir_all(&dir) {
        return error(500, &e.to_string());
    }
    let part = dir.join(format!(".upload-{}-{}.part", std::process::id(), unique()));
    let result = receive(&part, &mut body).await;
    let (digest, size) = match result {
        Ok(r) => r,
        Err(response) => {
            let _ = fs::remove_file(&part);
            return *response;
        }
    };
    if size == 0 {
        let _ = fs::remove_file(&part);
        return error(400, "empty");
    }
    let id = format!("{}.{ext}", hex(&digest));
    let target = dir.join(&id);
    if target.exists() {
        let _ = fs::remove_file(&part);
    } else if let Err(e) = fs::rename(&part, &target) {
        let _ = fs::remove_file(&part);
        return error(500, &e.to_string());
    }
    send(
        200,
        json!({
            "id": id,
            "href": format!("/api/audio/{id}"),
            "size": size,
            "type": type_of(ext),
        }),
    )
}

fn unique() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Writes the body to `part` while hashing it.
async fn receive(part: &Path, body: &mut Incoming) -> Result<(Vec<u8>, u64), Box<Response<Body>>> {
    let mut file = fs::File::create(part).map_err(|e| Box::new(error(500, &e.to_string())))?;
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    let mut size: u64 = 0;
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(|_| Box::new(error(400, "upload broke off")))?;
        let Ok(data) = frame.into_data() else {
            continue;
        };
        size += data.len() as u64;
        if size > MAX_BYTES {
            return Err(Box::new(error(413, "too large")));
        }
        hash.update(&data);
        file.write_all(&data)
            .map_err(|e| Box::new(error(500, &e.to_string())))?;
    }
    file.sync_all()
        .map_err(|e| Box::new(error(500, &e.to_string())))?;
    Ok((hash.finish().as_ref().to_vec(), size))
}

/// `bytes=a-b`, `bytes=a-`, `bytes=-n` of a file of `len` bytes, as an
/// inclusive range. `None` without a usable range (then the whole file),
/// `Some(Err)` for one outside the file.
pub fn parse_range(value: &str, len: u64) -> Option<Result<(u64, u64), ()>> {
    let spec = value.trim().strip_prefix("bytes=")?;
    // Several ranges: only the first, which is all players ask for.
    let spec = spec.split(',').next()?.trim();
    let (a, b) = spec.split_once('-')?;
    let (a, b) = (a.trim(), b.trim());
    if len == 0 {
        return Some(Err(()));
    }
    let range = if a.is_empty() {
        let n: u64 = b.parse().ok()?;
        if n == 0 {
            return Some(Err(()));
        }
        (len.saturating_sub(n), len - 1)
    } else {
        let start: u64 = a.parse().ok()?;
        let end = if b.is_empty() {
            len - 1
        } else {
            b.parse::<u64>().ok()?.min(len - 1)
        };
        (start, end)
    };
    Some(if range.0 > range.1 || range.0 >= len {
        Err(())
    } else {
        Ok(range)
    })
}

fn serve(root: &Path, id: &str, headers: &HeaderMap, head: bool) -> Response<Body> {
    let Some((_, content_type)) = valid_id(id) else {
        return error(404, "not found");
    };
    let path: PathBuf = root.join(DIR).join(id);
    let Ok(len) = fs::metadata(&path).map(|m| m.len()) else {
        return error(404, "not found");
    };
    let range = headers
        .get("range")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| parse_range(v, len));
    let builder = Response::builder()
        .header("content-type", content_type)
        .header("accept-ranges", "bytes")
        .header("access-control-allow-origin", "*")
        .header("access-control-allow-headers", "authorization, range")
        .header(
            "access-control-expose-headers",
            "content-length, content-range, accept-ranges",
        )
        // The name is the content: it never changes.
        .header("cache-control", "private, max-age=31536000, immutable");
    let (status, start, end, builder) = match range {
        Some(Err(())) => {
            return Response::builder()
                .status(416)
                .header("content-range", format!("bytes */{len}"))
                .header("access-control-allow-origin", "*")
                .body(empty())
                .expect("valid response")
        }
        Some(Ok((a, b))) => (
            206,
            a,
            b,
            builder.header("content-range", format!("bytes {a}-{b}/{len}")),
        ),
        None => (200, 0, len.saturating_sub(1), builder),
    };
    let count = if len == 0 { 0 } else { end - start + 1 };
    let builder = builder
        .status(status)
        .header("content-length", count.to_string());
    if head || count == 0 {
        return builder.body(empty()).expect("valid response");
    }
    builder
        .body(BodyExt::boxed(FileBody::open(path, start, count)))
        .expect("valid response")
}

fn empty() -> Body {
    BodyExt::boxed(http_body_util::Empty::<Bytes>::new())
}

/// A file part, read on a thread of its own and sent in chunks.
struct FileBody {
    rx: mpsc::Receiver<Bytes>,
    left: u64,
}

impl FileBody {
    fn open(path: PathBuf, start: u64, count: u64) -> Self {
        let (tx, rx) = mpsc::channel::<Bytes>(4);
        std::thread::spawn(move || {
            let Ok(mut file) = fs::File::open(&path) else {
                return;
            };
            if file.seek(SeekFrom::Start(start)).is_err() {
                return;
            }
            let mut left = count;
            let mut buf = vec![0u8; CHUNK];
            while left > 0 {
                let want = (left as usize).min(CHUNK);
                match file.read(&mut buf[..want]) {
                    Ok(0) | Err(_) => return,
                    Ok(n) => {
                        left -= n as u64;
                        if tx.blocking_send(Bytes::copy_from_slice(&buf[..n])).is_err() {
                            return; // the listener went away
                        }
                    }
                }
            }
        });
        Self { rx, left: count }
    }
}

impl HttpBody for FileBody {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
        match self.rx.poll_recv(cx) {
            Poll::Ready(Some(b)) => {
                self.left = self.left.saturating_sub(b.len() as u64);
                Poll::Ready(Some(Ok(Frame::data(b))))
            }
            Poll::Ready(None) => Poll::Ready(None),
            Poll::Pending => Poll::Pending,
        }
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(self.left)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_hashes_with_a_known_ending() {
        let h = "a".repeat(64);
        assert_eq!(
            valid_id(&format!("{h}.m4a")).map(|v| v.1),
            Some("audio/mp4")
        );
        assert!(valid_id(&format!("{h}.exe")).is_none());
        assert!(valid_id(&format!("{}.m4a", "A".repeat(64))).is_none());
        assert!(valid_id("../../user/settings.json").is_none());
        assert!(valid_id(&format!("{}.m4a", "a".repeat(63))).is_none());
    }

    #[test]
    fn listing_finds_orphans_and_deleting_guards_use() {
        let dir = std::env::temp_dir().join(format!("cw-audio-unit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let store = crate::store::Store::new(&dir);
        store.ensure_layout().unwrap();
        fs::create_dir_all(dir.join(DIR)).unwrap();
        let used = format!("{}.m4a", "a".repeat(64));
        let lost = format!("{}.mp3", "b".repeat(64));
        fs::write(dir.join(DIR).join(&used), b"1234").unwrap();
        fs::write(dir.join(DIR).join(&lost), b"12").unwrap();
        fs::write(dir.join(DIR).join("notes.txt"), b"x").unwrap();
        let cue = format!(r#"{{"s1":{{"cues":[{{"href":"/api/audio/{used}"}}]}}}}"#);
        store
            .write("user", "songSettings", &cue, crate::store::Expect::Any)
            .unwrap();
        let got = list(&dir, &store);
        let files = got["files"].as_array().unwrap();
        assert_eq!(files.len(), 2);
        let find = |id: &str| files.iter().find(|f| f["id"] == id).unwrap().clone();
        assert_eq!(find(&used)["orphan"], false);
        assert_eq!(find(&used)["usedBy"][0], "s1");
        assert_eq!(find(&lost)["orphan"], true);
        assert_eq!(got["orphanBytes"], 2);
        assert_eq!(remove(&dir, &store, &used, false).status(), 409);
        assert!(dir.join(DIR).join(&used).exists());
        assert_eq!(remove(&dir, &store, &lost, false).status(), 200);
        assert_eq!(remove(&dir, &store, &lost, false).status(), 404);
        assert_eq!(remove(&dir, &store, &used, true).status(), 200);
        assert_eq!(remove(&dir, &store, "../x", true).status(), 404);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ranges() {
        assert_eq!(parse_range("bytes=0-99", 1000), Some(Ok((0, 99))));
        assert_eq!(parse_range("bytes=500-", 1000), Some(Ok((500, 999))));
        assert_eq!(parse_range("bytes=-100", 1000), Some(Ok((900, 999))));
        assert_eq!(parse_range("bytes=900-5000", 1000), Some(Ok((900, 999))));
        assert_eq!(parse_range("bytes=1000-", 1000), Some(Err(())));
        assert_eq!(parse_range("bytes=5-2", 1000), Some(Err(())));
        assert_eq!(parse_range("bytes=0-1,5-9", 1000), Some(Ok((0, 1))));
        assert_eq!(parse_range("items=0-1", 1000), None);
        assert_eq!(parse_range("bytes=x-1", 1000), None);
    }

    #[test]
    fn content_types_map_to_endings() {
        assert_eq!(ext_of("audio/x-m4a"), Some("m4a"));
        assert_eq!(ext_of("Audio/FLAC; foo=bar"), Some("flac"));
        assert_eq!(ext_of("application/octet-stream"), None);
    }
}
