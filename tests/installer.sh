#!/usr/bin/env bash
set -euo pipefail

source ./install.sh
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
home="$work/isolated home"
mkdir "$home"
export CARGO_HOME=${CARGO_HOME:-$HOME/.cargo} RUSTUP_HOME=${RUSTUP_HOME:-$HOME/.rustup}
export npm_config_cache=${npm_config_cache:-$HOME/.npm} HOME="$home" XDG_CONFIG_HOME="$home/config"
export DO_NOT_TRACK=1

agent=$(report_agent 1.2.3)
[[ $agent =~ ^agora/1\.2\.3\;\ os/(darwin|linux)\;\ arch/(arm64|x64|other)$ ]]
if report_allowed; then fail 'Ignored Do Not Track'; fi
if DO_NOT_TRACK=0 HF_HUB_DISABLE_TELEMETRY=true report_allowed; then fail 'Ignored Hub opt-out'; fi
if DO_NOT_TRACK=0 HF_HUB_OFFLINE=YES report_allowed; then fail 'Ignored offline mode'; fi
DO_NOT_TRACK=0 HF_HUB_OFFLINE=0 HF_HUB_DISABLE_TELEMETRY=0 report_allowed

bash install.sh --non-interactive
binary=$home/.local/bin/agora
trace=$work/review.jsonl
printf '%s\n' '{"type":"session","id":"demo","harness":"agora"}' \
    '{"type":"message","message":{"role":"user","content":"test"}}' >"$trace"
digest=$(shasum -a 256 "$trace" | cut -d' ' -f1)

reject() {
    local expected=$1 message
    shift
    if message=$("$@" 2>&1); then fail "Unexpected success: $*"; fi
    [[ $message == *"$expected"* ]] || fail "Unexpected error: $message"
}

check_gate() {
    local expected='Hub access is off'
    if [[ $1 == true ]]; then expected='Cannot run hf'; fi
    [[ $("$binary" hf status) == "{\"enabled\":$1}" ]]
    PATH='' reject "$expected" "$binary" archive backup user/backups --recipient age1test
    PATH='' reject "$expected" "$binary" archive recover user/backups "$digest" "$home/restore" --identity "$home/key"
    PATH='' reject "$expected" "$binary" archive upload-trace "$trace" user/dataset --reviewed-sha256 "$digest"
}

check_gate false
AGORA_TOKEN=scoped reject 'owner shell' "$binary" hf enable
check_gate false
"$binary" hf enable
check_gate true
reject --replace bash install.sh --non-interactive
reject 'Conflicting Hub choices' bash install.sh --hf --no-hf
reject 'Conflicting telemetry choices' bash install.sh --telemetry --no-telemetry
"$binary" hf disable
check_gate false
ln -s "$work/unrelated" "$work/agora"
reject 'Refusing to replace' bash install.sh --bin-dir "$work" --replace --non-interactive
[[ -L $work/agora && ! -e $work/unrelated ]]
echo 'passed: source install, overwrite protection, opt-in and revocation, telemetry payload and opt-outs'
