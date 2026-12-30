#!/usr/bin/env bash
set -euo pipefail

usage() {
    cat <<'HELP'
Usage: bash install.sh [options]
  --bin-dir DIR       Install the release CLI in DIR (default: ~/.local/bin)
  --replace           Replace an existing binary, never a symlink
  --non-interactive   Preserve Hub access and skip telemetry unless requested
  --hf | --no-hf      Allow or block explicit private Hub transfers for this OS user
  --telemetry         Send one install report to Hugging Face to improve Agora
  --no-telemetry      Skip that report
  -h, --help          Show options

The report contains only Agora version, OS family and architecture. No user or
device ID, account, files, traces or activity history. Hugging Face sees the IP.
HELP
}

fail() { printf '%s\n' "$*" >&2; exit 1; }

ask() {
    local prompt=$1 default=$2 answer hint='[y/N]'
    if [[ $default == yes ]]; then hint='[Y/n]'; fi
    while true; do
        read -r -p "$prompt $hint " answer || fail 'Input closed. No further changes.'
        case ${answer:-$default} in
            [Yy]|[Yy][Ee][Ss]) return 0 ;;
            [Nn]|[Nn][Oo]) return 1 ;;
            *) echo 'Enter yes or no.' ;;
        esac
    done
}

report_allowed() {
    local value
    for value in "${DO_NOT_TRACK:-}" "${HF_HUB_DISABLE_TELEMETRY:-}" "${HF_HUB_OFFLINE:-}"; do
        case ${value//[[:space:]]/} in
            1|[Tt][Rr][Uu][Ee]|[Yy][Ee][Ss]|[Oo][Nn]) return 1 ;;
        esac
    done
}

report_agent() {
    local os arch
    case $(uname -s) in Darwin) os=darwin ;; Linux) os=linux ;; *) return 1 ;; esac
    case $(uname -m) in arm64|aarch64) arch=arm64 ;; x86_64) arch=x64 ;; *) arch=other ;; esac
    printf 'agora/%s; os/%s; arch/%s' "$1" "$os" "$arch"
}

telemetry() {
    local agent code
    if [[ $report == no ]] || ! report_allowed || ! agent=$(report_agent "$version"); then
        echo 'No install report sent.'
        return
    fi
    printf '\nOptional telemetry helps us improve Agora, not track users.\nOne report to Hugging Face: %s\n' "$agent"
    echo 'No personal details, user or device IDs, files, traces or activity history.'
    echo 'Hugging Face sees your source IP when it receives the request.'
    if [[ $report == ask ]] && ! ask 'Send this report once?' no; then
        echo 'No install report sent.'
        return
    fi
    if code=$(curl -q --silent --head --max-time 4 --user-agent "$agent" --output /dev/null \
        --write-out '%{http_code}' https://huggingface.co/api/telemetry/agora/install) && [[ $code == 2?? ]]; then
        echo 'Install report sent.'
    else
        echo 'Could not confirm delivery. No retry.'
    fi
}

configure_hub() {
    local enabled prompt status
    status=$("$binary" hf status)
    case $status in
        '{"enabled":true}') enabled=yes; prompt='Keep Hub transfers enabled?' ;;
        '{"enabled":false}') enabled=no; prompt='Enable Hub transfers?' ;;
        *) fail 'Cannot determine Hub access.' ;;
    esac
    printf '\nHugging Face integration covers private Bucket backups, recovery and reviewed trace uploads.\n'
    echo 'It applies to all your workspaces. No automatic sign-in or data transfer.'
    if [[ $hub == ask ]]; then
        if ask "$prompt" "$enabled"; then hub=yes; else hub=no; fi
    fi
    if [[ $hub == keep ]]; then hub=$enabled; fi
    if [[ $hub == yes ]]; then
        if [[ $enabled == no ]]; then "$binary" hf enable >/dev/null; fi
        echo 'Hub access: on. Sign in with hf auth login. Bucket backups also require age.'
    else
        if [[ $enabled == yes ]]; then "$binary" hf disable >/dev/null; fi
        echo 'Hub access: off.'
    fi
    echo 'Change with agora hf enable or agora hf disable.'
}

