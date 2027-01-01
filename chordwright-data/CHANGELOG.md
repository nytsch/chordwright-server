# Changelog

## 2.29.0

- Verbundene Dienste sind jetzt Module: ChurchTools ist das erste und je Bibliothek zuschaltbar. Eingerichtet bleibt, was eingerichtet war; nichts ist neu zu verbinden.
- Für die App neu: `GET /api/services` und `/api/services/<Dienst>/…` (Termine, Dienste, Songs, Dateien, Ablaufplan in einem Format, das für jeden Dienst gleich ist). `/api/health` nennt die eingeschalteten Dienste samt dem, was sie können (`services`), `/api/band` die Person eines Musikers je Dienst (`people`).
- Die bisherigen Wege `/api/churchtools/…` bleiben für ältere Apps.

## 2.28.0

- Eigene Bibliotheken auf Einladung: Unter **Bibliotheken** in `/admin` schaltest du „Selbst anlegen“ ein und gibst Einladungslinks weiter. Wer einen hat, legt sich in Chordwright selbst eine Bibliothek für bis zu 5 Zugänge an (die Leitung und vier Musiker). Ab Werk aus; dafür muss dein Impressum eingetragen sein.
- Gegen Missbrauch: Jede Einladung gilt einmal und 14 Tage, falsche Codes werden gebremst, die Zahl der Bibliotheken und ihr Speicher sind begrenzt. Du kannst sperren und löschen; ihre Token bekommst du in `/admin` nicht.
- Datenschutz: Vor dem Anlegen bestätigt man die Seite `/bibliothek-bedingungen` (Auftragsverarbeitung, Regeln, Meldestelle). Die Leitung kann ihre Bibliothek samt Daten selbst löschen. Der Text ist ein Entwurf und gehört rechtlich geprüft.
- Neu: `GET/POST /api/signup`, `/api/admin/signup`, `/api/admin/libraries/<id>/block`, `DELETE /api/admin/account`, Seiten `/signup` und `/bibliothek-bedingungen`.

## 2.26.0

- Gruppen für Musiker: Unter **Band** trägst du bei einem Musiker ein, in welchen Gruppen er ist, z. B. „Sonntagsgodi-Leader“ (auch in `/admin`). In der App gibst du einen Entwurf damit erst nur für eine Gruppe frei: Sie sieht ihn und wird nach dem Termin gefragt, auch per Push, alle anderen erst, wenn du ihn ganz freigibst. Rechte gibt eine Gruppe keine. `/api/band` nennt sie als `groups`.
- ChurchTools: Die Termine nennen zu jedem Dienst jetzt auch seinen Namen (`serviceName`, z. B. „Schlagzeug“). Damit kann die App beim Abholen der Termine die Besetzung mit dem richtigen Instrument eintragen. Darf der Login-Token die Dienste nicht lesen, kommen die Termine wie bisher ohne Namen.

## 2.25.0

- Reiter „KI“ in `/admin`: API-Schlüssel, Zugangspasswort (auch ganz aus), Limits je Gerät und für alle zusammen und die Nutzung des KI-Modus. Der Server speichert nichts davon, er fragt den KI-Dienst. Aus, solange `CHORDWRIGHT_AI_TOKEN` nicht gesetzt ist (nur für den Betreiber des Dienstes, auf dem VPS in `.env`), und nur für den Besitzer des Servers.
- Neu: `GET` und `POST /api/admin/ai`.

## 2.24.0

- Postfach in `/admin`: Rückmeldungen aus App und Webseite lesen, freigeben, öffentlich beantworten und löschen. Der Server speichert nichts davon, er fragt den Feedback-Dienst. Aus, solange `CHORDWRIGHT_FEEDBACK_TOKEN` nicht gesetzt ist (nur für den Betreiber des Dienstes, auf dem VPS in `.env`), und nur für den Besitzer des Servers.
- Neu: `GET /api/admin/feedback`, `POST` und `DELETE /api/admin/feedback/<id>`.

## 2.23.1

- Impressum und Datenschutz als Seiten des Servers: `/impressum` und `/datenschutz` (bei weiteren Bibliotheken unter `/i/<id>/…`), ohne Anmeldung lesbar. Der Betreiber bzw. die Leitung trägt Verantwortlichen, Anschrift, E-Mail, Hoster und Aufsichtsbehörde in der Verwaltung ein (Übersicht, `GET/POST /api/admin/legal`) und kreuzt an, ob ChurchTools, KI und Push genutzt werden; der Datenschutztext nennt nur, was zutrifft. Verlinkt von `/admin`, der Beitrittsseite (der Haken führt zum Text) und der Web-UI. Dazu `/nutzungshinweise`: wer Songs, Texte und Akkorde ablegen und weitergeben darf (Urheberrecht, auch für Aufnahmen und Spuren, nur innerhalb der Gruppe) und wohin Hinweise auf Rechtsverletzungen gehen. Die Texte sind ein Entwurf und gehören rechtlich geprüft.
- Die Seite `/admin` lädt sich nicht mehr alle 30 Sekunden neu; „Aktualisieren“ holt den Stand, und nur während ein Update läuft fragt sie alle 5 Sekunden nach.

