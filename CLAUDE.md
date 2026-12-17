# Hinweise für KI-Assistenten

## Release: Version im PR, Tag und Release macht die Automatik

`auto-release.yml` läuft nach jedem Push auf `main`. Nennt `Cargo.toml` eine
Version ohne Tag, legt der Workflow den Tag `vX.Y.Z` auf genau diesen Commit,
baut das Release (`release.yml`) und hebt **erst danach** `version:` in
`chordwright-data/config.yaml` auf `main`, mit einem eigenen kleinen Commit.
Home Assistant bietet das Add-on-Update deshalb erst an, wenn die
Programmdateien am Release hängen, die das Image lädt.

Im PR also:

1. Die Version erhöhen in `Cargo.toml` (danach `cargo build`, damit
   `Cargo.lock` mitzieht), `package.json` und `compose.yaml`
   (`BUILD_VERSION`), dazu ein Abschnitt in `chordwright-data/CHANGELOG.md`.
2. `chordwright-data/config.yaml` **nicht** anfassen: `test.yml` lehnt einen
   Versionssprung dort im PR ab.
3. Keinen Tag von Hand setzen. Ein Tag, dessen `config.yaml` die Version noch
   nicht nennt, lässt `release.yml` abbrechen.
4. Mergen, sobald die CI grün ist (normaler Merge oder Squash). Danach den
   Lauf `auto-release` beobachten; bricht er ab, startet „Run workflow“ auf
   `main` ihn neu.
