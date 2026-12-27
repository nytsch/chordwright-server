# chordwright-server

The data server for Chordwright, a songbook app for
ChordPro charts. Point the app at it and your songs stop being rows in a
browser's storage and become `.chordpro` files in a folder — files you can open,
grep, diff, version and sync — shared by every device that connects.

- **One small program.** Rust, one static file of about 3 MB, nothing to install
  next to it. The Chordwright desktop app runs the very same server inside itself.
- **Real files.** One `.chordpro` file per song; everything else pretty-printed JSON.
- **Live.** Edit a song in any editor and an open app updates while you look.
- **Safe for more than one device.** Every record has a revision; a write based
  on an old one is refused with `412` instead of overwriting someone else's edit.
- **Home Assistant add-on** included, with a token and https out of the box.

## Quick start

Pick one.

**The program** — download `chordwright-server-<target>` for your system from
the [latest release](https://github.com/nytsch/chordwright-server/releases/latest),
or build it with [Rust](https://rustup.rs):

```sh
chordwright-server --dir ./data
cargo run --release -- --dir ./data     # from this repository
```

**Docker Compose** — `compose.yaml` in this repository, songs in `./data`:

```sh
docker compose up -d --build
docker compose logs      # the token, and where the CA certificate is
```

Same image as the Home Assistant add-on (the release's Linux program for
`BUILD_VERSION` in `compose.yaml`), so it speaks https
with its own small certificate authority. Install `./data/chordwright-ca.crt`
once (macOS: Keychain → *Always Trust*), then connect the app to
`https://localhost:4174`. Plain http would not do: Safari lets no https page
talk to `http://localhost`.

**A VPS with a domain** — `compose.vps.yaml` puts [Caddy](https://caddyserver.com)
in front: a Let's Encrypt certificate for your domain, so no device has to
install a CA. Put `CHORDWRIGHT_DOMAIN=songs.example.org` in `.env`, point the
domain's DNS at the server, open ports 80 and 443, then
`docker compose -f compose.vps.yaml up -d --build`. The server itself is not
published; only Caddy reaches it. The add-on's web UI is not available there.

**Home Assistant** — add this repository under *Settings → Add-ons → Add-on
Store → ⋮ → Repositories*, then install **Chordwright Data**. Step by step, in
German: [chordwright-data/DOCS.md](chordwright-data/DOCS.md).

Then in the app: **Einstellungen → Datenquelle**, enter the address (and the
token, if you set one), *Testen*, *Verbinden*. The app reloads and now reads and
writes that folder.

## One server, three places

- **The program** (`src/main.rs`): every release carries it per platform, named
  by Rust target — `chordwright-server-x86_64-unknown-linux-musl`,
  `…-aarch64-unknown-linux-musl` (static), `…-aarch64-apple-darwin`,
  `…-x86_64-apple-darwin`, `…-x86_64-pc-windows-msvc.exe`.
- **The Home Assistant add-on**: the same program, `--addon`
  (`src/addon.rs`), with a web UI behind *Open Web UI* (`src/panel.rs`): every
  library with its songs, sets, connected devices, last changes, backups,
  open stages, proposals to accept and who used it when (`src/usage.rs`); a QR code to connect a device; and more libraries, added,
  renamed, given a new token or removed there (`src/instances.rs`). Its image fetches the static Linux file of the release that
  matches the add-on's version and checks it against `SHA256SUMS`; nothing is
  compiled on the Home Assistant machine. So a release comes first (tag →
  `release.yml`), the version bump on `main` second.
- **The Chordwright desktop app**, for a library kept as a folder on that
  machine: it depends on this crate (pinned to a commit) and runs the server
  in its own process — `Server::start` in `src/lib.rs`.

Up to 1.7.0 this was a Node server. The files on disk, the routes, the answers
and the add-on's certificate authority are the same: a folder, a token and an
installed CA carry over as they are.

## More than one library

One server can serve more libraries on the same port, each under `/i/<id>`
with a folder, a token, backups, a change journal and a shared stage of its
own — two bands, a choir, a test library. An app connects to
`https://host:4174/i/<id>` as to any other server; it only ever appends
`/api/…` to the address, so nothing changes there. A token opens its own
library only. `/ca.crt` is the same for all of them.

From Rust: `server.hub().add(id, Library { dir, token, … })`, `remove(id)`,
`stats(Some(id))` (songs, sets, bytes, open event streams, backups, recent
changes, stage rooms). The Home Assistant add-on keeps its list in
`/data/instances.json` and the folders next to the main one in share
(`share/chordwright-<id>`); removing one there only stops serving it — the
folder stays, and adding one with the same name brings it back.

## Administrators and invitations

With `CHORDWRIGHT_FEEDBACK_TOKEN` set, `/admin` also shows the *Postfach*: the
feedback collected by the Chordwright feedback service, passed through, never
stored (`GET /api/admin/feedback`, `POST`/`DELETE …/:id`, main owner only). Only
the operator of that service has the token.

With `CHORDWRIGHT_AI_TOKEN` set, it shows *KI*: the API key, the access
password (or none), the limits and the usage of the song-writing AI service
(`GET`/`POST /api/admin/ai`, main owner only, passed through and never stored).

With the add-on or the VPS setup, `/admin` is the one place to run the server
(`src/admin.html`, `src/manage.rs`):

- **The owner of the server** (the main token) makes libraries
  (*Bibliotheken*), hands each one's administrator a link
  `https://host/i/<id>/admin#token=…` — the token sits after the `#`, which a
  browser never sends — and sees the server itself under *System*: update,
  restart, log.
- **An administrator** (the holder of a library's token) opens `/i/<id>/admin`
  and sees only that library: its band, proposals, changes and backups. They
  add musicians, invite them with a QR code, and connect Chordwright to the
  library to manage the songs online. Restart, update, the server's log and
  the other libraries answer 403 to them.
- **Invitations:** an administrator switches an invitation on (`POST
  /api/admin/join`) and hands out `https://host/i/<id>/join#c=<code>` as a QR
  code. Whoever scans it enters a name and instruments and confirms a short
  privacy notice and that they only add songs they may; nothing is created
  until the administrator approves. The new musician's token goes once to the
  device that asked (`GET /api/join/:id?secret=`); the secret is kept only as a
  hash. Wrong codes cost time, open requests are limited, and they expire
  after seven days. A rejected request loses its name at once.

```
POST   /api/admin/libraries  ← { name }                         → 201 { id, name }   (main token only)
GET    /api/admin/libraries/:id/access                          → { id, name, token }
POST   /api/admin/libraries/:id/{rename,token}   DELETE /api/admin/libraries/:id
GET    /api/admin/members    POST …/members  POST …/members/:id  DELETE …/members/:id
GET    /api/admin/join       POST …/join ← { enabled?, rotate? }  POST …/join/:id/approve  DELETE …/join/:id
POST   /api/admin/qr         ← { text }                          → SVG   (the text may carry a token: never in the URL)
GET    /api/join · POST /api/join ← { code, name, roles?, consent } · GET /api/join/:id?secret=   (public, code-protected)
```

Where the program reports a directory of libraries (`set_directory`, the
add-on and the VPS do), these routes exist; for the desktop app and a plain
server they do not. Templates for the privacy notice an operator needs are in
[docs/DATENSCHUTZ-BETREIBER.md](docs/DATENSCHUTZ-BETREIBER.md).

## What the folder looks like

```
data/
  library/
    index.json                    the song entries (title, key, tempo, which file)
    songs/
      lobe-den-herren.chordpro    the file itself — the whole point
      _documents.json             where each file came from
  user/
    songSettings.json             per-song settings: transpose, arrangements, stage cues
    setlists.json
    tags.json
    …                             one file per preference record
  backups/
    20260928-101530/              a snapshot: backup.json, library/, user/
```

A key-value dump would have written the ChordPro text JSON-escaped inside a
`.json` file — technically a file, useless to a human. So the key `doc.<id>` is
special-cased into `songs/<id>.chordpro` holding the text and nothing else. The
two fields that are not in the file (`origin`, and the envelope version that
wrote it) live in `_documents.json`, so a round trip through the server changes
nothing. Everything else is stored as pretty-printed JSON, exactly as the app
wrote it.

## What you can do with the folder

- **Edit a song in any editor.** Save it, and an open app updates — file watch →
  server-sent event → the app re-reads that one record.
- **Drop a `.chordpro` file in.** The next time an app starts, it appears as a
  song, with title, key and tempo taken from its own directives.
- **`git init`.** The library is now text under version control, with a
  readable diff per song.
- **rsync, Syncthing, a NAS.** It is a folder.

## Options

| Flag | Default | |
|---|---|---|
| `--dir` | `./data` | the folder to serve |
| `--port` | `4174` | |
| `--host` | `127.0.0.1` | loopback only unless you say otherwise |
| `--token` | none | required as `Authorization: Bearer …` or `?token=` |
| `--insecure` | off | allow a non-loopback host with no token |
| `--cert`, `--key` | none | PEM files; serve https instead of http (both or neither) |
| `--ca-file` | none | PEM of the CA that signed `--cert`, served at `GET /ca.crt` (public) |
| `--backup-every` | `24` | hours between automatic snapshots, taken only when something changed; `0` = on request only |
| `--backup-keep` | `14` | how many automatic snapshots are kept |
| `--ready-json` | off | once listening, print one line `{"ready":true,"url","port","dir"}` instead of the banner |
| `--addon` | off | start as the Home Assistant add-on: options from `/data/options.json`, see `src/addon.rs` |
| `--exit-with-stdin` | off | exit when stdin closes — the program that started the server is gone |
| `--own-ca` | none | a folder: https with a certificate authority of its own kept there (as the add-on does), the CA at `GET /ca.crt` |
| `--hostnames` | none | extra names or addresses for that certificate, comma-separated |
| `--loopback-port` | none | also plain http on `127.0.0.1` at this port (`0` = any) — for the program that started the server |
| `--plain-port` | none | also plain http on `--host` at this port (`0` = any) — for a browser without the CA; the token crosses the network unencrypted |
| `--site` | none | a folder served under `/` (the app for a browser); unknown paths without a dot get its `index.html` |
| `--members` | none | a JSON file with the musicians, `[{ id, name, token, roles, until, can }]` (see [The band](#the-band)) |
| `--pairing` | none | a code (or `auto` for six random digits) a browser trades for a guest token at `POST /api/pair` |
| `--stage-only` | off | only the shared stage: `/api/health` (with `stageOnly: true`, no databases), `/api/time`, `/api/stage…`, `/api/events`, `/api/pair`, `/ca.crt`; everything else is 404 `stage only`. For a laptop on stage without internet, while the library lives elsewhere |

`--port 0` lets the system pick a free port; `--ready-json` says which.

With a CA (`--own-ca`, `--ca-file`) and a host beyond loopback, `--ready-json`
gives `lan.pin` and the banner a `pin` line: SHA-256 over the CA certificate
(DER, as `/ca.crt` serves it), base64url without padding. A QR code carries it
as `&pin=`, and an app that pins it trusts exactly this authority for that
server, without anyone installing the CA. The pin stays as long as the CA
does (ten years); a new address only reissues the server certificate.

Shared in a network the way the desktop app does it — https outside under
this machine's names (`<name>.local`, its IPv4 addresses), its own CA, and http
on loopback for the app's own window, which cannot be made to trust that CA:

```sh
chordwright-server --dir ~/Songs --host 0.0.0.0 --port 4174 --token $(openssl rand -hex 16) \
  --own-ca ~/.chordwright-ca --loopback-port 0 --ready-json
# {"ready":true,"url":"http://127.0.0.1:52011",…,"lan":{"port":4174,"urls":["https://studio.local:4174",…],"ca":true}}
```

Binding to anything but loopback without a token is **refused**, not warned
about: an open port in a venue's wifi puts every song within reach of anyone on
it, and a warning scrolls past. For a phone on the same network:

```sh
chordwright-server --dir ./data --host 0.0.0.0 --token $(openssl rand -hex 16)
```

**The app for a browser on another computer** — no install, no certificate:
the program that starts the server hands in the app's files (`--site`, or
`Options::site` from Rust, as the desktop app does with a build embedded in
itself), a plain http port and a pairing code. The browser opens
`http://<name>.local:<plain-port>`, the page asks for the code and trades it
for a guest token: a token made from the server's and the code (HMAC), so the
server's own token never leaves the program, and one that keeps working across
restarts started with the same code. Another code, or no pairing, and every
guest token is refused. Five
wrong codes shut pairing for 30 seconds.

```sh
chordwright-server --dir ~/Songs --host 0.0.0.0 --token $(openssl rand -hex 16) \
  --site ./dist-lite --plain-port 4180 --pairing auto
```

**https:** the app is usually opened over `https://`, and a browser will not let
an https page talk to an `http://` server anywhere but on the same machine
(mixed content). On a network, pass `--cert` and `--key`. The Home Assistant
add-on does this for you — with the certificates in `/ssl`, or with a small
certificate authority of its own: it issues the server a certificate for its
actual addresses and hands the CA out at `/ca.crt`, to be installed once per
device. Unlike a self-signed certificate that has to be clicked through, that
also works for an app on an iPhone home screen.

## API

```
GET    /api/health                → { ok, databases, dir, watching, revisions, backups, changes, stage, pairing, access?, until? }   (public; `access` only with a token)
POST   /api/pair                  ← { code }  → { token } | 403 wrong | 429 { retryAfter } | 404 pairing off   (public)
GET    /*                         → the app's files, with --site   (public)
GET    /api/:db                   → { key: value }
GET    /api/:db?revs=1            → { records: { key: value }, revs: { key: rev }, changes: { key: change } }
GET    /api/:db/record/:key       → { value, rev, change } | 404 { rev: null, change }
GET    /api/:db/record/:key?quiet=1  → a miss as 200 { value: null, rev: null, change, missing: true }
PUT    /api/:db/record/:key       ← the raw value string            → 204, ETag
DELETE /api/:db/record/:key                                          → 204
GET    /api/events                → SSE: {"db","key","client"} per change
GET    /ca.crt                    → the CA certificate, DER   (public; only with --ca-file or --own-ca)
GET    /api/backups               → { backups: [{ id, createdAt, reason, songs, sets, bytes }], everyHours, keep }
POST   /api/backups               → a snapshot now                   → 201 { id, … }
POST   /api/backups/:id/restore   → { restored, safety }
DELETE /api/backups/:id                                              → 204 | 404
GET    /api/changes?limit=50      → { changes: [{ db, key, at, by, action, detail? }] }   newest first; `detail` says what a write changed (`src/describe.rs`), a write that changed nothing is not listed
GET    /api/changes?db=&key=      → { change: { at, by, action } | null }
GET    /api/time                  → { now }   the server's clock in ms
GET    /api/stage                 → { now, rooms: [{ room, leader: { name } | null, followers: n, rev, touched }] }
GET    /api/stage/:room           → { room, leader: { client, name, until } | null, followers: [{ client, name, attached }], state, rev, now }
POST   /api/stage/:room/lead      ← { name?, force? }  → 200 snapshot | 409 snapshot (someone else leads)
DELETE /api/stage/:room/lead                                         → 200 snapshot
PUT    /api/stage/:room           ← { state }          → 200 snapshot | 403 not the leader | 409 nobody leads
POST   /api/stage/:room/here      ← { name?, attached? } → 200 snapshot   (a follower is there)
DELETE /api/stage/:room/here                                         → 200 snapshot
POST   /api/stage/:room/nudge     ← { state, name? }    → 200 snapshot | 409   (a co-leader asks the leader; the room carries the latest as `nudge: { id, client, name, state, at }`)
```

Every route also exists under `/i/<id>` for a library added with `Hub::add`.

`:db` is `library` or `user`. Keys are file names: letters, digits, `.`, `_`,
`-`, starting with a letter or digit. Clients send `X-Chordwright-Client` on
writes and the id comes back on the event, so a client does not react to its own
change. The token goes in the query string for `/api/events`, since
`EventSource` cannot send headers.

### Revisions

Every record has a revision: a hash of its bytes on disk (for a song, of the
ChordPro text alone). Not a timestamp — clocks differ between devices, and a
hash changes by itself when someone edits the file by hand.

`PUT` and `DELETE` can be made conditional:

- `If-Match: "<rev>"` — only if the record is still that revision;
- `If-None-Match: *` — only if it does not exist yet.

If not, nothing is written and the answer is `412` with `{ value, rev }` — what
is there now, so the client can merge or ask. Writing exactly the bytes already
there is never a conflict. Removing what is already gone succeeds. Without
either header a write is unconditional, as it was before revisions existed.

A client should only send these headers once the server has shown that it keeps
revisions — `revisions: true` in `/api/health`, a `rev` in any read, or
`rev: null` on a 404. An older server rejects them in the CORS preflight.

What the Chordwright app does with a `412`: a song text becomes a question to
the user (keep mine, take theirs, keep both); every other record is JSON and is
merged three ways on the revision the write was based on — per key, per `id` in
lists, `tags` as sets — and the user is asked only where both sides changed the
same field differently.

## Who changed what

Writes may carry `X-Chordwright-User: <name>` (URI-encoded — names are not
Latin-1). The server keeps the last change to every record — `at`, `by`,
`action` (`write`, `remove`, `file` for a file saved by hand, `restore`) — and
a list of the recent ones, in `.chordwright/changes.json`. Several saves of the
same record by the same person within five minutes are one entry in that list.
It is a label, not an account: whoever holds the token can write under any name.

## The band

A library can be opened by its musicians, each with a token of their own
(`Member { id, name, token, roles, until, can, plays }`). A musician reads every
record, follows the change stream and plays along on the shared stage (lead
and follow), and writes their own answers, `user/availability.<id>` — always
under their own name in the change journal. `can` says what else:

| `can` | may also write |
|---|---|
| `read` (default) | nothing |
| `suggest` | nothing directly — changes to anything as [proposals](#proposals) the owner accepts |
| `sets` | `user/setlists`, `user/lineups` |
| `all` | every `user` record, and `library` records — but no `DELETE` there, and no `library/index` that leaves out a song it had (by `chordProId`) |
| `admin` | as `all`, and sees, accepts and rejects everyone's [proposals](#proposals) — except a change that removes a song, which stays open for the owner |

Another musician's answers, deleting songs and anything under `/api/backups`
stay the owner's. Anything not allowed is `403 { error: "read only" }`. Their access can end at a given time, after
which every route answers `401 { error: "expired" }`; taking them off the list
answers `401 unauthorised`. Either way their open event streams end.

`plays` (default `true`) says whether they play: asked when they can and put
into sets. With `false` they only read along — as `can` allows, so proposing
songs too with `suggest` — the app leaves them out of the planning, and
`user/availability.<id>` is refused for them (`403`), also in a proposal.
`/api/band` and `/api/health` carry it.

`roles` are letters: `D` drum, `P` piano, `A` acoustic guitar, `E` electric
guitar, `B` bass, `S` singer.

```
GET    /api/band    → { roles: [{ id, name }], members: [{ id, name, roles, can, plays, groups }], me: id | null }
POST   /api/assistant → body { kind: form|length, system, messages } → { content, stop_reason, usage, quota } | 429 quota | 403 | 503 | 502 { reason }
```

No token ever leaves the server this way. `GET /api/health` with a token says
what it may do: `access` is `owner`, `member` (with `member: { id, name,
roles, can, plays }` and `until`, ms since the epoch or null), `expired` or `none`.

From the command line `--members <file.json>`; from Rust `Options { members, … }`
or, while it runs, `server.hub().set_members(id, members)`. The Home Assistant
add-on keeps them per library, edited in its web UI, across restarts.

## Proposals

For someone who wants to work on the library but may not write it: they
mirror it (`GET /api/:db?revs=1`, values and revisions), change their copy
wherever they like, and send back what they changed as one proposal. Nothing
of it reaches `library/` or `user/` until the owner (or an `admin`) accepts it. Every musician
whose `can` is more than `read` may propose, so one with `all` can also
propose what they may not do themselves, removing a song for example.

```
GET    /api/proposals             → { proposals: [{ id, title, note, by: { id, name }, createdAt, status, decidedAt, decidedBy, open, changes: [{ db, key, base, remove, state }] }] }
POST   /api/proposals             ← { title?, note?, changes: [{ db, key, base, value }] }  → 201 the proposal | 400 | 403 | 429
GET    /api/proposals/:id         → the proposal, each change with `value`, `label`, `current` (its revision now) and `stale`
POST   /api/proposals/:id/accept  ← { keys?: ["db/key", …], force? }  → { proposal, applied: ["db/key"], conflicts: [{ db, key, base, value, rev }], held: ["db/key"] }
DELETE /api/proposals/:id                                            → 204   (open: rejected, or withdrawn by its author; decided: gone)
```

- **`base`** is the revision the change was made on, null for a record that
  was not there; **`value`** is what a `PUT` would send, null to remove it.
  Changes that would leave a record as it is are left out, and a proposal that
  changes nothing is refused (`400 nothing changed`). Another musician's
  `availability.*` is not proposable.
- **Accepting** writes each open change as a conditional write on its `base`
  (`If-Match`), in the author's name in the change journal. A record that
  moved since is a **conflict**: it stays open and comes back with what is
  there now, for the owner's app to merge, to take anyway (`force: true`), or
  to leave by rejecting the rest. Once nothing is open the proposal is
  `accepted`. `keys` accepts just those changes.
- **Who sees what:** the owner and an `admin` every proposal, any other
  musician their own. Only they accept or reject. An admin does not remove
  songs this way either: a change that deletes a song's file or writes a song
  index that leaves one out stays open (`held`) for the owner. `status` is `open`, `accepted`, `rejected` or
  `withdrawn`; the newest 50 decided ones stay.
- **Kept in `.chordwright/proposals/<id>.json`**, outside the library: the
  watcher does not see them and no backup carries them. At most 20 open per
  author and 1000 changes in one.
- **On `/api/events`** as a named event, `event: proposal` with `{ id, status }`
  (`status` null: it was deleted). `/api/health` says `proposals: true`.
- **From Rust:** `hub.proposals(id)`, `hub.proposal(id, pid)` (each change
  with `before`/`after` as a person reads them and `stale`),
  `hub.accept_proposal(…)`, `hub.reject_proposal(…)`; `Stats::proposals`
  counts the open ones. The Home Assistant add-on's web UI lists them under
  *Vorschläge*, with a line diff per change, to accept or reject.

## Audio

Recordings for playalongs (the Chordwright Recorder uploads its stems here).
A file is kept under its content hash in `audio/` next to the databases, so
the same bytes are one file and an address never points at other bytes.
Nothing changes or removes a file; a song points at one from a playalong cue.
Not part of the backups.

```
POST /api/audio[?ext=m4a]   ← the file (content-type audio/…)  → { id, href, size, type } | 403 | 413 | 415
GET  /api/audio/:id         → the file; Range → 206, HEAD works; ?token= for an audio element
```

- **Who:** the owner and musicians whose `can` is `all` or `admin` upload;
  everyone with access reads.
- **Types:** m4a, aac, mp3, flac, wav, ogg, opus; at most 512 MB a file.

## Messages

Short messages between the band and those who lead it: a musician reports a
mistake, a leader tells someone they were put into a set, and whoever got one
confirms that they read it. Nothing is sent by the server itself; the app
writes them.

```
GET    /api/messages           → { messages: [{ id, kind, text, from: { id, name }, to, createdAt, read, readBy?: [{ id, name, at }] }] }, newest first
POST   /api/messages           ← { text, to?, kind? }  → 201 the message | 400 | 403
POST   /api/messages/:id/read                          → the message, read by the caller
DELETE /api/messages/:id                               → 204   (its sender, or the owner)
```

- **`to`** is a musician's id, `all`, or `leaders` (the default): the owner
  and every musician whose `can` is `sets`, `all` or `admin`. A musician who
  does not lead writes to the leaders only (`403` otherwise).
- **`kind`** is a short lowercase word for the app to show it by (`note` by
  default; `bug`, `assigned`, … as the app likes). `text` is at most 2000
  characters.
- **Who sees what:** everyone what they sent and what went to them, the
  leaders also what went to `leaders`, the owner everything.
- **Read:** `read` says whether the caller has read it (their own: always).
  `readBy` — who read it and when — comes only for its sender and the leaders.
  All devices with the library's token are one reader, `owner`.
- **Kept in `.chordwright/messages.json`**, outside the library like the
  proposals; the newest 100 per sender stay.
- **On `/api/events`** as `event: message` with `{ id, removed }`, on a new
  one, a read and a removal. `/api/health` says `messages: true`.

## Push notifications

With `--push-relay <url>` (the add-on: on, through `https://push.chordwright.app`)
the band's phones are told when they were put into a set, a set they play in
changed, a message came for them, or a new set asks whether they can — also
with the app closed. Nobody but this server and the phone reads what:

```
GET    /api/health             → … push: { relay, serverId }   (once signed up at the relay)
PUT    /api/push/:device       ← { handle, key, kinds? }  → { device, kinds } | 400 | 404 (push off)
DELETE /api/push/:device                                  → 204 | 404   (its musician, or the owner)
```

- **The phone** gets a `handle` from the relay for its APNs token, bound to
  `serverId`, makes a random 32-byte `key` (base64) and sends both here.
  `device` is random per installation (8–64 of `A-Za-z0-9_-`); `kinds` any of
  `assigned`, `changed`, `message`, `day` (all by default).
- **What is sent** is `{ v: 1, kind, … }` sealed with AES-256-GCM under `key`
  (nonce ‖ ciphertext ‖ tag, base64, the device as AAD): `assigned`
  `{ setId, name, day, roles }`, `changed` `{ setId, name, day }`, `message`
  `{ id, from, text }` (400 characters), `day` `{ day, names }`. The phone's
  notification extension opens it and writes the text in its own language.
- **Who:** `assigned` — whoever is newly in a role of an upcoming set (not a
  draft) in `user/lineups`; `changed` — those in a set whose entry in
  `user/setlists` changed, gathered for 5 minutes per set; `day` — players a
  set newly asks (as the app's `asks`) and who have no answer for its day;
  `message` — its readers, not its sender. Never whoever made the change.
- **The relay** (`POST /v1/server` once → `{ serverId, secret }`, then
  `POST /v1/send` `{ serverId, items: [{ handle, enc, collapse }] }` with
  `x-chordwright-signature: hex(HMAC-SHA256(secret, body))` → `{ results: ["ok" | "gone", …] }`)
  keeps nothing. A device it calls `gone`, of a musician removed or expired,
  or not reached for 90 days, is forgotten.
- **Kept in `.chordwright/push.json`** (and the relay account in
  `push-relay.json`), outside the library; no backup carries them.

## Backups

`backups/` holds snapshots of `library/` and `user/` as plain folders, so one
song comes back by copying one file. `reason` says where one came from:

- `auto` — every `--backup-every` hours, and only if the library differs from
  the newest snapshot. The newest `--backup-keep` of them are kept.
- `manual` — `POST /api/backups`, the button in the app. Kept until deleted.
- `restore` — taken right before a restore, so the restore can be undone. Kept
  until deleted.

A restore writes the snapshot's files into the live folders one by one and
removes what the snapshot does not have; the watcher sees each change, and every
app is also told that both databases were replaced (`{"db","key":null}`).

## Shared stage

One device leads a performance, the others follow: the leader says which set,
which song, and whether and since when the clock runs; the followers go along.
Several rooms (`:room`, any name up to 40 characters without `/`) can be open
at once — two bands on one server share a library, not a stage.

- **Leading is a lease** of 15 seconds, taken with `POST …/lead` and renewed by
  every `PUT` (the app sends its state every few seconds while it leads, so
  followers can correct drift). A leader that goes quiet loses the room; the
  followers hear of it (`leader: null`). Taking a room someone still holds
  needs `force: true` — the app asks first.
- **The state is the app's.** The server checks that it is an object of at most
  8 KB and stores it as it is, with a revision. Times in it are server times:
  every answer carries `now`, and `GET /api/time` exists so a client can measure
  its offset to the server's clock.
- **Changes go out on `/api/events`** as a *named* event, `event: stage`, with
  the same snapshot as `GET /api/stage/:room`. An app that only listens with
  `onmessage` never sees them.
- **Who follows.** Followers announce themselves with `POST …/here` every few
  seconds, saying whether they are going along right now (`attached`) or have
  stepped off. They are listed in `followers` (never the leader itself) and
  drop out after 12 seconds of silence. Joining, leaving and stepping on or off
  go out as events; a plain "still here" does not.
- **Memory only.** Nothing of it is written to disk: after a restart the
  leader's next write brings the room back.

The client id is `X-Chordwright-Client`, as for writes.

## How it writes and watches

- Every file is written to a temp name and renamed into place, so a reader never
  sees half of one.
- Changes to one record are done one after the other, so a conditional write's
  compare and write cannot interleave with another's.
- `songs/_documents.json` is shared by every song, so changes to it go under
  the same lock — the first app to connect writes the whole library at once.
- The watcher watches the three directories (`library/`, `library/songs/`,
  `user/`), not the tree recursively: the layout is fixed, and a directory
  watch sees every entry in it however it was written, also a file replaced by
  a rename — this server's writes, and most editors' saves.
- On SIGTERM (Home Assistant, docker) the change journal is written before the
  program ends.

## Tests

```sh
cargo test        # from the inside: store, backups, journal, stage, certificates
npm test          # from the outside: builds the program, then test/server.test.mjs against it
```

`npm test` is the HTTP API over http and https, conditional writes and their
races, live file events, the way the desktop app starts the server, and the
add-on's start (`--addon`) with its token and certificate authority. It ran
against the Node server up to 1.7.0 and runs unchanged against this one; CI runs
it against every release file on its own platform (`binary.yml`). openssl is
needed for the https cases.

## License

[MIT](LICENSE)