## 2.23.0

- Audio aufräumen: Die Verwaltung unter `/admin` hat den Bereich „Audio“. Er listet alle hochgeladenen Aufnahmen mit Größe, Datum und den Liedern, die darauf verweisen; Dateien, auf die kein Lied mehr verweist, sind als „Verwaist“ markiert und lassen sich einzeln oder alle auf einmal löschen. Eine noch benutzte Datei löscht nur, wer es nach Rückfrage ausdrücklich bestätigt.
- Neu: `GET /api/admin/audio` und `DELETE /api/admin/audio/<id>` (nur der Besitzer; eine benutzte Datei braucht `?force=1`, sonst 409).

## 2.22.0

- Neue Verwaltung unter `/admin` in sechs Bereichen: Übersicht (was zu tun ist, Zugang zum Verbinden der App), Bibliotheken, Band, Lieder (Vorschläge übernehmen oder ablehnen, letzte Änderungen), Sicherungen und System. Das alte Panel bleibt unter `/admin/panel/` für KI-Schlüssel, ChurchTools und feinere Rechte.
- Bibliotheken für Administratoren: Der Besitzer des Servers legt Bibliotheken an (`/api/admin/libraries`) und gibt ihren Verwaltern einen Link `/i/<id>/admin#token=…`; der Token steht nach dem `#` und geht nie an den Server. Ein Verwalter sieht nur seine Bibliothek, Neustart, Update, Server-Log und andere Bibliotheken antworten ihm mit 403.
- Band verwalten ohne das alte Panel: Zugänge anlegen, Rechte ändern, entfernen, mit QR-Code zum Verbinden der App (`/api/admin/members`).
- Einladung per QR-Code: Die Leitung schaltet sie ein (`/api/admin/join`), die Beitrittsseite `/join#c=<code>` fragt Name und Instrumente, verlangt die Bestätigung eines Datenschutzhinweises und der Rechte an den Inhalten und legt erst nach Freigabe einen Zugang an. Der Token geht genau einmal an das anfragende Gerät; falsche Codes sperren 30 Sekunden, offene Anfragen sind begrenzt und verfallen nach 7 Tagen, abgelehnte verlieren sofort den Namen.
- `POST /api/admin/qr` liefert einen QR-Code als SVG (der Text im Body, nie in der Adresse).
- Neu in `docs/`: eine Vorlage für den Datenschutz von Server-Betreibern und Bausteine für die Erklärung der App.

## 2.21.0

- Die Web-UI des Add-ons auch ohne Home Assistant (VPS): Musiker-Zugänge, QR-Codes zum Verbinden, weitere Bibliotheken, KI-Schlüssel und ChurchTools. Die Seite `/admin` öffnet sie nach der Anmeldung mit dem Token unter `/admin/panel/`; der Server reicht sie durch, sie selbst antwortet weiter nur auf dem eigenen Rechner. Die Anmeldung ist ein Cookie (`POST /api/admin/session`, HttpOnly, SameSite=Strict, 12 h, nur für `/admin/panel`), das nur eine HMAC des Tokens trägt. Unter Home Assistant bleibt alles beim Ingress.
- Neustart aus der Verwaltung: `POST /api/admin/restart` beendet das Programm, Docker startet es neu (`restart: unless-stopped`). Nur das Programm ohne Home Assistant mit Web-UI (VPS), nie die Desktop-App; sonst 409. Die Seite `/admin` hat dafür den Knopf „Server neu starten“.
- `compose.vps.yaml` startet die Web-UI (`ADDON_INGRESS_PORT`) und setzt `public_url` auf `https://${CHORDWRIGHT_DOMAIN}`, damit der QR-Code die Adresse von draußen zeigt; ohne Home Assistant ist sie die Vorgabe.

## 2.20.0

- Protokoll in der Verwaltung: Die Seite `/admin` zeigt die letzten Änderungen an der Bibliothek (wer, was, wann) und das Server-Log seit dem Start. Dazu `GET /api/admin/log` (die letzten bis zu 1000 Zeilen aus stdout/stderr, im Speicher gehalten, Tokens geschwärzt) und `GET /api/admin/changes` (wie `/api/changes`), beide nur mit dem Token des Besitzers.
- Abgewiesene Anfragen (falscher oder abgelaufener Token) stehen im Log, mit Weg und `x-forwarded-for`, höchstens eine Zeile alle 5 Sekunden.

