# Hinweise für KI-Assistenten

## Release: Version heben, mergen — den Rest macht die CI

Home Assistant bietet das Add-on-Update an, sobald `version:` in
`chordwright-data/config.yaml` auf `main` steigt, und das Image lädt das
Programm aus dem GitHub-Release dieser Version. Deshalb hebt diese Version
niemand von Hand, sondern `.github/workflows/auto-release.yml`, nachdem das
Release fertig ist. Ein Tag von Hand ist nicht nötig.

1. Auf dem Feature-Branch die Version gleich erhöhen in `Cargo.toml`
   (danach `cargo build`, damit `Cargo.lock` mitzieht), `package.json`,
   `compose.yaml` (`BUILD_VERSION`), dazu einen Abschnitt `## X.Y.Z` in
   `chordwright-data/CHANGELOG.md`. **`chordwright-data/config.yaml` nicht
   anfassen** — `test.yml` lässt einen PR durchfallen, der dort die Version
   ändert.
2. PR mergen (Squash oder normal).
3. `auto-release.yml` setzt auf main den Tag `vX.Y.Z`, baut das Release
   (`release.yml`: Programmdateien, Release-Seite, Image-Probe) und hebt erst
   dann `config.yaml` mit einem eigenen Commit von `github-actions[bot]`.
   Bricht es ab: im Actions-Tab „auto-release“ → „Run workflow“ auf main.
