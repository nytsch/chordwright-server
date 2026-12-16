#!/bin/sh
# Spielt ein Update auf dem VPS ein. Läuft als root, gestartet von systemd
# (chordwright-update.service), sobald der Server state/update-request.json
# anlegt. Der Server selbst hat keinen Docker-Zugriff; dieses Skript tut nur
# das Feste unten und nimmt aus der Anforderung allein die Versionsnummer.
set -u
DIR="$(cd "$(dirname "$0")/../.." && pwd)"
STATE="$DIR/state"
REQ="$STATE/update-request.json"
OUT="$STATE/update-status.json"
LOG="$STATE/update.log"
cd "$DIR" || exit 1

esc() { sed 's/\\/\\\\/g; s/"/\\"/g; s/\t/ /g' | awk 'BEGIN{ORS="\\n"} {print}'; }
now() { date +%s000; }
status() { # state version message
  tail=$(tail -n 20 "$LOG" 2>/dev/null | esc)
  printf '{"state":"%s","version":"%s","message":"%s","at":%s,"log":"%s"}\n' \
    "$1" "$2" "$3" "$(now)" "$tail" > "$OUT.tmp" && mv "$OUT.tmp" "$OUT"
}

version=$(sed -n 's/.*"version" *: *"\([0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\)".*/\1/p' "$REQ" | head -n1)
rm -f "$REQ"   # zuerst weg, sonst löst eine Fehlerschleife das Skript immer wieder aus
: > "$LOG"
if [ -z "$version" ]; then status failed "" "Anforderung ohne gültige Version"; exit 1; fi

status running "$version" "git pull"
{
  git fetch origin main && git merge --ff-only origin/main
} >> "$LOG" 2>&1 || { status failed "$version" "git pull nicht möglich (lokale Änderungen?)"; exit 1; }

have=$(sed -n 's/.*BUILD_VERSION: *"\([0-9.]*\)".*/\1/p' compose.yaml | head -n1)
if [ "$have" != "$version" ]; then
  echo "compose.yaml nennt $have, verlangt war $version" >> "$LOG"
  status failed "$version" "main trägt noch nicht die Version $version"; exit 1
fi

status running "$version" "docker compose up --build"
docker compose -f compose.vps.yaml up -d --build >> "$LOG" 2>&1 \
  || { status failed "$version" "Build fehlgeschlagen — der alte Server läuft weiter"; exit 1; }

sleep 8
if docker compose -f compose.vps.yaml ps --status running --services 2>/dev/null | grep -q chordwright-data; then
  status done "$version" "Läuft mit $version"
else
  docker compose -f compose.vps.yaml logs --tail 20 chordwright-data >> "$LOG" 2>&1
  status failed "$version" "Der Server startet nicht"; exit 1
fi