install_cli() {
    local dir=${HOME:?}/.local/bin replace=no interactive=yes target output tool node_version
    local hub=ask report=ask binary version
    while (($#)); do
        case $1 in
            -h|--help) usage; return ;;
            --bin-dir) [[ -n ${2:-} ]] || fail 'Expected --bin-dir DIR'; dir=$2; shift ;;
            --bin-dir=?*) dir=${1#*=} ;;
            --replace) replace=yes ;;
            --non-interactive) interactive=no ;;
            --hf) [[ $hub != no ]] || fail 'Conflicting Hub choices'; hub=yes ;;
            --no-hf) [[ $hub != yes ]] || fail 'Conflicting Hub choices'; hub=no ;;
            --telemetry) [[ $report != no ]] || fail 'Conflicting telemetry choices'; report=yes ;;
            --no-telemetry) [[ $report != yes ]] || fail 'Conflicting telemetry choices'; report=no ;;
            *) fail "Unknown option: $1. See bash install.sh --help." ;;
        esac
        shift
    done
    [[ -z ${AGORA_TOKEN+x}${AGORA_LAUNCHED+x} ]] || fail 'Use an owner shell to install Agora.'
    if [[ $interactive == no ]]; then
        if [[ $hub == ask ]]; then hub=keep; fi
        if [[ $report == ask ]]; then report=no; fi
    elif [[ ! -t 0 ]]; then
        fail 'Use a terminal or pass --non-interactive.'
    fi
    if [[ $dir != /* ]]; then dir=$PWD/$dir; fi
    binary=$dir/agora
    [[ ! -L $binary && ( ! -e $binary || -f $binary ) ]] || fail "Refusing to replace $binary. Choose a different --bin-dir."
    [[ ! -e $binary || $replace == yes ]] || fail 'Already installed. Back up your workspace before upgrading with --replace.'
    for tool in cargo node npm; do
        command -v "$tool" >/dev/null || fail "Missing $tool. Install stable Rust and Node.js 22.12+ with npm."
    done
    node_version=$(node --version)
    if [[ ! $node_version =~ ^v([0-9]+)\.([0-9]+)\. ]] ||
        (( BASH_REMATCH[1] < 22 || (BASH_REMATCH[1] == 22 && BASH_REMATCH[2] < 12) )); then
        fail 'The dashboard build requires Node.js 22.12 or newer.'
    fi
    cd -- "$(dirname -- "${BASH_SOURCE[0]}")"
    printf 'Building Agora from %s for %s\n' "$PWD" "$binary"
    npm --prefix web ci --no-fund --no-audit </dev/null
    npm --prefix web run build </dev/null
    target=${CARGO_TARGET_DIR:-target}
    cargo build --locked --release --bin agora --target-dir "$target" </dev/null
    if [[ -n ${CARGO_BUILD_TARGET:-} ]]; then target=$target/$CARGO_BUILD_TARGET; fi
    mkdir -p "$dir"
    stage=$(mktemp -d "$dir/.agora-XXXXXXXX")
    trap 'rm -rf "$stage"' EXIT
    install -m 755 "$target/release/agora" "$stage/agora"
    output=$("$stage/agora" --version)
    [[ $output =~ ^agora\ ([0-9]+\.[0-9]+\.[0-9]+(-[a-zA-Z0-9.-]+)?)$ ]] || fail 'Unexpected Agora version.'
    version=${BASH_REMATCH[1]}
    if [[ $replace == yes ]]; then mv -f "$stage/agora" "$binary"; else ln "$stage/agora" "$binary"; fi
    printf 'Installed Agora %s. No service was started.\n' "$version"
    configure_hub
    telemetry
    case :$PATH: in *:"$dir":*) ;; *) printf 'Add %s to PATH.\n' "$dir" ;; esac
    echo 'Run agora serve, then agora open in another terminal.'
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then install_cli "$@"; fi
