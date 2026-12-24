#!/usr/bin/env bash
# Run only inside a network-isolated test container or GitHub-hosted Linux VM.
# Exercise the dpkg-installed release executable, including its real data paths.
set -euo pipefail
[[ $(uname -s) == Linux && -x /usr/bin/uaw ]]
dpkg-query -S /usr/bin/uaw
if [[ ${RUNNER_ENVIRONMENT:-} != github-hosted ]]; then
  # Docker Desktop also exposes dormant tunnel interfaces in --network none.
  if [[ ! -f /.dockerenv ]] || ! node -e 'process.exit(Object.values(require("os").networkInterfaces()).flat().every(i => i.internal) ? 0 : 1)'; then
    echo "Requires a fresh offline Docker container or a GitHub-hosted runner." >&2
    exit 1
  fi
fi
[[ ! -e /tmp/.X11-unix/X99 ]]
export UAW_BIN=/usr/bin/uaw UAW_INSTALLED=isolated UAW_XVFB_SHORTCUTS=1
export WEBKIT_DISABLE_COMPOSITING_MODE=1 WEBKIT_DISABLE_DMABUF_RENDERER=1
bash scripts/run-e2e.sh

if [[ ${RUNNER_ENVIRONMENT:-} != github-hosted ]]; then
  echo "UNVERIFIED actual recurring wake. No user manager in offline container."
  exit 0
fi

# Repeat the quit-and-continue case under a real user timer. Only the hosted
# image's user manager gets the installed registration. Direct its default
# app-data path to a private new tree and fail on any existing profile/job.
systemctl --user show --property=Version --value
job=io.n8n.uaw.v1.wake
profile=$HOME/.local/share/io.n8n.uaw
node scripts/release/linux-home.mjs
unset XDG_DATA_HOME XDG_CONFIG_HOME
[[ ! -e "$profile" && ! -L "$profile" ]]
for suffix in service timer; do
  unit=$HOME/.config/systemd/user/$job.$suffix
  [[ ! -e "$unit" && ! -L "$unit" ]]
  fragment=$(systemctl --user show "$job.$suffix" --property=FragmentPath --value)
  [[ -z "$fragment" ]]
done
mkdir -p "$HOME/.local/share"
session=$(mktemp -d /tmp/uaw-e2e-automations-hosted-XXXXXXXX)
export UAW_INSTALLED=systemd UAW_RUNNER_DATA="$session/data"
mkdir -p "$UAW_RUNNER_DATA/io.n8n.uaw"
ln -sT "$UAW_RUNNER_DATA/io.n8n.uaw" "$profile"
cleanup() {
  if [[ $(readlink "$profile") == "$UAW_RUNNER_DATA/io.n8n.uaw" ]]; then
    /usr/bin/uaw --remove-scheduler
    unlink "$profile"
    rm -rf -- "$session"
  fi
}
trap cleanup EXIT
bash scripts/run-e2e.sh --spec e2e/specs/automations.e2e.ts --mochaOpts.grep 'runs a selected-source' | tee "$session/timer.log"
grep -Fq 'Observed one completed scheduled occurrence after Quit via systemd.' "$session/timer.log"
for suffix in service timer; do
  [[ ! -e "$HOME/.config/systemd/user/$job.$suffix" ]]
  if systemctl --user is-active --quiet "$job.$suffix"; then
    echo "UAW left $job.$suffix active." >&2
    exit 1
  fi
done
