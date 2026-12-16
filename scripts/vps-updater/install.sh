#!/bin/sh
# Einmal auf dem VPS als root:  sh scripts/vps-updater/install.sh
# Richtet den Updater ein (systemd-Pfad-Einheit) und meldet ihn dem Server.
# Rückgängig: systemctl disable --now chordwright-update.path; rm state/updater.json
set -eu
DIR="$(cd "$(dirname "$0")/../.." && pwd)"
chmod 755 "$DIR/scripts/vps-updater/update.sh"
mkdir -p "$DIR/state"
cat > /etc/systemd/system/chordwright-update.service <<UNIT
[Unit]
Description=Chordwright-Server aktualisieren

[Service]
Type=oneshot
ExecStart=$DIR/scripts/vps-updater/update.sh
UNIT
cat > /etc/systemd/system/chordwright-update.path <<UNIT
[Unit]
Description=Wartet auf eine Update-Anforderung des Chordwright-Servers

[Path]
PathExists=$DIR/state/update-request.json

[Install]
WantedBy=multi-user.target
UNIT
systemctl daemon-reload
systemctl enable --now chordwright-update.path
printf '{"installed":true,"at":%s000}\n' "$(date +%s)" > "$DIR/state/updater.json"
echo "Updater eingerichtet. Die Verwaltungsseite zeigt jetzt „Update einspielen“."
