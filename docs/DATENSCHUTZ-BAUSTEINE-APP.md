# Bausteine für `DATENSCHUTZ.md` der App (Entwurf)

Die Datenschutzerklärung im App-Repo (`DATENSCHUTZ.md`, Stand Dezember 2026)
deckt Gerät, Cloudflare, TestFlight, Server und Band, Kamera, Mikrofon,
KI-Modus, Feedback, Apple Music und Spotify ab. Es fehlt oder ist überholt:

## A. Neuer Abschnitt: ChurchTools (optional)

Trägt eine Band im Chordwright-Server Adresse und Zugangsschlüssel ihrer
ChurchTools-Instanz ein, ruft der **Server** dort Termine, Dienste, Songs und
Dateien ab und kann Songs in den Ablaufplan eines Termins eintragen (nur
Hinzufügen). Musiker können mit einer Person in ChurchTools verknüpft werden.
Die App selbst spricht nicht mit ChurchTools. Verantwortlich für diese
Verarbeitung ist, wer den Server betreibt, und ChurchTools als dessen
Auftragsverarbeiter bzw. eigener Verantwortlicher für die dortigen Daten.
Der Verantwortliche dieser App erhält keine dieser Daten.

## B. Neuer Abschnitt: Mitteilungen aufs Gerät (iOS, optional)

Schaltest du Mitteilungen ein, meldet die App bei Apple (APNs) ein Gerät an
und gibt dem Server der Band eine Kennung (`handle`) und einen zufälligen
Schlüssel. Der Server schickt die Mitteilung über das Push-Relay
`push.chordwright.app` (Cloudflare Worker des Verantwortlichen) an Apple. Der
Inhalt ist mit dem Schlüssel deines Geräts verschlüsselt: weder das Relay noch
Apple können ihn lesen. Das Relay speichert nichts; es sieht für den Moment der
Weiterleitung die Kennung des Geräts, den Server und den Zeitpunkt, Cloudflare
dazu technische Verbindungsdaten wie in Abschnitt 3. Geräte, die der Server
oder Apple als ungültig meldet, oder die 90 Tage nicht erreicht wurden,
werden vergessen. Rechtsgrundlage: Einwilligung (Art. 6 Abs. 1 lit. a DSGVO)
durch das Einschalten; Widerruf in den Einstellungen der App oder des Geräts.

## C. Abschnitt 11 (KI-Hilfe beim Ablauf) anpassen

Aktuell: „… direkt von deinem Gerät an api.anthropic.com“. Mit einem
Schlüssel, den die Band im Server hinterlegt, läuft die Anfrage stattdessen
**über den Server der Band**: die App schickt Systemtext und Verlauf an den
Server, der mit dem Schlüssel der Bibliothek bei Anthropic anfragt und die
Anfragen mit Nutzung und Namen zählt (Tageslimit je Person). Verantwortlich
ist dann der Betreiber des Servers; der Verantwortliche dieser App erhält
nichts. Beide Wege nennen, den Schlüssel auf dem Gerät und den des Servers.

## D. Abschnitt 2 und 6 ergänzen

- Abschnitt 2 („kein Nutzerkonto, keine Registrierung“) gilt für den Dienst des
  Verantwortlichen. Ergänzen: „Ein Chordwright-Server kann seine Band
  verwalten: Zugänge, Einladung per QR-Code und eine Beitrittsseite. Was dort
  gespeichert wird, regelt der Betreiber.“
- Abschnitt 6 um den **Beitritt per QR-Code** erweitern: Name, Instrumente und
  Zeitpunkt der Bestätigung gehen an den Server der Band, nicht an den
  Verantwortlichen; die Leitung gibt frei; Löschen verlangst du bei der Leitung.
  Und um **Aufnahmen für Playalongs** (Recorder lädt Stems auf den Server der Band).

## E. Hinweis zum Urheberrecht

Kurz in Abschnitt 6 oder als eigener Abschnitt: Inhalte, die du auf einen
Server ablegst, legst du in eigener Verantwortung ab. Du musst die Rechte oder
eine Lizenz dafür haben. Der Verantwortliche stellt nur die Software bereit.

## F. Webseite (chordwright.app)

Prüfen: Impressum und Datenschutz verlinkt; das Feedback-Formular (Abschnitt 10)
nennt Cloudflare D1; Download-Seite verweist auf `updates.chordwright.app`.
