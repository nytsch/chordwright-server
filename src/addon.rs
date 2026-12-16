//! Einstieg des Home-Assistant-Add-ons (`chordwright-server --addon`): liest
//! die Optionen, die Home Assistant nach /data/options.json schreibt, und
//! startet damit den Server.
//!
//! Alles, was man sonst von Hand übergeben müsste, erledigt sich hier selbst:
//! - Ohne Token wird einmal eins erzeugt, in /data/token gemerkt und im Log
//!   gezeigt. Ein Server im Heimnetz ohne Token startet gar nicht erst.
//! - Mit `ssl` und Zertifikaten in /ssl (Let's Encrypt, DuckDNS) spricht er https
//!   mit denen. Fehlen sie, legt er eine eigene kleine Zertifizierungsstelle an
//!   und stellt sich damit ein Zertifikat für seine eigenen Adressen aus. Die CA
//!   installiert man einmal pro Gerät (sie liegt unter /ca.crt und in share) —
//!   danach vertraut jeder Browser dem Server, auch eine App vom Home-Bildschirm.
//!
//! - Mit `tunnel` hört er zusätzlich ohne https auf 4175 — für einen Tunnel
//!   wie das Cloudflared-Add-on, der https selbst macht und dem eigenen
//!   Zertifikat nicht traut. `public_url` ist dann die Adresse von draußen;
//!   die Web-UI zeigt sie in den Codes der Musiker (siehe DOCS.md).
//!
//! Die Pfade sind über Umgebungsvariablen umbiegbar — für docker compose und
//! die Tests.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::time::Duration;

use chordwright_server::{ca_pin_of, certificate_names, ensure_own_certificate, Options};

use crate::panel::{address_url, order_addresses, Panel};
use serde_json::Value;

/// Namen, die jedes Zertifikat trägt — die üblichen Adressen eines Home Assistant.
const DEFAULT_NAMES: [&str; 3] = ["homeassistant.local", "homeassistant", "localhost"];

/// Der Port ohne https für einen Tunnel (Option `tunnel`).
const TUNNEL_PORT: u16 = 4175;

/// `https://songs.example.org/` → `https://songs.example.org`; ein bloßer
/// Name (`songs.example.org`) bekommt `https://` davor — so steht er bei
/// Cloudflare. Anderes als eine http(s)-Adresse gilt nicht.
fn public_url(value: &Value) -> Option<String> {
    let url = value.as_str()?.trim();
    let (scheme, rest) = match url.split_once("://") {
        Some((scheme @ ("https" | "http"), rest)) => (scheme, rest),
        Some(_) => return None,
        None => ("https", url),
    };
    let rest = rest.trim_end_matches('/');
    (!rest.is_empty() && !rest.contains(char::is_whitespace)).then(|| format!("{scheme}://{rest}"))
}

