//! Datenschutz und Impressum des Betreibers, als Seiten, die jeder ohne Token
//! lesen kann: `/datenschutz` und `/impressum` (bei weiteren Bibliotheken unter
//! `/i/<id>/…`). Die Angaben trägt der Betreiber bzw. die Leitung in der
//! Verwaltung ein (`/api/admin/legal`), sie liegen in `.chordwright/legal.json`.
//!
//! Der Text ist ein Entwurf nach `docs/DATENSCHUTZ-BETREIBER.md`: Er sagt, was
//! der Server tatsächlich speichert, und lässt die Dienste weg, die der
//! Betreiber nicht angekreuzt hat. Rechtlich geprüft ist er nicht.

use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::util::{pretty, write_atomic};

const FILE: &str = ".chordwright/legal.json";
const MAX: usize = 300;

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Data {
    /// Wer verantwortlich ist: Name der Gemeinde, Band, Person.
    pub name: String,
    /// Anschrift, Zeilen mit \n getrennt.
    pub address: String,
    pub email: String,
    pub phone: String,
    /// Wer den Server hostet (Anbieter, Ort).
    pub hoster: String,
    /// Zuständige Datenschutz-Aufsichtsbehörde.
    pub authority: String,
    pub churchtools: bool,
    pub ai: bool,
    pub push: bool,
}

pub struct Legal {
    file: PathBuf,
    data: Mutex<Data>,
}

fn clean(s: &str) -> String {
    s.trim().chars().take(MAX).collect()
}

impl Legal {
    pub fn new(root: &std::path::Path) -> Self {
        let file = root.join(FILE);
        let data = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        Legal {
            file,
            data: Mutex::new(data),
        }
    }

