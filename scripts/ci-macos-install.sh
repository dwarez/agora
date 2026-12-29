#!/usr/bin/env bash
set -euo pipefail

[[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_ENVIRONMENT:-} == github-hosted && ${RUNNER_OS:-} == macOS ]]
cd "$RUNNER_TEMP/extracted"
domain="gui/$(id -u)"
server=local.agora.service
menu=local.agora.menu
for path in .agora .local/bin/agora Applications/Agora.app Library/LaunchAgents/local.agora.{service,menu}.plist; do
    [[ ! -e "$HOME/$path" ]] || { echo "Expected a fresh runner: $path exists" >&2; exit 1; }
done
for label in "$server" "$menu"; do
    if launchctl print "$domain/$label" >/dev/null 2>&1; then exit 1; fi
done

mkdir -p "$HOME/.local/bin"
cp -n ./agora "$HOME/.local/bin/agora"
trap 'bash macos/install.sh --uninstall' EXIT
bash macos/install.sh
curl --fail --silent --show-error --retry 5 --retry-connrefused --retry-delay 1 http://127.0.0.1:4747/health
"$HOME/.local/bin/agora" open
"$HOME/.local/bin/agora" create-thread 'Login trial' >/dev/null
launchctl print "$domain/$menu" | grep -F 'pid ='
launchctl kickstart -k "$domain/$server"
curl --fail --silent --show-error --retry 5 --retry-connrefused --retry-delay 1 http://127.0.0.1:4747/health
bash macos/install.sh --uninstall
trap - EXIT
[[ -f "$HOME/.agora/agora.db" && ! -e "$HOME/Applications/Agora.app" ]]
for label in "$server" "$menu"; do
    [[ ! -e "$HOME/Library/LaunchAgents/$label.plist" ]]
    if launchctl print "$domain/$label" >/dev/null 2>&1; then exit 1; fi
done
"$HOME/.local/bin/agora" archive snapshot "$RUNNER_TEMP/after-uninstall"
"$HOME/.local/bin/agora" archive verify "$RUNNER_TEMP/after-uninstall" | jq -e '.threads == 1 and .ok'