fn env_or(name: &str, fallback: &str) -> String {
    std::env::var(name)
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

/// Push through the relay of `push_relay`, or Chordwright's; off with `push: false`.
fn push_relay(options: &Value) -> Option<String> {
    if options["push"] == Value::Bool(false) {
        return None;
    }
    Some(
        options["push_relay"]
            .as_str()
            .map(str::trim)
            .filter(|r| !r.is_empty())
            .unwrap_or(chordwright_server::DEFAULT_PUSH_RELAY)
            .to_string(),
    )
}

fn read_options(data: &Path) -> Value {
    std::fs::read_to_string(data.join("options.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}))
}

/// (Token, selbst erzeugt?)
fn resolve_token(configured: Option<&str>, data: &Path) -> Result<(String, bool), String> {
    if let Some(token) = configured.filter(|t| !t.is_empty()) {
        return Ok((token.to_string(), false));
    }
    let file = data.join("token");
    if let Ok(saved) = std::fs::read_to_string(&file) {
        let saved = saved.trim();
        if !saved.is_empty() {
            return Ok((saved.to_string(), true));
        }
    }
    let mut bytes = [0u8; 16];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes)
        .map_err(|e| e.to_string())?;
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let fail = |e: std::io::Error| format!("{}: {e}", file.display());
    std::fs::create_dir_all(data).map_err(fail)?;
    write_private(&file, &format!("{token}\n")).map_err(fail)?;
    Ok((token, true))
}

pub fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(text.as_bytes())
}

/// Ein GET mit `Connection: close`, für genau eine Frage an den Supervisor.
fn http_get_json(url: &str, bearer: Option<&str>) -> Option<Value> {
    let rest = url.strip_prefix("http://")?;
    let (authority, path) = rest
        .split_once('/')
        .map(|(a, p)| (a, format!("/{p}")))
        .unwrap_or((rest, "/".into()));
    let target = if authority.contains(':') {
        authority.to_string()
    } else {
        format!("{authority}:80")
    };
    let timeout = Duration::from_secs(3);
    let addr = target.to_socket_addrs().ok()?.next()?;
    let mut stream = TcpStream::connect_timeout(&addr, timeout).ok()?;
    stream.set_read_timeout(Some(timeout)).ok()?;
    stream.set_write_timeout(Some(timeout)).ok()?;
    let auth = bearer
        .map(|t| format!("authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    write!(stream, "GET {path} HTTP/1.1\r\nhost: {authority}\r\n{auth}accept: application/json\r\nconnection: close\r\n\r\n").ok()?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).ok()?;
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&raw[..split]).to_lowercase();
    let mut body = raw[split + 4..].to_vec();
    if head.contains("transfer-encoding: chunked") {
        body = unchunk(&body)?;
    }
    serde_json::from_slice(&body).ok()
}

fn unchunk(mut input: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let line_end = input.windows(2).position(|w| w == b"\r\n")?;
        let size_text = String::from_utf8_lossy(&input[..line_end]);
        let size = usize::from_str_radix(size_text.split(';').next()?.trim(), 16).ok()?;
        input = &input[line_end + 2..];
        if size == 0 {
            return Some(out);
        }
        out.extend_from_slice(input.get(..size)?);
        input = input.get(size + 2..)?;
    }
}

/// Eine Frage an den Supervisor: sein `data`. Scheitert sie, None — dann
/// geht es ohne.
fn supervisor(path: &str) -> Option<Value> {
    let token = std::env::var("SUPERVISOR_TOKEN")
        .ok()
        .filter(|t| !t.is_empty());
    let url = std::env::var("ADDON_SUPERVISOR_URL")
        .ok()
        .filter(|u| !u.is_empty());
    if token.is_none() && url.is_none() {
        return None;
    }
    let base = url.unwrap_or_else(|| "http://supervisor".into());
    let mut body = http_get_json(&format!("{base}{path}"), token.as_deref())?;
    Some(body["data"].take())
}

/// Die IP-Adressen des Home-Assistant-Rechners. Das Add-on selbst läuft in
/// einem Container und sieht sie nicht; der Supervisor kennt sie. Scheitert
/// die Frage, geht es ohne weiter — dann tragen nur die Namen.
fn host_addresses() -> Vec<String> {
    let Some(info) = supervisor("/network/info") else {
        return Vec::new();
    };
    let mut ips = Vec::new();
    for iface in info["interfaces"].as_array().into_iter().flatten() {
        for family in ["ipv4", "ipv6"] {
            for address in iface[family]["address"].as_array().into_iter().flatten() {
                let Some(text) = address.as_str() else {
                    continue;
                };
                let ip = text.split('/').next().unwrap_or_default();
                // Link-local IPv6 taugt nicht als Adresse, die jemand eintippt.
                if !ip.is_empty() && !ip.to_lowercase().starts_with("fe80") {
                    ips.push(ip.to_string());
                }
            }
        }
    }
    ips
}

/// Der Port, unter dem man das Add-on von außen erreicht: unter „Netzwerk“
/// umstellbar, der Container hört trotzdem auf `port`.
fn host_port(port: u16) -> String {
    supervisor("/addons/self/info")
        .and_then(|info| match &info["network"][format!("{port}/tcp")] {
            Value::Number(n) => Some(n.to_string()),
            Value::String(s) if !s.is_empty() => Some(s.clone()),
            _ => None,
        })
        .unwrap_or_else(|| port.to_string())
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(String::from)
        .collect()
}

/// Was `options` liefert: den Server, und was danach kommt — die weiteren
/// Bibliotheken (instances.rs) und, unter Home Assistant, die Web-UI.
pub struct Addon {
    pub options: Options,
    /// Mit dem Port der Web-UI.
    pub panel: Option<(u16, Panel)>,
    pub data: PathBuf,
    pub share: PathBuf,
    /// Der Ordner der Hauptbibliothek in share.
    pub folder: String,
}

/// Die Optionen des Servers und, unter Home Assistant, was die Web-UI zeigt
/// (mit ihrem Port); vorher die Übersicht im Log.
pub fn options() -> Result<Addon, String> {
    let data = PathBuf::from(env_or("ADDON_DATA_DIR", "/data"));
    let share = PathBuf::from(env_or("ADDON_SHARE_DIR", "/share"));
    let ssl = PathBuf::from(env_or("ADDON_SSL_DIR", "/ssl"));
    let port: u16 = env_or("ADDON_PORT", "4174")
        .parse()
        .map_err(|_| "ADDON_PORT is no port".to_string())?;

    let options = read_options(&data);
    let folder = options["folder"]
        .as_str()
        .filter(|f| !f.is_empty())
        .unwrap_or("chordwright")
        .to_string();
    let dir = share.join(&folder);
    let (token, generated) = resolve_token(options["token"].as_str(), &data)?;
    let public = public_url(&options["public_url"]);
    let tunnel = options["tunnel"] == Value::Bool(true);
    let ips = host_addresses();
    let outside = host_port(port);

    // (Zertifikat, Schlüssel, eigene CA mit Namen und IPs)
    let mut tls: Option<(PathBuf, PathBuf, Option<chordwright_server::Own>)> = None;
    if options["ssl"] != Value::Bool(false) {
        let cert = ssl.join(options["certfile"].as_str().unwrap_or("fullchain.pem"));
        let key = ssl.join(options["keyfile"].as_str().unwrap_or("privkey.pem"));
        if cert.exists() && key.exists() {
            tls = Some((cert, key, None));
        } else {
            // Das Zertifikat: für jede Adresse, unter der man ihn erreicht. Aus
            // den Optionen (Home Assistant) oder CHORDWRIGHT_HOSTNAMES (docker compose).
            let mut addresses: Vec<String> = DEFAULT_NAMES.iter().map(|n| n.to_string()).collect();
            addresses.push("127.0.0.1".into());
            addresses.extend(ips.iter().cloned());
            addresses.extend(strings(&options["hostnames"]));
            addresses.extend(
                env_or("CHORDWRIGHT_HOSTNAMES", "")
                    .split(',')
                    .map(|h| h.trim().to_string()),
            );
            let own = ensure_own_certificate(&data, &addresses)?;
            tls = Some((own.cert.clone(), own.key.clone(), Some(own)));
        }
    }
    let own = tls.as_ref().and_then(|(_, _, own)| own.as_ref());
    let scheme = if tls.is_some() { "https" } else { "http" };

    // Die CA auch als Datei in share: am Mac per Samba in den Schlüsselbund ziehen.
    if let Some(own) = own {
        let _ = std::fs::create_dir_all(&dir)
            .and_then(|_| std::fs::copy(&own.ca, dir.join("chordwright-ca.crt")));
    }

    // Unter Home Assistant gibt es den Supervisor-Token; sonst (docker compose,
    // von Hand) ist es der eigene Rechner, und Samba gibt es nicht.
    let in_home_assistant = std::env::var("SUPERVISOR_TOKEN").is_ok_and(|t| !t.is_empty());
    let hostnames: Vec<String> = strings(&options["hostnames"])
        .into_iter()
        .map(|h| h.trim().to_string())
        .filter(|h| !h.is_empty())
        .collect();
    let local = if in_home_assistant {
        "homeassistant.local"
    } else {
        "localhost"
    }
    .to_string();
    // Wo man ihn erreicht: mit eigener CA alles, was im Zertifikat steht; mit
    // einem fremden die Namen darin; ohne https die Adressen des Rechners.
    let mut reachable: Vec<String> = match &tls {
        Some((_, _, Some(own))) => own
            .ips
            .iter()
            .filter(|ip| *ip != "127.0.0.1")
            .cloned()
            .chain([local])
            .collect(),
        Some((cert, _, None)) => certificate_names(cert),
        None => ips.iter().cloned().chain([local]).collect(),
    };
    reachable.extend(hostnames);
    let addresses = order_addresses(&reachable);
    let rule = "-".repeat(60);
    chordwright_server::say!("{rule}");
    chordwright_server::say!("Chordwright Data");
    let samba = if in_home_assistant {
        format!("  (per Samba: share/{folder})")
    } else {
        String::new()
    };
    chordwright_server::say!("  Ordner   {}{samba}", dir.display());
    if addresses.is_empty() {
        chordwright_server::say!("  Adresse  {scheme}://<deine-Home-Assistant-Adresse>:{outside}");
    }
    for a in &addresses {
        chordwright_server::say!("  Adresse  {}", address_url(scheme, a, &outside));
    }
    chordwright_server::say!(
        "  Token    {token}{}",
        if generated {
            "   (automatisch erzeugt)"
        } else {
            ""
        }
    );
    if let Some(own) = own {
        chordwright_server::say!(
            "  Zertifikat: von der eigenen Chordwright-CA — einmal pro Gerät installieren:"
        );
        let ca_file = if in_home_assistant {
            format!("per Samba: share/{folder}/chordwright-ca.crt")
        } else {
            "oder die Datei chordwright-ca.crt im Datenordner".to_string()
        };
        let first = match addresses.first() {
            Some(a) => address_url(scheme, a, &outside),
            None => format!("{scheme}://<Adresse>:{outside}"),
        };
        chordwright_server::say!("    {first}/ca.crt   ({ca_file})");
        chordwright_server::say!(
            "  Gilt für: {}",
            own.names
                .iter()
                .chain(&own.ips)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    if tls.is_none() {
        chordwright_server::say!(
            "  Ohne ssl erreicht die App auf einer https-Seite den Server nicht."
        );
    }
    if tunnel {
        chordwright_server::say!(
            "  Tunnel   http://<Adresse>:{TUNNEL_PORT}   (ohne https, nur für den Tunnel)"
        );
    }
    if let Some(url) = &public {
        chordwright_server::say!("  Von draußen  {url}");
    }
    chordwright_server::say!(
        "In der App: Einstellungen → Datenquelle → Adresse (ohne /api) und Token eintragen."
    );
    if in_home_assistant {
        chordwright_server::say!(
            "Oder per QR-Code: oben beim Add-on „Web-UI öffnen“. Dort auch weitere Bibliotheken."
        );
    }
    chordwright_server::say!("{rule}");

    // Die Web-UI mit dem QR-Code. Unter Home Assistant immer; sonst (Tests) nur,
    // wenn jemand einen Port dafür nennt. Wie ingress_port in config.yaml.
    let ingress = std::env::var("ADDON_INGRESS_PORT")
        .ok()
        .filter(|p| !p.is_empty());
    let panel = if in_home_assistant || ingress.is_some() {
        let ingress_port: u16 = ingress
            .as_deref()
            .unwrap_or("8099")
            .parse()
            .map_err(|_| "ADDON_INGRESS_PORT is no port".to_string())?;
        let panel = Panel {
            addresses: addresses.clone(),
            scheme: scheme.to_string(),
            port: outside.clone(),
            token: token.clone(),
            own_ca: own.is_some(),
            pin: own.as_ref().and_then(|o| ca_pin_of(&o.ca)),
            folder: folder.clone(),
            samba: in_home_assistant,
            public_url: public.clone(),
        };
        Some((ingress_port, panel))
    } else {
        None
    };

    let defaults = Options::default();
    // Ältere Optionen kennen die beiden nicht; dann gilt der Standard des Servers.
    let every = options["backup_every_hours"]
        .as_f64()
        .filter(|v| v.is_finite() && *v >= 0.0);
    let keep = options["backup_keep"]
        .as_f64()
        .filter(|v| v.is_finite() && *v >= 1.0);
    let ca_file = own.map(|o| o.ca.clone());
    let (cert, key) = match tls {
        Some((cert, key, _)) => (Some(cert), Some(key)),
        None => (None, None),
    };
    let options = Options {
        dir: dir.clone(),
        host: "0.0.0.0".into(),
        port,
        token,
        cert,
        key,
        ca_file,
        plain_port: tunnel.then_some(TUNNEL_PORT),
        backup_every: every.unwrap_or(defaults.backup_every),
        backup_keep: keep.map(|k| k as usize).unwrap_or(defaults.backup_keep),
        push_relay: push_relay(&options),
        ..defaults
    };
    Ok(Addon {
        options,
        panel,
        data,
        share,
        folder,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_url_takes_a_bare_name_too() {
        let read = |v: &str| public_url(&Value::from(v));
        assert_eq!(
            read("https://band.example.org/").as_deref(),
            Some("https://band.example.org")
        );
        assert_eq!(
            read(" band.example.org ").as_deref(),
            Some("https://band.example.org")
        );
        assert_eq!(
            read("http://10.0.0.9:4175").as_deref(),
            Some("http://10.0.0.9:4175")
        );
        assert_eq!(read("ftp://band.example.org"), None);
        assert_eq!(read(""), None);
        assert_eq!(read("https://"), None);
        assert_eq!(public_url(&Value::Null), None);
    }
}
