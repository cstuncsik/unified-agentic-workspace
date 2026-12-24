#!/usr/bin/env bash
# Run in a disposable offline Debian container. See docs/v1/ACCESSIBILITY_1_0.md.
set -euo pipefail
[[ -f /.dockerenv && -x /usr/bin/uaw ]]
# Docker Desktop can expose inactive tunnel interfaces even with --network none.
for flags in /sys/class/net/*/flags; do
  (( ($(cat "$flags") & 9) != 1 )) || exit 1
done
dpkg-query -W uaw orca at-spi2-core libwebkit2gtk-4.1-0 speech-dispatcher
home=$(mktemp -d)
chown nobody:nogroup "$home"
cd "$home"

# An empty environment and a fresh session avoid the builder's home and bus.
# Orca debug output can include text typed into the app. Use only synthetic data.
runuser -u nobody -- env -i \
  HOME="$home" LANG=C.UTF-8 PATH=/usr/bin:/bin \
  XDG_DATA_HOME="$home/data" XDG_CONFIG_HOME="$home/config" \
  XDG_CACHE_HOME="$home/cache" XDG_RUNTIME_DIR="$home" \
  NO_AT_BRIDGE=0 GTK_MODULES=atk-bridge \
  WEBKIT_DISABLE_COMPOSITING_MODE=1 WEBKIT_DISABLE_DMABUF_RENDERER=1 \
  timeout -k 3 110 xvfb-run -a -s '-screen 0 1280x1024x24' dbus-run-session -- bash -eu <<'SESSION'
mkdir -p "$XDG_CONFIG_HOME/speech-dispatcher"
printf 'AddModule "dummy" "sd_dummy" ""\nDefaultModule dummy\nAudioOutputMethod "alsa"\nAudioALSADevice "null"\n' > "$XDG_CONFIG_HOME/speech-dispatcher/speechd.conf"
gsettings set org.gnome.desktop.interface toolkit-accessibility true
orca --debug-file "$HOME/reader.log" >orca.log 2>&1 &
reader=$!
sleep 2
kill -0 "$reader"
/usr/bin/uaw >app.log 2>&1 &
app=$!
cleanup() {
  kill "$app" "$reader" 2>/dev/null || true
  wait "$app" "$reader" || true
  grep -m 1 -E "CRITICAL|ERROR" orca.log || true
}
trap cleanup EXIT
python3 -u /probe/installed.py
cleanup
trap - EXIT
python3 -u /probe/installed.py --speech
SESSION
