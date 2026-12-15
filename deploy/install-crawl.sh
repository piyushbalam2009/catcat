#!/bin/sh
set -eu
cd "$(dirname "$0")"
test -x /usr/local/bin/catcat || { echo "Install /usr/local/bin/catcat first"; exit 1; }
command -v redis-cli >/dev/null || { echo "Install redis-tools first"; exit 1; }
install -d /etc/catcat /usr/local/lib/catcat
install -m 0644 crawl.py /usr/local/lib/catcat/crawl.py
if [ ! -e /etc/catcat/seeds.txt ]; then
    install -m 0644 seeds.txt /etc/catcat/seeds.txt
fi
install -m 0644 catcat-crawl.service catcat-crawl.timer /etc/systemd/system/
systemctl daemon-reload
systemctl enable --now catcat-crawl.timer
systemctl start --no-block catcat-crawl.service
systemctl list-timers catcat-crawl.timer