## 2.19.0

- Sicherungen in der Verwaltung: Die Seite `/admin` listet alle Sicherungen und kann eine anlegen, als ZIP herunterladen, die Bibliothek darauf zurücksetzen (der jetzige Stand wird vorher gesichert) und eine löschen. Dazu `GET /api/backups/:id/zip` (ein ZIP ohne Kompression, darin der Ordner `chordwright-<id>/` so, wie er auf dem Server liegt) und alle Sicherungs-Wege auch unter `/api/admin/backups…`, nur mit dem Token des Besitzers.

## 2.18.0

- Updates über die Verwaltung: `POST /api/admin/update` legt eine Anforderung für das neueste Release ab (nur Besitzer-Token, nur wenn es neuer ist und der Updater eingerichtet ist), `GET /api/admin/update` zeigt zusätzlich `job` (installiert, angefordert, Stand des letzten Laufs). Der Server selbst bekommt keinen Docker-Zugriff: auf dem VPS führt ein systemd-Pfad-Dienst (`scripts/vps-updater/`, einmal `sh scripts/vps-updater/install.sh`) ein festes Skript aus — `git pull --ff-only`, Versionsprüfung gegen `compose.yaml`, `docker compose up -d --build`. Die Seite `/admin` hat dafür den Knopf „Update einspielen“.

## 2.17.0

- Verwaltung über HTTPS, für einen Server ohne Home Assistant (VPS): `GET /api/admin/status` (Version, Laufzeit, Last, Speicher, Daten, Sicherungen, Leistung der letzten Tage, Sicherheitsprüfung) und `GET /api/admin/update` (neueste Version auf GitHub gegen die laufende). Nur mit dem Token des Besitzers — kein Musiker, kein gekoppelter Browser, nie ohne gesetzten Token — und nur lesend. Dazu die Seite `/admin`, die den Token fragt und diese Wege zeigt.

## 2.16.0

- Audio für Playalongs: `POST /api/audio` nimmt eine Aufnahme (m4a, mp3, flac, wav, ogg, bis 512 MB) und legt sie unter ihrem Inhalts-Hash in `audio/` ab, `GET /api/audio/:id` liefert sie mit `Range` (Spieler springen damit), `?token=` geht für ein Audio-Element. Hochladen dürfen Besitzer und Musiker mit `all`/`admin`, lesen alle mit Zugang. `/api/health` sagt `audio: true`. Die Dateien gehören nicht zu den Sicherungen.

## 2.15.1

- ChurchTools: Die Termine kommen wieder (`/api/churchtools/events`, `/events/:id`). ChurchTools lehnte die Abfrage mit 400 ab, weil der Server `include[]=eventServices` als Liste schickte; ChurchTools erwartet `include=eventServices`. Eine Seite hat jetzt höchstens 100 Einträge, wie ChurchTools es verlangt. Sagt ChurchTools Nein, steht der Anfang seiner Begründung im Log.

## 2.15.0

- ChurchTools: Die Songs eines Sets lassen sich in den Ablaufplan eines Termins eintragen, der schon einen hat: `POST /api/churchtools/events/:id/agenda` mit `{ songs: [{ title }] }` zeigt erst, was passiert (je Song `add`, `present` oder `missing`, dazu wohin), mit `write: true` trägt der Server die neuen Songs ein, hinter dem letzten Song des Ablaufs und mit dem Standard-Arrangement. Er fügt nur hinzu, nichts wird geändert oder gelöscht. Nur Besitzer und Leitung. Der Benutzer des Tokens braucht in ChurchTools das Recht, Ablaufpläne zu bearbeiten.

## 2.14.2

- ChurchTools: Der Download einer Datei klappt auch, wenn ChurchTools beim ersten Aufruf ein Cookie setzt und auf dieselbe Adresse weiterleitet (so liefert `?q=public/filedownload` bei einer Anmeldung per Token). Der Server schickt die Cookies der Weiterleitungen beim nächsten Aufruf mit, nur an dieselbe Instanz.

## 2.14.1

- ChurchTools: Eine Datei, die ChurchTools auf seinen Speicher weiterleitet, kommt jetzt an: der Server folgt bis zu drei Weiterleitungen, aber nur innerhalb der eigenen Instanz (der Token geht nirgends sonst hin). Antwortet ChurchTools mit einem Status, den der Server nicht kennt, steht er in der Antwort (`{ error: "upstream", reason: "failed", status }`) und im Log.

## 2.14.0

