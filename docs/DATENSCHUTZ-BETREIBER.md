# Datenschutz für Betreiber eines Chordwright-Servers (Vorlage)

Wer einen Chordwright-Server betreibt (Band, Gemeinde, Chor), ist für die Daten
darauf selbst verantwortlich, nicht der Entwickler der Software. Diese Vorlage
ist eine Hilfe, keine Rechtsberatung. Bitte von jemandem mit rechtlichem
Hintergrund prüfen lassen; bei kirchlichen Trägern gilt je nach Kirche ein
eigenes Datenschutzgesetz (evangelisch: DSG-EKD, katholisch: KDG).

## 1. Was der Server verarbeitet

| Was | Wozu | Wie lange |
|---|---|---|
| Name, Instrumente, Rechte eines Zugangs | Band und Planung | bis der Zugang entfernt wird |
| Antworten zu Terminen („kann ich?“), Einteilungen in Sets, Nachrichten | Planung | bis gelöscht |
| Wer wann auf die Bibliothek zugegriffen hat (Nutzungsstatistik je Person) | Betrieb | 31 Tage |
| Änderungsprotokoll (wer hat welchen Song geändert) | Nachvollziehbarkeit | die letzten Einträge, ohne feste Frist |
| IP-Adresse und Zeit abgewiesener Anfragen (Log) | Sicherheit | bis zum Neustart |
| Anfrage zum Beitritt: Name, Instrumente, Zeitpunkt der Bestätigung | Aufnahme | angenommen: wird der Zugang; abgelehnt: sofort gelöscht; unbeantwortet: nach 7 Tagen |
| Songs, Sets, Einstellungen | Zweck des Servers | bis gelöscht; Sicherungen nach Einstellung |

Der Server wertet nichts zu Werbezwecken aus und setzt keine Tracker.

## 2. Empfänger und Dienste, die Sie nennen müssen

Nennen Sie nur, was bei Ihnen tatsächlich eingeschaltet ist:

- **Hosting** (VPS-Anbieter, Home-Assistant-Rechner, Tunnel wie Cloudflare):
  Anbieter, Standort, Vertrag zur Auftragsverarbeitung (Art. 28 DSGVO).
- **Zertifikate** (Let's Encrypt über Caddy): sieht Ihre Domain.
- **ChurchTools** (nur mit eingetragenem Zugang): der Server ruft Termine,
  Dienste und Songs ab, ordnet Musiker einer Person dort zu und kann Songs in
  einen Ablaufplan eintragen. Nennen Sie die Instanz und wer dort verantwortlich ist.
- **KI im Ablaufplaner** (nur mit hinterlegtem Schlüssel, Anthropic PBC, USA):
  Fragen der Musiker gehen über Ihren Server dorthin; Übermittlung in ein
  Drittland.
- **Push-Mitteilungen** (nur mit Push an): Inhalte sind Ende-zu-Ende
  verschlüsselt, das Relay und Apple sehen aber die Kennung des Geräts und den
  Zeitpunkt.
- **Die App** (Chordwright, Beta unter beta.chordwright.app) sendet nichts an
  den Entwickler, siehe deren Datenschutzerklärung.

## 3. Rechtsgrundlage und Einwilligung

- Zugänge der Band: Durchführung der Mitgliedschaft bzw. berechtigtes
  Interesse, bei Vereinen und Gemeinden oft auch Einwilligung.
- Bei Angaben, aus denen eine religiöse Überzeugung hervorgehen kann (etwa
  „Mitglied der Lobpreisband der Gemeinde X“), gelten strengere Regeln
  (Art. 9 DSGVO, bei kirchlichen Trägern § 13 DSG-EKD bzw. das KDG). Holen
  Sie eine ausdrückliche Einwilligung ein; die Beitrittsseite
  (`/join`) tut das mit einem Pflichtkreuz und speichert den Zeitpunkt.
- Einwilligungen sind freiwillig und jederzeit widerrufbar. Niemand darf
  benachteiligt werden, der nicht mitmacht.

## 4. Rechte der Betroffenen

Auskunft, Berichtigung, Löschung, Einschränkung, Übertragbarkeit, Widerspruch,
Beschwerde bei der Aufsichtsbehörde. Praktisch heißt das für Sie als Leitung:

- **Löschen:** Zugang in der Verwaltung entfernen (`/admin` → Band →
  Entfernen). Seine Antworten bleiben als Datei im Ordner
  (`user/availability.<id>.json`) und müssen von Hand gelöscht werden; Einträge
  im Änderungsprotokoll tragen weiter den Namen.
- **Auskunft:** Name, Rollen und Antworten stehen in der Verwaltung bzw. im
  Ordner; die Nutzungsstatistik nur im Add-on.
- **Sicherungen** enthalten Songs und Einstellungen, keine Zugänge.

## 5. Urheberrecht

Liedtexte und Akkorde sind meist geschützt. Für Projektion, Druck und das
Speichern in Chordwright braucht die Gemeinde in der Regel eine Lizenz (zum
Beispiel CCLI oder VG Musikedition; Umfang beim Anbieter erfragen).
Eingescannte Noten dürfen nach § 53 Abs. 4 UrhG grundsätzlich nur mit
Einwilligung der Berechtigten vervielfältigt werden. Wer Songs ablegt, bestätigt
bei der Aufnahme, dass er das darf. Als Betreiber entfernen Sie Inhalte, sobald
Sie von einer Rechtsverletzung erfahren.

## 6. Technische und organisatorische Maßnahmen (Auszug)

- https zwischen App und Server; Zugänge sind lange Zufallszeichenfolgen,
  einzeln widerrufbar und auf Wunsch befristet.
- Der Token der Bibliothek wird nur in der Verwaltung angezeigt, nie im Log.
- Einladungen sind einmalig freizugeben; falsche Einladungscodes sperren für 30 Sekunden.
- Sicherungen liegen im Datenordner des Servers; schützen Sie ihn wie die Songs selbst.
- Empfehlung: Zugriff auf den VPS nur per SSH-Schlüssel, regelmäßige Updates
  über die Verwaltung.

## 7. Bausteine für Ihren Hinweistext

> **Verantwortlich:** [Name der Band/Gemeinde, Anschrift, Kontakt]
> **Zweck:** Planung und gemeinsame Pflege unseres Liedguts.
> **Daten:** Name, Instrumente, Verfügbarkeiten, Einteilungen, Nachrichten.
> **Empfänger:** Leitung und Mitglieder der Band; Hoster [Name, Standort] als
> Auftragsverarbeiter; [ChurchTools, KI, Push nur falls genutzt].
> **Speicherdauer:** bis zum Austritt aus der Band, danach löschen wir den Zugang.
> **Deine Rechte:** Auskunft, Berichtigung, Löschung, Widerspruch, Beschwerde bei
> [Aufsichtsbehörde]. Wende dich dazu an [Kontakt].
