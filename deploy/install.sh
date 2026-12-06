#!/bin/sh
# Install or update openstick-dash on a stick from this computer, over SSH:
#
#   sh deploy/install.sh [user@host]
#
# Copies the build and the deploy files, then runs install-local.sh with sudo on the
# stick. Asks for the sudo password there (or set OSD_SUDO_PASS).
set -eu
cd "$(dirname "$0")/.."
HOST=${1:-user@192.168.68.62}
TMP=/tmp/openstick-dash-install
[ -f target/aarch64/openstick-dash ] || { echo "Build first: ./build.sh" >&2; exit 1; }
ssh "$HOST" "rm -rf $TMP && mkdir -p $TMP"
scp -q target/aarch64/openstick-dash deploy/install-local.sh deploy/openstick-dash.service \
    deploy/openstick-dash-storage.service deploy/openstick-dash.default deploy/openstick-dash.pam \
    deploy/50-openstick-dash.rules deploy/90-openstick-dash-storage.rules "$HOST:$TMP/"
if [ -n "${OSD_SUDO_PASS:-}" ]; then
    printf '%s\n' "$OSD_SUDO_PASS" | ssh "$HOST" "sudo -S -p '' sh $TMP/install-local.sh; rm -rf $TMP"
else
    ssh -t "$HOST" "sudo sh $TMP/install-local.sh; rm -rf $TMP"
fi