- ChurchTools: Jeder Musiker darf die Dateien eines Arrangements holen (`GET /api/churchtools/file?url=`), damit ein PDF, das ein Block im Set aus ChurchTools verlinkt, auf der Bühne bei jedem aufgeht. Erlaubt sind nur Adressen der eigenen Instanz mit `?q=public/filedownload&…` oder `/api/files/song_arrangement/…`; alles andere bleibt Leitung und Besitzer vorbehalten (403 `leaders only`).

## 2.13.0

- Mitleiter auf der gemeinsamen Bühne: Neben dem Leiter kann ein Folger mitleiten. Seine Schritte (Sprung, Start, Stopp, anderes Lied, „Von vorn“, Live-Wunsch) gehen an den Leiter, der sie übernimmt und weiterleitet. Für die App: `POST /api/stage/:raum/nudge` mit `{ state, name? }`. Der Raum trägt den letzten Schritt als `nudge: { id, client, name, state, at }`, `/api/health` sagt `stageNudge: true`. Ältere Apps sehen davon nichts.
## 2.12.0

- Push-Mitteilungen: Die iPhone-App kann einem Musiker auch bei geschlossener App melden, dass er eingeteilt wurde, ein Set mit ihm geändert wurde (gesammelt über 5 Minuten), eine Nachricht für ihn da ist oder ein neuer Termin ihn fragt. Der Inhalt ist Ende-zu-Ende verschlüsselt: Nur das Add-on und das Handy lesen ihn, das Relay `push.chordwright.app` und Apple sehen nur einen Platzhalter. Neue Optionen `push` (an) und `push_relay`.
- Für die App: `PUT`/`DELETE /api/push/:device`, `/api/health` sagt `push: { relay, serverId }`. Die Handys liegen in `.chordwright/push.json` und gehen in keine Sicherung.

## 2.11.0

- QR-Codes in der Web-UI tragen jetzt den Fingerabdruck der eigenen Zertifizierungsstelle (`&pin=`), solange die Verbindung über das Heimnetz geht. Über den Tunnel nicht, dort zeigt Cloudflare ein eigenes Zertifikat. Eine App, die den Fingerabdruck kennt, vertraut genau diesem Server, ohne dass jemand das Zertifikat installiert. Ältere Apps übergehen ihn.
- Nur die Bühne: Mit `--stage-only` bietet der Server nur die gemeinsame Bühne an (`/api/health`, `/api/time`, `/api/stage…`, `/api/events`, `/api/pair`, `/ca.crt`), alles andere ist 404 `stage only`. Für einen Rechner auf der Bühne ohne Internet, während die Bibliothek woanders liegt. `/api/health` sagt dann `stageOnly: true` und nennt keine Datenbanken.
- Für Programme, die den Server starten: `lan.pin` in `--ready-json` und `Lan::pin` in der Bibliothek, `ca_pin`/`ca_pin_of` zum Berechnen.

## 2.10.0

- ChurchTools: Der Server holt Termine, wer dabei Dienst hat, Ablaufpläne und Songs aus ChurchTools. In der Web-UI unter **ChurchTools** trägst du die Adresse deiner Instanz und den Login-Token eines ChurchTools-Benutzers ein. Beim Speichern prüft der Server, wem der Token gehört. Der Token bleibt auf dem Server, geht nie an die App und nie in eine Sicherung. In ChurchTools liest der Server nur.
- Wer ist wer: Unter **ChurchTools** bekommt jeder Musiker die Nummer seiner Person in ChurchTools. Dann weiß die App bei jedem Termin, welcher Musiker Dienst hat, und jeder Musiker findet seine Termine.
- Für die App: `GET /api/churchtools` (wem der Token gehört), `/api/churchtools/events?from=&to=&person=`, `/api/churchtools/events/:id` (mit Ablaufplan), `/api/churchtools/songs?q=`, `/api/churchtools/songs/:id`, `/api/churchtools/file?url=` (Dateien eines Arrangements) und `/api/churchtools/mine`. Alles für dich und wer **Sets bearbeiten** darf oder mehr, sonst nur `mine`. Jeder Dienst trägt `member`, wenn ein Musiker diese Person ist. `/api/health` sagt `churchtools: true`; `/api/band` und `/api/health` (`member`) nennen die Person als `churchtools`.

## 2.9.0

- Abläufe: Jeder Musiker kann eigene Abläufe anlegen, ändern und löschen, auch mit **Nur lesen**. Standardabläufe bleiben bei denen, die **Songs und Sets bearbeiten** dürfen. Du kannst sie aber einzelnen Musikern freigeben, in der Web-UI unter **Band** → **Darf diese Standardabläufe ändern**. Der Server prüft bei jedem Speichern, dass sonst nichts an den Song-Einstellungen geändert wird.
- Für die App: Ein Ablauf mit `owner` (Musiker-ID) gehört diesem Musiker. `/api/health` (`member`) und `/api/band` nennen die Freigaben als `arrangements` (`<Song>/<Ablauf>` oder `<Song>/*`).