    pub fn get(&self) -> Data {
        self.data.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn is_filled(&self) -> bool {
        let d = self.get();
        !d.name.is_empty() && !d.address.is_empty() && !d.email.is_empty()
    }

    /// Setzt die Felder, die in `body` stehen; der Rest bleibt.
    pub fn set(&self, body: &Value) -> Result<Data, String> {
        let mut d = self.get();
        let text = |k: &str, into: &mut String| {
            if let Some(v) = body.get(k).and_then(Value::as_str) {
                *into = clean(v);
            }
        };
        text("name", &mut d.name);
        text("address", &mut d.address);
        text("email", &mut d.email);
        text("phone", &mut d.phone);
        text("hoster", &mut d.hoster);
        text("authority", &mut d.authority);
        let flag = |k: &str, into: &mut bool| {
            if let Some(v) = body.get(k).and_then(Value::as_bool) {
                *into = v;
            }
        };
        flag("churchtools", &mut d.churchtools);
        flag("ai", &mut d.ai);
        flag("push", &mut d.push);
        if !d.email.is_empty() && !(d.email.contains('@') && !d.email.contains(' ')) {
            return Err("email looks wrong".into());
        }
        let text = pretty(&json!(d));
        // Eine frische Bibliothek hat den Ordner noch nicht.
        if let Some(dir) = self.file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        write_atomic(&self.file, text.as_bytes()).map_err(|e| e.to_string())?;
        *self.data.lock().unwrap_or_else(|e| e.into_inner()) = d.clone();
        Ok(d)
    }
}

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

fn lines(s: &str) -> String {
    s.lines().map(esc).collect::<Vec<_>>().join("<br>")
}

const STYLE: &str = "<style>:root{color-scheme:light dark;--bg:#fff;--ink:#1c1c1e;--mute:#6b6b70;--acc:#b3261e}@media(prefers-color-scheme:dark){:root{--bg:#161618;--ink:#f2f2f4;--mute:#9a9aa0}}body{font:16px/1.55 -apple-system,system-ui,sans-serif;background:var(--bg);color:var(--ink);margin:0}main{max-width:680px;margin:0 auto;padding:24px 18px 64px}h1{font-size:26px}h2{font-size:18px;margin-top:28px}a{color:inherit}.mute{color:var(--mute)}.warn{border:1px solid var(--acc);border-radius:12px;padding:10px 14px}nav{margin-bottom:16px;font-size:14px}</style>";

fn page(title: &str, base: &str, body: String) -> String {
    format!(
        "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><meta name=\"robots\" content=\"noindex\"><title>{t} · Chordwright</title>{STYLE}</head><body><main><nav><a href=\"{b}/impressum\">Impressum</a> · <a href=\"{b}/datenschutz\">Datenschutz</a> · <a href=\"{b}/nutzungshinweise\">Nutzungshinweise</a></nav><h1>{t}</h1>{body}</main></body></html>",
        t = esc(title),
        b = esc(base)
    )
}

fn missing() -> String {
    "<p class=\"warn\">Der Betreiber dieses Servers hat seine Angaben noch nicht eingetragen.</p>"
        .into()
}

pub fn imprint(d: &Data, base: &str) -> String {
    if d.name.is_empty() {
        return page("Impressum", base, missing());
    }
    let mut b = format!("<p><b>{}</b><br>{}</p>", esc(&d.name), lines(&d.address));
    b.push_str("<h2>Kontakt</h2><p>");
    if !d.email.is_empty() {
        b.push_str(&format!(
            "E-Mail: <a href=\"mailto:{0}\">{0}</a><br>",
            esc(&d.email)
        ));
    }
    if !d.phone.is_empty() {
        b.push_str(&format!("Telefon: {}", esc(&d.phone)));
    }
    b.push_str("</p>");
    b.push_str(&format!(
        "<h2>Verantwortlich für die Inhalte</h2><p>{}. Die Songs, Texte und Akkorde legen die Mitglieder dieser Gruppe selbst ab; sie bestätigen dabei, dass sie die Rechte oder eine Lizenz dafür haben. Hinweise auf Rechtsverletzungen bitte an die oben genannte Adresse, betroffene Inhalte werden dann entfernt.</p>",
        esc(&d.name)
    ));
    b.push_str("<p class=\"mute\">Dieser Server läuft mit der Software Chordwright. Ihr Anbieter betreibt ihn nicht und erhält keine Daten von ihm.</p>");
    page("Impressum", base, b)
}

pub fn privacy(d: &Data, base: &str) -> String {
    if d.name.is_empty() {
        return page("Datenschutz", base, missing());
    }
    let mut b = String::new();
    b.push_str(&format!(
        "<h2>1. Verantwortlich</h2><p><b>{}</b><br>{}<br>E-Mail: {}{}</p>",
        esc(&d.name),
        lines(&d.address),
        esc(&d.email),
        if d.phone.is_empty() {
            String::new()
        } else {
            format!("<br>Telefon: {}", esc(&d.phone))
        }
    ));
    b.push_str("<h2>2. Wozu dieser Server da ist</h2><p>Hier planen und pflegen wir unser Liedgut gemeinsam: Songs, Ablaufpläne (Sets), Termine und wer wann kann. Die Daten bleiben auf diesem Server; Chordwright, der Hersteller der Software, erhält sie nicht.</p>");
    b.push_str("<h2>3. Was gespeichert wird</h2><ul>\
<li><b>Dein Zugang:</b> Name, Instrumente, Rechte, bei Bedarf ein Ablaufdatum.</li>\
<li><b>Beitrittsanfrage</b> per QR-Code: Name, Instrumente und der Zeitpunkt, an dem du den Datenschutzhinweis bestätigt hast. Nach Freigabe wird daraus dein Zugang; abgelehnte Anfragen verlieren den Namen sofort, unbeantwortete verfallen nach sieben Tagen.</li>\
<li><b>Deine Arbeit:</b> Antworten zu Terminen, Einteilungen in Sets, Nachrichten, Vorschläge für Songs, Aufnahmen für Playalongs, und wer welchen Song wann geändert hat.</li>\
<li><b>Nutzung:</b> wann dein Zugang zuletzt und wie oft in den letzten 31 Tagen gearbeitet hat.</li>\
<li><b>Protokoll:</b> abgewiesene Anfragen (falscher Zugang) mit IP-Adresse und Zeit, bis der Server neu startet.</li></ul>");
    b.push_str("<h2>4. Rechtsgrundlage</h2><p>Die Verwaltung der Gruppe und ihrer Zugänge (Art. 6 Abs. 1 lit. b und f DSGVO) sowie, wo du sie gibst, deine Einwilligung (Art. 6 Abs. 1 lit. a DSGVO), etwa mit dem Haken bei der Beitrittsanfrage. Du kannst sie jederzeit für die Zukunft widerrufen. Wer in einer kirchlichen Gruppe mitspielt, gibt damit unter Umständen Hinweise auf seine Religionszugehörigkeit preis (Art. 9 DSGVO): Das geschieht nur mit deiner ausdrücklichen Einwilligung.</p>");
    let mut who = vec![
        "die Leitung und die Mitglieder der Gruppe, soweit die Funktionen es vorsehen (Name, Rollen, Antworten, Einteilungen)".to_string(),
    ];
    if !d.hoster.is_empty() {
        who.push(format!(
            "der Hoster: {} (Auftragsverarbeiter nach Art. 28 DSGVO)",
            esc(&d.hoster)
        ));
    }
    if d.churchtools {
        who.push("ChurchTools: der Server ruft dort Termine, Dienste und Songs ab, kann Musiker einer Person dort zuordnen und Songs in den Ablaufplan eines Termins eintragen".into());
    }
    if d.ai {
        who.push("Anthropic PBC (USA), wenn du die KI-Hilfe beim Ablauf nutzt: Titel, Tempo, Abschnitte und deine Frage gehen über diesen Server an Anthropic; Liedtext und Akkorde nicht. Deine Anfragen werden mit deinem Namen gezählt, um Tageslimits einzuhalten. Dabei werden Daten in die USA übermittelt".into());
    }
    if d.push {
        who.push("Mitteilungen aufs Gerät laufen verschlüsselt über das Relay von Chordwright und Apple (USA); sie sehen die Gerätekennung und den Zeitpunkt, nicht den Inhalt".into());
    }
    b.push_str("<h2>5. Empfänger</h2><ul>");
    for w in who {
        b.push_str(&format!("<li>{w}</li>"));
    }
    b.push_str("</ul>");
    b.push_str("<h2>6. Wie lange</h2><p>Bis du die Gruppe verlässt: dann löscht die Leitung deinen Zugang. Deine Antworten zu Terminen und Einträge im Änderungsprotokoll können weiter vorhanden sein, bis sie auf Wunsch entfernt werden. Sicherungen enthalten Songs und Einstellungen und bleiben, bis sie nach den Einstellungen des Servers ersetzt werden.</p>");
    b.push_str("<h2>7. Deine Rechte</h2><p>Auskunft, Berichtigung, Löschung, Einschränkung, Datenübertragbarkeit und Widerspruch (Art. 15 bis 21 DSGVO). Wende dich dazu an die Adresse oben. Du kannst dich außerdem bei einer Datenschutz-Aufsichtsbehörde beschweren");
    if d.authority.is_empty() {
        b.push_str(".</p>");
    } else {
        b.push_str(&format!(", zuständig ist: {}.</p>", lines(&d.authority)));
    }
    b.push_str(&format!("<h2>8. Urheberrecht</h2><p>Liedtexte, Akkorde und Noten sind in der Regel geschützt. Lege nur Inhalte ab, für die du oder unsere Gruppe die Rechte oder eine Lizenz hat (zum Beispiel CCLI). Eingescannte Noten dürfen nur mit Erlaubnis der Berechtigten vervielfältigt werden. Die Leitung kann Inhalte entfernen und Zugänge sperren. Näheres steht in den <a href=\"{b}/nutzungshinweise\">Nutzungshinweisen</a>.</p>", b = esc(base)));
    b.push_str("<h2>9. Technik</h2><p>Die Verbindung ist verschlüsselt, jeder Zugang ist eine lange Zufallszeichenfolge und einzeln widerrufbar. Es gibt keine Werbung, keine Tracker und keine Cookies zur Auswertung; die Verwaltung setzt nur ein Cookie für ihre Anmeldung.</p>");
    page("Datenschutz", base, b)
}

/// Regeln für Inhalte: wer was ablegen und weitergeben darf, und wohin man
/// Hinweise auf Rechtsverletzungen schickt. Urheberrecht, nicht Datenschutz.
pub fn terms(d: &Data, base: &str) -> String {
    if d.name.is_empty() {
        return page("Nutzungshinweise", base, missing());
    }
    let mut b = String::new();
    b.push_str("<h2>Nur für die Gruppe</h2><p>Dieser Server ist nicht öffentlich. Songs, Texte, Akkorde und Noten sehen nur Mitglieder mit eigenem Zugang. Gib deinen Zugang nicht weiter und gib Inhalte nur an Menschen weiter, die zur Gruppe gehören, für Proben und Auftritte.</p>");
    b.push_str("<h2>Was du ablegen darfst</h2><p>Liedtexte, Akkorde und Noten sind in der Regel urheberrechtlich geschützt, bis 70 Jahre nach dem Tod der Urheber. Lege nur ab, was du selbst geschrieben hast, was gemeinfrei ist, was eine freie Lizenz hat, oder wofür du oder unsere Gruppe eine Erlaubnis oder Lizenz haben (zum Beispiel CCLI oder ein Vertrag der Kirche mit der VG Musikedition). Eingescannte Noten und Kopien aus Liederbüchern dürfen nur mit Erlaubnis der Berechtigten hierher.</p>");
    b.push_str("<h2>Aufnahmen und Spuren</h2><p>Für Aufnahmen und einzelne Spuren (Stems, Multitracks) gilt dasselbe, und es kommen Rechte der Musiker und der Hersteller dazu. Lege nur eigene Aufnahmen ab, bei denen alle Mitwirkenden einverstanden sind, oder Aufnahmen, die du ablegen darfst. Gekaufte oder heruntergeladene Multitracks haben oft eigene Bedingungen, die das Teilen ausschließen: Lies sie, bevor du sie hierher lädst. Auch bei eigenen Aufnahmen fremder Lieder brauchst du dafür eine Erlaubnis oder Lizenz. Gib Aufnahmen nicht außerhalb der Gruppe weiter.</p>");
    b.push_str("<h2>Verantwortung</h2><p>Wer etwas ablegt, versichert, dass er das darf. Der Betreiber prüft Inhalte nicht vorab, entfernt sie aber, sobald er von einer Rechtsverletzung erfährt.</p>");
    b.push_str(&format!(
        "<h2>Hinweise auf Rechtsverletzungen</h2><p>Wenn du meinst, dass hier etwas liegt, das nicht hierher gehört, schreib an <a href=\"mailto:{0}\">{0}</a> mit dem Titel des Songs und deinem Anliegen. Wir prüfen es und entfernen den Inhalt, wenn es berechtigt ist.</p>",
        esc(&d.email)
    ));
    b.push_str("<h2>Leitung</h2><p>Die Leitung kann Inhalte entfernen und Zugänge sperren, wenn sich jemand nicht daran hält.</p>");
    b.push_str("<p class=\"mute\">Diese Hinweise sind keine Rechtsberatung.</p>");
    page("Nutzungshinweise", base, b)
}

/// Was gilt, wenn jemand auf diesem Server selbst eine Bibliothek anlegt
/// (signup.rs): Auftragsverarbeitung und Regeln gegen Missbrauch. Ein Entwurf,
/// rechtlich nicht geprüft.
pub fn hosting_terms(d: &Data, quota_mb: u64) -> String {
    if d.name.is_empty() {
        return page("Bedingungen für eigene Bibliotheken", "", missing());
    }
    let mail = esc(&d.email);
    let mut b = format!(
        "<p class=\"mute\">Stand {v}</p><h2>1. Wer den Server betreibt</h2><p><b>{n}</b><br>{a}<br>E-Mail: <a href=\"mailto:{mail}\">{mail}</a></p>",
        v = crate::signup::TERMS_VERSION,
        n = esc(&d.name),
        a = lines(&d.address),
    );
    b.push_str(&format!("<h2>2. Was du bekommst</h2><p>Eine eigene Bibliothek für bis zu {m} Zugänge (du und {o} weitere) mit höchstens {quota_mb} MB Speicher. Es gibt keinen Anspruch auf Verfügbarkeit oder Fortbestand. Sichere deine Daten selbst, die App und die Verwaltung können das.</p>", m = crate::signup::MAX_ACCOUNTS, o = crate::signup::MAX_ACCOUNTS - 1));
    b.push_str("<h2>3. Datenschutz und Auftragsverarbeitung (Art. 28 DSGVO)</h2><p>Für die Daten deiner Gruppe bist du verantwortlich; der Betreiber verarbeitet sie nur in deinem Auftrag, um die Bibliothek bereitzustellen. Gespeichert werden Songs, Sets, Termine, Antworten, Nachrichten und Aufnahmen, die ihr ablegt, Name, Instrumente und Rechte jedes Zugangs, Nutzungszahlen der letzten 31 Tage und abgewiesene Anfragen mit IP-Adresse. Von dir selbst: deine E-Mail-Adresse, der Zeitpunkt und der Stand dieser Bedingungen, die du bestätigt hast.</p>");
    b.push_str("<ul><li>Der Betreiber nutzt die Daten nicht für eigene Zwecke, gibt sie nicht weiter und sieht Inhalte nur an, wenn das für den Betrieb oder zum Prüfen einer Meldung nötig ist.</li><li>Die Verbindung ist verschlüsselt, jeder Zugang einzeln widerrufbar.</li><li>Du unterrichtest deine Musiker (Seite „Datenschutz“ deiner Bibliothek) und holst, wo nötig, ihre Einwilligung ein. Bei Kindern braucht es die der Eltern.</li><li>Datenpannen, die deine Bibliothek betreffen, meldet dir der Betreiber unverzüglich; bei Auskunft und Löschung hilft er.</li><li>Du kannst deine Bibliothek jederzeit selbst löschen; dann werden ihre Daten vom Server entfernt.</li></ul>");
    if !d.hoster.is_empty() {
        b.push_str(&format!(
            "<p>Unterauftragsverarbeiter: {}.</p>",
            esc(&d.hoster)
        ));
    }
    b.push_str("<h2>4. Was nicht erlaubt ist</h2><ul><li>Inhalte ohne Rechte oder Lizenz (Liedtexte, Noten, Aufnahmen), rechtswidrige oder verletzende Inhalte.</li><li>Die Bibliothek als Dateiablage für anderes, die Weitergabe von Zugängen außerhalb der Gruppe, automatisierte Massenzugriffe und Versuche, Grenzen zu umgehen.</li></ul>");
    b.push_str(&format!("<h2>5. Meldungen, Sperren, Löschen</h2><p>Verstöße und Rechtsverletzungen meldest du an <a href=\"mailto:{mail}\">{mail}</a>. Der Betreiber prüft Meldungen und kann Inhalte entfernen oder eine Bibliothek sperren; bei groben oder wiederholten Verstößen löscht er sie. Soweit möglich sagt er dir vorher oder gleich danach Bescheid. Wird der Dienst eingestellt, erfährst du es mit angemessener Frist, damit du deine Daten holen kannst.</p>"));
    b.push_str("<p class=\"mute\">Entwurf, keine Rechtsberatung.</p>");
    page("Bedingungen für eigene Bibliotheken", "", b)
}

/// Wohin ein Einladungslink im Browser führt; der Code steht hinter dem `#`
/// und erreicht den Server nicht.
pub fn signup_page(d: &Data) -> String {
    let who = if d.name.is_empty() {
        "Der Betreiber".to_string()
    } else {
        esc(&d.name)
    };
    page(
        "Einladung zu einer eigenen Bibliothek",
        "",
        format!("<p>{who} lädt dich ein, eine eigene Chordwright-Bibliothek anzulegen.</p><ol><li>Kopiere den ganzen Link aus der Adresszeile.</li><li>Öffne Chordwright und geh in der Einrichtung oder unter Einstellungen → Datenquelle auf „Eigene Bandbibliothek anlegen“.</li><li>Füg den Link dort ein.</li></ol><p>Vorher lesen: <a href=\"/bibliothek-bedingungen\">Bedingungen für eigene Bibliotheken</a>.</p>"),
    )
}

/// Das, was unter jeder Seite des Servers verlinkt wird.
pub fn footer(base: &str) -> String {
    format!(
        "<p style=\"text-align:center;font:13px system-ui;opacity:.7;margin:24px 0\"><a href=\"{b}/impressum\">Impressum</a> · <a href=\"{b}/datenschutz\">Datenschutz</a> · <a href=\"{b}/nutzungshinweise\">Nutzungshinweise</a></p>",
        b = esc(base)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_are_escaped_and_services_follow_the_ticks() {
        let mut d = Data {
            name: "<b>Band</b>".into(),
            address: "Weg 1\n12345 Ort".into(),
            email: "a@b.de".into(),
            ..Data::default()
        };
        let p = privacy(&d, "");
        assert!(p.contains("&lt;b&gt;Band"));
        assert!(!p.contains("<b>Band</b>"));
        assert!(!p.contains("ChurchTools"));
        assert!(!p.contains("Anthropic"));
        d.churchtools = true;
        d.ai = true;
        let p = privacy(&d, "/i/x");
        assert!(p.contains("ChurchTools") && p.contains("Anthropic"));
        assert!(p.contains("href=\"/i/x/impressum\""));
        assert!(imprint(&Data::default(), "").contains("noch nicht eingetragen"));
        let t = terms(&d, "/i/x");
        assert!(t.contains("mailto:a@b.de") && t.contains("Nur für die Gruppe"));
        assert!(t.contains("Aufnahmen und Spuren"));
        assert!(terms(&Data::default(), "").contains("noch nicht eingetragen"));
    }
}
