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