## 2.8.0

- Nachrichten: Ein Musiker kann der Leitung etwas melden, zum Beispiel einen Fehler in einem Song. Die Leitung, also du und jeder Musiker, der **Sets bearbeiten** darf oder mehr, schreibt einem Musiker oder allen, zum Beispiel „Du wurdest einem Termin zugeteilt“. Wer eine Nachricht bekommen hat, bestätigt, dass er sie gelesen hat; der Absender sieht, wer wann.
- Für die App: `GET`/`POST /api/messages`, `POST /api/messages/:id/read`, `DELETE /api/messages/:id`; `/api/health` sagt `messages: true`, und über `/api/events` kommt `event: message`. Die Nachrichten liegen in `.chordwright/messages.json` und gehen in keine Sicherung. Die Web-UI zeigt sie nicht.

## 2.7.0

- Änderungen vorschlagen: Ein Musiker kann neu **Änderungen vorschlagen** dürfen (in der Web-UI unter **Band** einstellbar). Er liest wie bisher alles, schreibt aber nichts direkt. Was er in seiner Kopie der Bibliothek ändert, schickt er als Vorschlag zurück, und erst wenn du ihn annimmst, steht es in der Bibliothek. Jeder Musiker, der mehr als nur lesen darf, kann so auch vorschlagen, was er selbst nicht darf, zum Beispiel einen Song löschen.
- Beim Annehmen wird jede Änderung auf den Stand geschrieben, auf dem sie gemacht wurde. Hat sich ein Song inzwischen geändert, bleibt er im Vorschlag offen und kommt mit dem jetzigen Stand zurück, zum Zusammenführen oder trotzdem Übernehmen. Unter **Letzte Änderungen** steht sie unter dem Namen dessen, der sie vorgeschlagen hat, und sagt wie jede andere, was sich geändert hat.
- Für die App: `GET`/`POST /api/proposals`, `GET`/`DELETE /api/proposals/:id`, `POST /api/proposals/:id/accept`; `/api/health` sagt `proposals: true`. Die Vorschläge liegen in `.chordwright/proposals/` und gehen in keine Sicherung.
- Neues Recht **Admin: auch Vorschläge übernehmen**: wie Songs und Sets bearbeiten, dazu sieht ein Admin alle Vorschläge und übernimmt oder lehnt sie ab, über dieselben Wege wie du (für die App). Songs löschen bleibt bei dir, auch über einen Vorschlag: Eine Löschung darin bleibt offen, bis du sie übernimmst (`held`).
- Neu je Musiker: **spielt mit** (Haken unter **Band**, Voreinstellung an). Ohne Haken liest er nur mit, mit **Änderungen vorschlagen** schlägt er auch Songs vor, aber er wird nicht nach Terminen gefragt und nicht eingeteilt. In der Liste steht „nicht in der Planung“. Für die App: `plays` in `/api/band` und `/api/health`; seine Termin-Antworten (`availability.<id>`) weist der Server ab.
- Web-UI, neuer Abschnitt **Vorschläge**: jeder offene Vorschlag mit Absender, Notiz und für jede Änderung einem Zeilenvergleich (rot was wegfällt, grün was dazukommt). **Ausgewählte übernehmen** schreibt die angehakten Änderungen, **Trotzdem übernehmen** auch die, die sich seitdem geändert haben, **Ablehnen** schließt ihn. Darunter die zuletzt entschiedenen. Die Karte der Bibliothek zeigt, wie viele Vorschläge warten.

## 2.6.2

- **Letzte Änderungen** bei Abläufen: Teile heißen nach ihrem Namen („Verse 1“) statt nach ihrer Kennung, ein neu erzeugter Teil mit gleichem Namen gilt als geändert statt als weg und neu, und geänderte Takte oder Wiederholungen stehen da — „Lord I Need You › Standard › Verse 1: Takte 8 → 12“. Ändert sich die Länge eines Ablaufs, steht auch die Summe der Takte da.
- Was in einem Set, einem Ablauf oder einem Teil geschah, nennt den ganzen Weg dorthin: Song, Ablauf, Teil.

## 2.6.1

- **Letzte Änderungen**: Ein neu angelegter Eintrag sagt jetzt auch, womit er beginnt — das erste Set mit Namen, die ersten Tags, die Tags eines Songs in den Song-Einstellungen — statt nur „neu“.

## 2.6.0

