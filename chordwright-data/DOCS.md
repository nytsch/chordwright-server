# Chordwright Data

Deine Chordwright-Bibliothek liegt dann auf dem Home-Assistant-Rechner statt im Browser: ein Ordner mit einer `.chordpro`-Datei pro Song. Alle Geräte, die du verbindest, sehen dieselben Songs, und du kannst sie per Samba in jedem Editor öffnen.

## Installieren (einmalig, ca. 5 Minuten)

1. **Repository eintragen:** *Einstellungen → Add-ons → Add-on-Store*, oben rechts **⋮ → Repositories**, dort `https://github.com/nytsch/chordwright-server` eintragen und **Hinzufügen**.
2. **Add-on finden:** Die Seite neu laden. Unten erscheint der Abschnitt **Chordwright** mit **Chordwright Data**.
3. **Installieren** klicken. Home Assistant baut das Add-on jetzt, das dauert ein bis zwei Minuten.
4. **Samba einschalten**, falls noch nicht geschehen, damit du die Songs später als Dateien siehst: im Add-on-Store „Samba share" installieren, Benutzername und Passwort setzen, starten.
5. **Starten**, dann den Reiter **Protokoll** öffnen. Dort steht der **Token**, den du gleich brauchst:

   ```
   Chordwright Data
     Ordner   /share/chordwright  (per Samba: share/chordwright)
     Adresse  https://<deine-Home-Assistant-Adresse>:<Port>   (Standard-Port 4174)
     Token    3f9c…   (automatisch erzeugt)
   ```

## Die App verbinden

### Per QR-Code

Beim Add-on oben **Web-UI öffnen** (oder in der Seitenleiste **Chordwright**, wenn du *In Seitenleiste anzeigen* einschaltest). Dort stehen zwei QR-Codes:

1. **Zertifikat** — nur bei der eigenen Zertifizierungsstelle, einmal pro Gerät (siehe [Das Zertifikat](#das-zertifikat)). Mit der Kamera-App scannen und öffnen.
2. **Verbinden** — mit der Kamera-App scannen: Chordwright öffnet sich mit Adresse und Token schon eingetragen. Oder in Chordwright unter **Einstellungen → Datenquelle → Server hinzufügen** auf **QR-Code scannen** tippen.

Dann noch **Verbinden**. Hat der Rechner mehrere Adressen, wählst du oben auf der Seite, für welche der Code gilt. Bist du gerade auf dem Gerät, das du verbinden willst, tipp auf **hier öffnen**.

### Mehrere Bibliotheken

Eine Band, ein Chor, eine zum Ausprobieren: In der Web-UI legst du unter **Neue Bibliothek** weitere an. Jede hat eigene Songs, Sets, Sicherungen, eine eigene Bühne und einen eigenen Token und liegt in einem eigenen Ordner, z. B. `share/chordwright-band`. Die App erreicht sie unter derselben Adresse mit `/i/<name>` dahinter, etwa `https://192.168.1.20:4174/i/band` — der QR-Code der Bibliothek trägt das schon ein. Ein Gerät mit dem Token der einen Bibliothek kommt an die anderen nicht heran.

Unter **Verwalten** benennst du eine Bibliothek um, gibst ihr einen neuen Token (danach muss sich jedes Gerät neu verbinden) oder entfernst sie. Entfernen löscht nichts: Der Ordner bleibt in share, und legst du wieder eine mit demselben Namen an, ist alles wieder da. Die Hauptbibliothek stellst du weiter unter **Konfiguration** ein.

### Die Band: ein Zugang pro Musiker

Deine Musiker sollen Songs, Sets und Abläufe sehen, der Bühne folgen und eintragen, an welchem Sonntag sie können? In der Web-UI unter **Band** einen Namen eintragen, die Rollen anhaken (**D** Drum, **P** Piano, **A** A-Git, **E** E-Git, **B** Bass, **S** Singer), wählen, was er darf, eine Dauer wählen (1 Tag bis bis auf Widerruf) und **Aufnehmen**. Jeder Musiker bekommt einen eigenen Zugang mit eigenem QR-Code.

- **Lesen:** Songs, Sets, Abläufe, Einstellungen, letzte Änderungen, wer mit welchen Rollen dabei ist.
- **Bühne:** folgen und auch leiten.
- **Schreiben:** die eigenen Antworten, wann er kann (`share/chordwright/user/availability.<name>.json`), und zwar unter seinem Namen. Dazu, je nachdem, was du bei ihm einstellst:
  - **Nur lesen** (Voreinstellung): sonst nichts.
  - **Änderungen vorschlagen:** schreibt nichts direkt, schickt aber Änderungen an Songs und Sets als Vorschlag, den du annimmst oder ablehnst. Vorschlagen kann auch jeder, der Sets oder Songs bearbeiten darf.
  - **Sets bearbeiten:** Sets anlegen, ändern, löschen und die Besetzung einteilen.
  - **Songs und Sets bearbeiten:** außerdem Songs anlegen und ändern, samt Abläufen, Song-Einstellungen und den übrigen Einstellungen der Bibliothek.
  - **Admin: auch Vorschläge übernehmen:** wie Songs und Sets bearbeiten, und dazu sieht er alle Vorschläge und kann sie in der App übernehmen oder ablehnen. Einen Song löschen kann er auch so nicht: Steckt eine Löschung in einem Vorschlag, bleibt sie für dich offen.
- **Abläufe:** Eigene Abläufe (in der App mit `owner` = seine Kennung) legt jeder an, ändert und löscht sie, auch mit **Nur lesen**. Standardabläufe (ohne `owner`) ändert nur, wer **Songs und Sets bearbeiten** darf — oder wem du sie einzeln freigibst: beim Musiker unter **Darf diese Standardabläufe ändern** auswählen. Alles andere in den Song-Einstellungen (Capo, fremde Abläufe) bleibt dann unangetastet; der Server prüft das bei jedem Speichern.
- **Spielt mit** (Haken, Voreinstellung an): Er wird nach Terminen gefragt und in Sets eingeteilt. Ohne Haken liest er nur mit, wie es sein Recht erlaubt, also auch Songs vorschlagen, wenn er **Änderungen vorschlagen** darf. Die App lässt ihn aus der Planung weg, und Termine beantworten kann er nicht. In der Liste steht er mit „nicht in der Planung“.
- **Gruppen:** Frei benannt, z. B. „Sonntagsgodi-Leader“; jeder kann in mehreren sein. In der App gibst du einen Entwurf erst nur für eine Gruppe frei: Sie sieht ihn und sagt, wann sie kann, die anderen werden erst gefragt, wenn du ihn ganz freigibst. Eine Gruppe entsteht mit dem ersten, der darin ist, und verschwindet mit dem letzten. Rechte gibt sie keine.
- **Bleibt bei dir:** Songs löschen, Sicherungen ansehen oder wiederherstellen, die Antworten anderer. Der Server weist das ab (`403 read only`), gleich was die App versucht.

Tipp auf einen Namen zeigt daneben seinen QR-Code; mit eigener CA und ohne Tunnel davor einen fürs Zertifikat, wie bei der Bibliothek. Zum Verschicken: **Bild kopieren** (mit dem Namen darunter, zum Einfügen in eine Nachricht), **Link kopieren** (antippen am Handy verbindet gleich), **Speichern** oder am Handy **Teilen**. Dort änderst du Name, Rollen und was er darf, **Verlängern** rückt nur das Ende (der Zugang bleibt, verbundene Geräte bleiben verbunden), **Von der Liste nehmen** sperrt ihn sofort; seine Antworten bleiben im Ordner. Ist die Zeit um, kommt niemand mehr mit diesem Zugang hinein. Dein eigener Token ändert sich dabei nie. Jede Bibliothek hat ihre eigenen Musiker.

Ohne Tunnel zeigt der QR-Code die Adresse im Heimnetz. Für unterwegs: [Von unterwegs](#von-unterwegs-tunnel-mit-cloudflared).

### Vorschläge annehmen

Wer **Änderungen vorschlagen** (oder mehr) darf, kann in seiner Kopie der Bibliothek arbeiten und die Änderungen als Vorschlag schicken. In der Web-UI stehen sie unter **Vorschläge**, die Karte der Bibliothek zeigt, wie viele warten.

- **Jede Änderung mit Vergleich:** Zeilen, die wegfallen, rot mit `-`, neue grün mit `+`. Gleiche Zeilen weiter weg werden zusammengefaltet. Ein neuer Song steht mit seinem Titel da, ein gelöschter als **löschen**.
- **Ausgewählte übernehmen** schreibt die angehakten Änderungen in die Bibliothek, im Protokoll unter dem Namen dessen, der sie vorgeschlagen hat. Alle verbundenen Apps sehen sie gleich.
- **Seitdem geändert** heißt: Den Song hat inzwischen jemand anders geändert. Der Vergleich zeigt dann den jetzigen Stand gegen den Vorschlag. Beim normalen Übernehmen bleibt so eine Änderung offen, damit nichts verloren geht. **Trotzdem übernehmen** überschreibt den jetzigen Stand mit dem Vorschlag.
- **Ablehnen** schließt den Vorschlag. Was davon noch offen war, kommt nicht in die Bibliothek; was du schon übernommen hast, bleibt.
- Darunter stehen die zuletzt entschiedenen. Die Vorschläge liegen in `share/chordwright/.chordwright/proposals/` und gehen in keine Sicherung.

### KI im Ablaufplaner

Der Ablaufplaner der App kann Claude nach der Form der Originalaufnahme fragen. Damit das über deinen Server läuft und nicht jeder einen eigenen Schlüssel braucht, trägst du in der Web-UI unter **KI** einen Anthropic-Schlüssel ein (`sk-ant-…`, aus der [Anthropic Console](https://console.anthropic.com)). Am besten nimmst du einen eigenen Schlüssel je Bibliothek, aus einem eigenen Workspace mit Ausgabenlimit. Dann hat auch ein verlorener Schlüssel eine Obergrenze.

- **Der Schlüssel bleibt auf dem Server** (in `/data/instances.json`). Er geht nie an die App, nie an einen Musiker und nie in eine Sicherung. Die Web-UI zeigt nur seine letzten vier Zeichen.
- **Wie oft:** Je Musiker am Tag (Voreinstellung 2) und für dich (leer: ohne Grenze). Unter **Band** bekommt ein Musiker auf Wunsch eine eigene Zahl, 0 heißt keine KI. Es zählt jede Frage im Chat, auch Nachfragen. Eine Frage, auf die keine Antwort kam, zählt nicht. Die kleine Abfrage der Aufnahmelänge zählt nicht mit, hat aber eine eigene Grenze von 20 am Tag. Ein neuer Tag beginnt um Mitternacht UTC.
- **Was eine Frage kostet,** legt der Server fest: Modell, Länge der Antwort und Zahl der Websuchen. Die App schickt nur die Frage und den Verlauf.
- **Verbrauch:** Unter **KI** stehen je Zugang die Fragen von heute und diesem Monat, die Tokens und die Websuchen. Das Protokoll liegt in `share/chordwright/.chordwright/assistant.jsonl`. Die Kosten in Euro siehst du in der Anthropic Console.

Ist am Server ein Schlüssel hinterlegt, fragt die App nur noch über ihn. Ohne Server (Bibliothek nur auf dem Gerät) bleibt es beim eigenen Schlüssel in der App.

### ChurchTools

Der Server kann Termine, Dienste und Songs aus ChurchTools holen. Dafür trägst du in der Web-UI unter **ChurchTools** die Adresse deiner Instanz ein (z. B. `gemeinde.church.tools`) und den Login-Token eines ChurchTools-Benutzers. Den Token findest du in ChurchTools beim Benutzer unter **Berechtigungen → Login-Token**. Beim Speichern fragt der Server ChurchTools, wem der Token gehört, und zeigt diesen Namen an. Nimmt ChurchTools den Token nicht an, wird nichts gespeichert.

- **Am besten ein eigener Benutzer** für Chordwright, der in ChurchTools nur lesen darf, was die Band braucht: Termine mit Diensten, Ablaufpläne, Songs. Was der Benutzer in ChurchTools nicht sehen darf, sieht auch die App nicht.
- **Der Token bleibt auf dem Server** (in `/data/instances.json`). Er geht nie an die App und nie in eine Sicherung. Die Web-UI zeigt nur seine letzten vier Zeichen. Der Server liest in ChurchTools nur – mit einer Ausnahme: **Set in Ablaufplan eintragen** (siehe unten).
- **Set in Ablaufplan eintragen:** In der App trägt die Leitung die Songs eines Sets in den Ablaufplan eines Termins ein, der schon einen hat. Vorher zeigt die App, was passiert: welche Songs neu dazukommen (hinter dem letzten Song des Ablaufs, mit dem Standard-Arrangement), welche schon drin sind und welche ChurchTools nicht kennt (Titel muss gleich sein). Erst nach der Bestätigung schreibt der Server. Er fügt nur hinzu, ändert und löscht nichts. Dafür braucht der Benutzer des Tokens in ChurchTools das Recht, Ablaufpläne zu bearbeiten.
- **Wer ist wer:** Unter **ChurchTools** trägst du bei jedem Musiker die Nummer seiner Person in ChurchTools ein (die Zahl in der Adresse, wenn du die Person in ChurchTools öffnest). Dann weiß die App bei jedem Termin, welcher Musiker Dienst hat, und jeder Musiker findet seine Termine.
- **Wer was sieht:** Du und alle, die unter **Band** Sets bearbeiten dürfen (oder mehr), sehen alle Termine, Dienste und Songs. Alle anderen sehen nur die Termine, bei denen sie selbst eingeteilt sind.

### Was die Web-UI zeigt

Oben jede Bibliothek mit Songs, Sets, gerade verbundenen Geräten und der letzten Änderung. Zur gewählten außerdem die Größe, die Sicherungen, die letzten Änderungen (wer was wann) und offene Bühnen samt dem, der gerade leitet.

Unter **Nutzung** siehst du, wer wann auf die Bibliothek zugegriffen hat — wahlweise für die letzten 24 Stunden, 7 oder 30 Tage:

- **Zahlen:** Anfragen, Personen, wie lange der Server damit beschäftigt war (Rechenzeit), wie viel übertragen wurde; dazu, was das Add-on gerade braucht (CPU im Schnitt seit dem Start, Arbeitsspeicher) und die Last des ganzen Home-Assistant-Rechners in der letzten Minute.
- **Wer** und **Wofür** als Ringdiagramme: der Anteil jeder Person an den Anfragen, und ob gelesen, geschrieben, live verbunden, auf der Bühne gespielt, die KI gefragt oder jemand abgewiesen wurde.
- **Verlauf:** Anfragen je Tag (bei 24 Stunden je Stunde).
- **Je Person** und **Besuche:** jede Person mit Rechenzeit und letztem Zugriff, und die einzelnen Besuche mit Uhrzeit. Anfragen ohne längere Pause (15 Minuten) gelten als ein Besuch.

Ein Musiker steht dort mit seinem Namen aus **Band**. Wer mit dem Token der Bibliothek verbunden ist, steht unter dem Namen, den er in der App beim Server einträgt — ohne Namen als „Ohne Namen“. „Abgewiesen“ sind Anfragen ohne gültigen Token. Gezählt wird nur wer, wann und wofür, nichts vom Inhalt. Die Zahlen liegen in `share/chordwright/.chordwright/usage.json` und reichen 31 Tage zurück; nur die Web-UI zeigt sie, die App und die Musiker sehen sie nicht.

### Von Hand

In Chordwright: **Einstellungen → Datenquelle**

- **Adresse:** eine der Adressen aus dem Protokoll, z. B. `https://192.168.1.20:4174`, ohne `/api` am Ende.
- **Token:** den aus dem Protokoll
- **Testen**, dann **Verbinden**. Die App lädt neu und liest und schreibt ab jetzt den Ordner auf dem Home-Assistant-Rechner.

Verbindet sich die erste App mit dem leeren Ordner, schreibt sie ihre Songs hinein. Mach das also von dem Gerät aus, auf dem deine Bibliothek gerade liegt. Jedes weitere Gerät verbindest du genauso.

Chrome fragt beim ersten Mal, ob die Seite auf Geräte im lokalen Netzwerk zugreifen darf. Das mit **Zulassen** bestätigen.

## Das Zertifikat

Die App läuft auf GitHub Pages, also über `https`. Browser lassen eine https-Seite nicht mit einem `http`-Server reden. Darum spricht das Add-on selbst https. Dabei gibt es zwei Fälle:

**Du hast schon Zertifikate in Home Assistant** (Add-on „Let's Encrypt" oder „Duck DNS"): Die liegen in `/ssl` als `fullchain.pem` und `privkey.pem`, und das Add-on nimmt sie automatisch. Als Adresse trägst du dann den Namen ein, für den das Zertifikat gilt, z. B. `https://deinname.duckdns.org:4174`. Heißen die Dateien anders, trag die Namen unter **Konfiguration** ein.

**Du hast keine** (der Normalfall, Home Assistant unter `http://homeassistant.local:8123`): Dann legt das Add-on eine **eigene kleine Zertifizierungsstelle** an und stellt sich damit ein Zertifikat für seine Adressen aus. Die IP-Adresse des Home-Assistant-Rechners holt es sich selbst; sie steht im Protokoll. Du installierst die Zertifizierungsstelle **einmal pro Gerät**, danach gibt es keine Warnungen mehr, auch nicht in der App auf dem Home-Bildschirm.

**iPhone / iPad**

1. In **Safari** `https://<Adresse aus dem Protokoll>:4174/ca.crt` öffnen. Beim ersten Mal kommt eine Warnung: *Details einblenden → Diese Website besuchen*.
2. „Profil geladen" bestätigen, dann *Einstellungen → Profil geladen → Installieren*.
3. *Einstellungen → Allgemein → Info → Zertifikatsvertrauenseinstellungen* → bei **Chordwright lokale CA** den Schalter einschalten. Ohne diesen Schritt geht es nicht.

**Mac**

Die Datei per Samba aus **share → chordwright → chordwright-ca.crt** holen (oder die Adresse oben im Browser laden), doppelklicken, in der Schlüsselbundverwaltung **Chordwright lokale CA** öffnen und unter *Vertrauen* „Immer vertrauen" wählen.

**Windows / Android:** Die Datei `chordwright-ca.crt` als vertrauenswürdige Stammzertifizierungsstelle bzw. als CA-Zertifikat installieren.

Die Zertifizierungsstelle bleibt dieselbe, solange du das Add-on nicht deinstallierst. Bekommt der Rechner eine neue IP-Adresse, stellt das Add-on beim nächsten Start ein neues Server-Zertifikat aus; auf den Geräten musst du nichts neu machen. Erreichst du Home Assistant unter einem weiteren Namen (z. B. `ha.fritz.box`), trag ihn unter **Konfiguration → hostnames** ein.

## Konfiguration

| Option | Standard | |
|---|---|---|
| `token` | leer | Leer lassen: Dann wird einmal einer erzeugt und gemerkt. Eigenen setzen: Dann gilt der. |
| `ssl` | an | Aus nur, wenn die App selbst über `http` läuft (z. B. `npm run dev` im LAN). |
| `certfile` / `keyfile` | `fullchain.pem` / `privkey.pem` | Dateinamen in `/ssl` |
| `folder` | `chordwright` | Unterordner in `share`, in dem die Bibliothek liegt |
| `backup_every_hours` | `24` | Alle so viele Stunden eine Sicherung, wenn sich etwas geändert hat. `0`: nur auf Knopfdruck |
| `backup_keep` | `14` | So viele automatische Sicherungen bleiben |
| `hostnames` | leer | Weitere Namen oder Adressen fürs Zertifikat, z. B. `ha.fritz.box` |
| `tunnel` | aus | Zusätzlich http ohne Zertifikat auf Port 4175, für einen Tunnel (siehe [Von unterwegs](#von-unterwegs-tunnel-mit-cloudflared)) |
| `public_url` | leer | Wo die Bibliothek über den Tunnel erreichbar ist, z. B. `https://songs.example.org`; steht in den QR-Codes der Musiker |
| `push` | an | Push-Mitteilungen an die Handys der Band (siehe [Push-Mitteilungen](#push-mitteilungen)) |
| `push_relay` | leer | Ein eigenes Relay statt `https://push.chordwright.app` |

Den Port änderst du unter **Netzwerk**. In der App trägst du dann diesen Port ein.

## Von unterwegs: Tunnel mit Cloudflared

Damit die Band auch von zu Hause an die Bibliothek kommt, ohne Portfreigabe am Router: ein Tunnel zu Cloudflare. Du brauchst eine eigene Domain bei Cloudflare (kostenloser Tarif reicht).

1. Das Add-on **Cloudflared** installieren (Repository `https://github.com/homeassistant-apps/repository`), aber noch nicht starten.
2. Hier unter **Konfiguration**: `tunnel` einschalten und bei `public_url` die Adresse eintragen, unter der die Bibliothek draußen erreichbar sein soll, z. B. `https://songs.example.org` (ein bloßer Name wie `songs.example.org` reicht auch). Add-on neu starten; im Protokoll steht dann `Von draußen https://songs.example.org`, sonst gilt die Adresse nicht. Es hört jetzt zusätzlich ohne https auf Port 4175 — die Verschlüsselung übernimmt der Tunnel.
3. Im Cloudflared-Add-on unter **Konfiguration → additional_hosts**:

   ```yaml
   - hostname: songs.example.org
     service: http://192.168.1.20:4175
   ```

   mit der IP-Adresse deines Home Assistant (*Einstellungen → System → Netzwerk*). `external_hostname` bleibt leer, wenn Home Assistant selbst nicht ins Internet soll. Cloudflared starten; beim ersten Start steht im Protokoll ein Anmelde-Link: öffnen, bei Cloudflare anmelden, die Domain wählen. Den DNS-Eintrag legt es selbst an.
5. Prüfen: `https://songs.example.org/api/health` im Browser zeigt `{"ok":true,…}`.
6. In der Web-UI unter **Band** steht jetzt `https://songs.example.org` in den QR-Codes der Musiker. Weitere Bibliotheken liegen darunter mit `/i/<name>`.

Über den Tunnel gilt dein eigener Token genauso — du kannst dich also auch unterwegs mit vollen Rechten verbinden. Halte ihn deshalb für dich; jeder Musiker bekommt nur seinen. Beide sind lange Zufallszahlen, die sich nicht erraten lassen.

Port 4175 ist im Heimnetz ohne https erreichbar. Willst du das nicht, stell ihn unter **Netzwerk** auf eine andere Nummer und trag die bei `service` ein; ohne Tunnel lass `tunnel` aus.

## Eigene Bibliotheken auf Einladung

Unter `/admin` → **Bibliotheken** → **Selbst anlegen** kann eine andere Band oder Gruppe sich auf deinem Server selbst eine Bibliothek anlegen, ohne dass du etwas einrichtest. Ab Werk aus.

1. Trag unter **Übersicht** dein Impressum ein, dann schalte „Selbst anlegen“ ein.
2. „Einladung erzeugen“ gibt einen Link. Er gilt einmal und 14 Tage.
3. Die Person bestätigt die Bedingungen (`/bibliothek-bedingungen`), gibt ihre E-Mail an und ist fertig: Die Bibliothek hat höchstens 5 Zugänge und den eingestellten Speicher.

Du betreibst damit einen Dienst für andere: Du bist ihr Auftragsverarbeiter (Art. 28 DSGVO) und musst auf Meldungen reagieren. Die Texte sind ein Entwurf, lass sie prüfen. Sperren und Löschen geht in der Liste der Bibliotheken.

## Push-Mitteilungen

Die iPhone-App meldet einem Musiker auch bei geschlossener App, wenn er eingeteilt wurde, ein Set mit ihm geändert wurde, eine Nachricht an ihn kam oder ein neuer Termin ihn fragt. Ob er das will, entscheidet jeder auf seinem Handy, je Art.

- **Was wohin geht:** Der Inhalt wird hier im Add-on für jedes Handy mit dessen eigenem Schlüssel verschlüsselt. Über das Relay `push.chordwright.app` (ein Cloudflare Worker) und Apple geht nur der verschlüsselte Inhalt und ein Platzhalter („Neuigkeiten in deiner Band“). Das Relay speichert nichts.
- **Abschalten:** `push: false`. Ein eigenes Relay (Quelltext im App-Repository unter `push/`) trägst du unter `push_relay` ein.
- Die angemeldeten Handys liegen in `.chordwright/push.json` und gehen in keine Sicherung.

## Die Songs als Dateien

Per Samba unter **share → chordwright**:

```
library/songs/*.chordpro   die Songs, in jedem Editor bearbeitbar
library/index.json         Titel, Tonart, Tempo
user/                      Capo, Abläufe, Setlists, Tags
backups/                   Sicherungen, je ein Ordner mit Datum
```

Speicherst du einen Song, sieht eine offene App die Änderung sofort. Legst du eine neue `.chordpro`-Datei ab, erscheint sie beim nächsten Start der App als Song.

## Wer hat was geändert

In der App trägst du beim Server deinen Namen ein. Der Server merkt sich dann zu jedem Song, jeder Setlist und jeder Einstellung, wer sie zuletzt wann geändert hat, und die App zeigt das unter *Datenquelle → Letzte Änderungen* und bei einem Konflikt zwischen zwei Geräten. Eine per Samba gespeicherte Datei steht dort als „von Hand“. Das Protokoll liegt in `share/chordwright/.chordwright/changes.json`.

## Sicherungen

Das Add-on sichert Bibliothek, Abläufe und Einstellungen selbst, nach `share/chordwright/backups/`:

- **Automatisch** alle `backup_every_hours` Stunden, aber nur, wenn sich seit der letzten Sicherung etwas geändert hat. Die neuesten `backup_keep` bleiben.
- **Auf Knopfdruck** in der App unter *Einstellungen → Sicherung → Auf dem Server*. Diese bleiben, bis du sie löschst.
- **Vor jedem Wiederherstellen** sichert der Server den Stand davor, damit sich auch das rückgängig machen lässt.

Jede Sicherung ist ein normaler Ordner. Einen einzelnen Song holst du per Samba zurück, indem du seine Datei aus `backups/<datum>/library/songs/` nach `library/songs/` kopierst.

Die Sicherungen liegen auf demselben Rechner wie die Bibliothek. Gegen einen Ausfall des Rechners hilft nur eine Kopie woanders hin: Die Songs und die Sicherungen landen in Home-Assistant-Sicherungen, wenn darin der Ordner „Share" mitgesichert wird.

## Gemeinsame Bühne

Ab Version 1.4.0 kann ein Gerät auf der Bühne **leiten** und die anderen **folgen**: Das leitende Gerät gibt Set, Lied, Liedwechsel und Start vor, die folgenden machen mit, im Takt. Eingestellt wird das in der App unter *Einstellungen → Bühne → Gemeinsame Bühne*. Das leitende Gerät sieht, wer gerade folgt und wer sich abgekoppelt hat. Mehrere Bühnen (etwa zwei Bands) können gleichzeitig über denselben Server laufen; jede hat einen eigenen Namen.

Am Add-on ist dafür nichts einzustellen. Es braucht keinen MQTT-Broker: Die Bühne läuft über dieselbe Verbindung wie die Bibliothek. Der Stand liegt nur im Speicher und verschwindet bei einem Neustart des Add-ons (das leitende Gerät stellt ihn nach wenigen Sekunden wieder her).

## Aktualisieren

Neue Versionen erscheinen im Add-on-Store wie bei jedem anderen Add-on; **Aktualisieren** klicken. Die Songs, der Token und das Zertifikat bleiben erhalten.

## Ohne Zugriff auf GitHub: als lokales Add-on

Falls Home Assistant das Repository nicht erreicht (etwa weil es privat ist): per Samba die Freigabe **addons** öffnen, den Ordner `chordwright-data` aus diesem Repository hineinziehen, sodass dort `addons/chordwright-data/config.yaml` liegt. Dann im Add-on-Store **⋮ → Nach Updates suchen**; das Add-on erscheint unter **Lokale Add-ons**. Für ein Update den Ordner erneut kopieren.

## Wenn etwas nicht geht

- **„Testen" schlägt fehl:** Läuft das Add-on (Protokoll)? Ist die Zertifizierungsstelle auf diesem Gerät installiert und (iPhone) in den Zertifikatsvertrauenseinstellungen eingeschaltet? Steht die Adresse im Protokoll unter „Gilt für"? Steht in der Adresse `https`?
- **Der Token wird abgelehnt:** Den Token noch einmal aus dem Protokoll kopieren, ohne Leerzeichen.
- **Zwei Geräte haben denselben Song geändert:** Beim Songtext fragt die App, welche Fassung gilt, oder behält beide. Einstellungen, Setlists und Tags führt sie selbst zusammen und fragt nur nach, wenn beide dasselbe Feld verschieden gesetzt haben.
