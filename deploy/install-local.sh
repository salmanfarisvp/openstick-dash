#!/bin/sh
# Install or update openstick-dash on this stick. Run as root from the folder that holds
# the binary and the deploy files (a release tarball, or what deploy/install.sh copies over):
#
#   sudo sh install-local.sh
set -eu
cd "$(dirname "$0")"
[ "$(id -u)" = 0 ] || { echo "Run it with sudo." >&2; exit 1; }
[ "$(uname -m)" = aarch64 ] || { echo "This build is for arm64 (aarch64) sticks." >&2; exit 1; }

id openstick-dash >/dev/null 2>&1 ||
    useradd --system --home-dir /var/lib/openstick-dash --shell /usr/sbin/nologin openstick-dash

install -m 0755 openstick-dash /usr/local/bin/openstick-dash.new
mv /usr/local/bin/openstick-dash.new /usr/local/bin/openstick-dash
install -m 0644 openstick-dash.service /etc/systemd/system/openstick-dash.service
install -m 0644 openstick-dash-storage.service /etc/systemd/system/openstick-dash-storage.service
[ -f /etc/default/openstick-dash ] || install -m 0644 openstick-dash.default /etc/default/openstick-dash
install -m 0644 openstick-dash.pam /etc/pam.d/openstick-dash
install -m 0644 50-openstick-dash.rules /etc/polkit-1/rules.d/50-openstick-dash.rules
install -m 0644 90-openstick-dash-storage.rules /etc/udev/rules.d/90-openstick-dash-storage.rules
install -d -m 0755 /srv/storage

systemctl daemon-reload
udevadm control --reload 2>/dev/null || true
systemctl enable openstick-dash.service openstick-dash-storage.service >/dev/null 2>&1
systemctl restart openstick-dash.service
sleep 2
if systemctl is-active --quiet openstick-dash.service; then
    echo "openstick-dash is running: https://$(hostname -I 2>/dev/null | awk '{print $1}')/"
else
    echo "openstick-dash didn't start; see: journalctl -u openstick-dash -n 50" >&2
    exit 1
fi