- **Letzte Änderungen** sagen jetzt, was sich geändert hat: bei Tags welcher dazukam, wegfiel oder umbenannt wurde, bei Sets welches Set und welcher Song darin, bei Songs die geänderten Angaben (z. B. Tonart G → A) und wie viele Zeilen Text. Die App zeigt das rechts neben dem Eintrag. Mehrere Speichervorgänge kurz hintereinander werden zusammen beschrieben.
- Ein Speichervorgang, der nichts ändert, steht nicht mehr in der Liste. Bisher schrieb die App die Tag-Liste bei jeder Song-Änderung neu, und jeder davon erschien als „Tags geändert“.

## 2.5.2

- Web-UI, **Band**: Die Liste der Musiker und der gewählte Musiker stehen nebeneinander, am Handy untereinander. Eine lange Liste scrollt für sich, ab neun Musikern mit einem Suchfeld; der gewählte bleibt darin im Bild, und sein QR-Code steht beim Durchklicken immer an derselben Stelle.
- Den QR-Code eines Musikers weitergeben: **Bild kopieren** legt ihn mit dem Namen darunter als Bild in die Zwischenablage, zum Einfügen in eine Nachricht. **Link kopieren** kopiert den Link dahinter — wer ihn am Handy antippt, ist gleich verbunden. **Speichern** lädt ihn als PNG herunter, am Handy teilt **Teilen** ihn direkt. Auch Rechtsklick oder langes Tippen auf den Code kopiert ihn jetzt als Bild. Der QR-Code der Bibliothek selbst bekommt diese Knöpfe nicht: Ihr Token darf alles.
- Mit eigener CA und ohne Tunnel bekommt jetzt auch jeder Musiker zwei QR-Codes wie die Bibliothek: **1 Zertifikat** (einmal pro Gerät), dann **2 Verbinden**, das Chordwright gleich mit seinem Zugang öffnet. Bisher fehlte ihm das Zertifikat, und sein Gerät ließ die App nicht an den Server. Beide lassen sich kopieren und verschicken.

## 2.5.1

- Web-UI, Abschnitt **Band**: Die Musiker stehen jetzt nach ihren Rechten sortiert — wer Songs und Sets bearbeiten darf oben, dann wer Sets bearbeiten darf, dann wer nur liest — und innerhalb davon alphabetisch nach Namen.

## 2.5.0

- Nutzung: In der Web-UI bekommt jede Bibliothek einen Abschnitt **Nutzung** — wer wann auf die Bibliothek zugegriffen hat, für die letzten 24 Stunden, 7 oder 30 Tage. Zahlen zu Anfragen, Personen, Rechenzeit und übertragenen Daten, dazu die Last des Add-ons (CPU im Schnitt, Arbeitsspeicher) und des ganzen Rechners. Zwei Ringdiagramme zeigen, wer wie viel angefragt hat und wofür (Lesen, Schreiben, Live-Verbindung, Bühne, KI, Sicherungen, Abgewiesen), Säulen den Verlauf, eine Tabelle jede Person mit ihrem letzten Zugriff, und darunter die einzelnen Besuche mit Uhrzeit.
- Musiker stehen dort mit ihrem Namen, Geräte mit dem Token der Bibliothek unter dem Namen, den die App beim Server einträgt. Gezählt wird nur, nichts vom Inhalt; die Zahlen liegen in `.chordwright/usage.json` im Ordner und reichen 31 Tage zurück. Kein Weg der API gibt sie heraus.

## 2.4.0

- KI im Ablaufplaner über den Server: In der Web-UI bekommt jede Bibliothek einen Abschnitt **KI**. Dort trägst du einen Anthropic-Schlüssel ein und stellst ein, wie viele Fragen am Tag jeder Musiker stellen darf (Voreinstellung 2) und wie viele du selbst stellst (leer: ohne Grenze). Je Musiker lässt sich das unter **Band** ändern, 0 heißt keine KI. Der Schlüssel bleibt auf dem Server und geht nie an die App und nie in eine Sicherung. Der Server legt Modell und Umfang jeder Anfrage selbst fest. Die Web-UI zeigt je Zugang die Fragen von heute und diesem Monat samt Tokens und Suchen (`.chordwright/assistant.jsonl` im Ordner).
- `POST /api/assistant` für die App. `/api/health` sagt mit `assistant`, ob ein Schlüssel hinterlegt ist, und mit einem Token in `assistantQuota`, wie viel davon heute schon verbraucht ist.

## 2.3.1

- Web-UI unter Home Assistant: Nach **Aufnehmen**, **Speichern**, **Verlängern** und beim Tipp auf einen Musiker blieb die Seite schwarz, vor allem in der App am Handy. Der Sprung zum Abschnitt Band (`#band`) scrollte auch die Seite von Home Assistant um den Iframe herum mit. Jetzt scrollt nur noch die Web-UI selbst.

## 2.3.0

- Was ein Musiker darf, stellst du je Musiker ein: **Nur lesen** (wie bisher), **Sets bearbeiten** (Sets und Besetzung) oder **Songs und Sets bearbeiten** (auch Songs und Abläufe). Songs löschen und Sicherungen bleiben bei dir. `/api/health` und `/api/band` nennen es als `can`.

## 2.2.1

- `public_url` nimmt auch einen bloßen Namen (`band.example.org`, wie bei Cloudflare eingetragen) und setzt `https://` davor; bisher galt er stillschweigend nicht, und die QR-Codes der Musiker zeigten nur Adressen im Heimnetz.
- Mit `public_url` bekommt auch der eigene QR-Code einer Bibliothek die Adresse von draußen zur Wahl (letzter Chip über dem Code, ohne Zertifikatsschritt).

## 2.2.0

- Die Band: In der Web-UI bekommt jede Bibliothek eine Liste ihrer Musiker, jeder mit Rollen (D, P, A, E, B, S) und eigenem Zugang samt QR-Code, befristet (1 Tag bis 30 Tage) oder bis auf Widerruf. Ein Musiker liest Songs, Sets und Abläufe, spielt auf der gemeinsamen Bühne mit und trägt ein, wann er kann — sonst schreibt er nichts. Verlängern behält den Zugang, Von der Liste nehmen sperrt ihn sofort.
- Von unterwegs über einen Tunnel: Mit `tunnel` hört der Server zusätzlich ohne https auf Port 4175, etwa für das Cloudflared-Add-on; `public_url` ist die Adresse von draußen und steht in den QR-Codes der Musiker. Anleitung in der Dokumentation.
- `/api/health` sagt mit einem Token, was er darf (`access`: `owner`, `member`, `expired`, `none`; beim Musiker `member` und `until`), `/api/band` nennt die Musiker mit ihren Rollen.

## 2.1.0

- Mehrere Bibliotheken: In der Web-UI legst du weitere an, jede mit eigenem Ordner (`share/chordwright-<name>`), eigenem Token, eigenen Sicherungen und eigener Bühne, erreichbar unter derselben Adresse mit `/i/<name>`. Umbenennen, neuer Token und Entfernen (der Ordner bleibt) gehen dort auch. Für die App ändert sich nichts: Sie verbindet sich per QR-Code wie bisher.
- Die Web-UI zeigt jetzt mehr als den QR-Code: jede Bibliothek mit Songs, Sets, gerade verbundenen Geräten und letzter Änderung; zur gewählten Größe, Sicherungen, die letzten Änderungen mit Namen und offene Bühnen.
- Das Add-on trägt das Chordwright-Zeichen als Icon und Logo im Add-on-Store.

## 2.0.0

- Der Server ist neu geschrieben, in Rust statt Node: eine einzige Programmdatei von etwa 3 MB. Das Image des Add-ons schrumpft von rund 150 MB auf unter 5 MB und startet schneller; es kommt ohne Docker Hub aus (Home Assistants Basis-Image von ghcr.io zum Laden, das Image selbst ist nur die Programmdatei). Ordner, Token, Zertifikate und die einmal installierte CA bleiben, wie sie sind — für die App ändert sich nichts.
- Das Add-on baut nichts mehr auf dem Home-Assistant-Rechner: Es holt die fertige Programmdatei aus dem Release dieser Version und prüft sie gegen deren Prüfsumme.
- Derselbe Server läuft jetzt auch in der Chordwright-Desktop-App selbst (Bibliothek als Ordner auf dem Rechner); es gibt ihn nur noch einmal.
- Das Add-on hat eine Web-UI (*Web-UI öffnen*, auf Wunsch in der Seitenleiste): ein QR-Code, mit dem sich ein Gerät verbindet — mit der Kamera-App gescannt öffnet er Chordwright mit Adresse und Token, und die App kann ihn auch selbst scannen. Bei der eigenen Zertifizierungsstelle steht davor ein zweiter Code, der das Zertifikat lädt. Hat der Rechner mehrere Adressen, wählt man, für welche der Code gilt.
- Ist der Port unter *Netzwerk* umgestellt, nennen Protokoll und QR-Code jetzt diesen statt 4174.
- Mit eigenen Zertifikaten (Let's Encrypt, DuckDNS) zeigt das Protokoll die Namen aus dem Zertifikat als Adresse, ohne https die IP-Adressen des Rechners.
- Beim Beenden schreibt der Server das Änderungsprotokoll noch fertig.
- Von Hand: `chordwright-server` aus dem Release oder `cargo run --release -- --dir ./data`. Die Programmdateien für Linux sind jetzt statisch gebaut (`…-unknown-linux-musl`, auch für ARM).

## 1.7.0

- Der Server kann sich selbst eine kleine Zertifizierungsstelle anlegen (`--own-ca <ordner>`), wie es das Add-on tut, und spricht damit https unter den Namen und Adressen des Rechners. Für die Desktop-App, die eine Bibliothek im WLAN freigibt.
- `--loopback-port`: derselbe Server zusätzlich per http auf `127.0.0.1`, für das Programm, das ihn gestartet hat. `--ready-json` nennt dann beides: diese Adresse und die fürs Netz.
- Ein belegter Port oder ein Ordner, in den der Server nicht schreiben darf, beendet ihn jetzt mit einer Meldung statt ihn halb gestartet stehen zu lassen.
- Am Add-on ändert sich nichts; es nutzt dieselbe CA-Logik wie bisher, nur an anderer Stelle im Code.

## 1.6.0

- Den Server gibt es jetzt auch als einzelne Programmdatei für macOS (Intel, Apple Silicon und beides in einem), Windows und Linux, ohne installiertes Node. Sie hängt an jedem Release und ist für die Desktop-App gedacht, die damit eine Bibliothek als Ordner auf demselben Rechner führen kann.
- Für Programme, die den Server selbst starten: `--port 0` nimmt einen freien Port, `--ready-json` meldet ihn als eine JSON-Zeile, und mit `--exit-with-stdin` endet der Server, sobald das startende Programm weg ist.
- Unter Windows scheiterte ein Speichern gelegentlich, wenn die Datei im selben Moment gelesen wurde (`EPERM`). Der Server versucht es jetzt kurz erneut.
- Am Add-on ändert sich nichts.

## 1.5.0

- Gemeinsame Bühne: Das leitende Gerät sieht, wer gerade folgt — mit Namen, und ob jemand gerade mitläuft oder sich abgekoppelt hat. Neue Schnittstelle `/api/stage/:raum/here`; der Bühnenstand nennt die Folgenden unter `followers`.

## 1.4.0

- Gemeinsame Bühne: Ein Gerät leitet, die anderen folgen — Set, Lied, Liedwechsel und Start, im Takt. Mehrere Bühnen gleichzeitig, jede mit eigenem Namen. Neue Schnittstellen `/api/stage` und `/api/time`; die Bühnenstände gehen als benanntes Ereignis `stage` über `/api/events`.

## 1.3.1

- Ein Datensatz, den es noch nicht gibt, kann mit `?quiet=1` als `200` statt `404` erfragt werden. Die App tut das und füllt damit nicht mehr bei jedem Start die Browser-Konsole mit roten 404-Zeilen.
- Behoben: Etwa jedes zweihundertste Zertifikat der eigenen CA war ungültig (Seriennummer mit führender Null, von OpenSSL 3 als „illegal padding“ abgelehnt). Das Add-on konnte dann nicht starten; ein Neustart half meist.

## 1.3.0

- Der Server merkt sich, wer welchen Datensatz zuletzt wann geändert hat (Name aus der App, `X-Chordwright-User`), auch Änderungen von Hand per Samba und Wiederherstellungen. Neue Schnittstelle `/api/changes`; Lesezugriffe liefern die letzte Änderung mit.

## 1.2.0

- Sicherungen: automatisch nach Zeitplan (neue Optionen `backup_every_hours`, `backup_keep`), nur wenn sich etwas geändert hat, und auf Knopfdruck aus der App. Sie liegen als Ordner unter `share/chordwright/backups/`.
- Wiederherstellen aus der App; der Stand davor wird vorher selbst gesichert.
- Neue Schnittstelle `/api/backups`.

## 1.1.0

- Eigene kleine Zertifizierungsstelle statt eines selbstsignierten Zertifikats: einmal pro Gerät installieren (`/ca.crt`), danach keine Warnungen mehr — auch nicht in einer App vom Home-Bildschirm.
- Das Zertifikat trägt die IP-Adressen des Home-Assistant-Rechners (per Supervisor) und die Namen aus der neuen Option `hostnames`; ändert sich eine Adresse, wird es neu ausgestellt.
- Das Protokoll zeigt die tatsächlichen Adressen.

## 1.0.0

Erste Version.

- Bibliothek als Ordner mit `.chordpro`-Dateien unter `/share/chordwright`, per Samba erreichbar.
- Token wird beim ersten Start erzeugt; https mit den Zertifikaten aus `/ssl` oder selbstsigniert.
- Revisionen für jeden Datensatz: Änderungen von zwei Geräten werden erkannt und zusammengeführt statt überschrieben.
