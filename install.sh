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

welcome() {
    if [[ -t 1 && ${TERM:-dumb} != dumb && -z ${NO_COLOR:-} ]]; then
        green=$'\e[38;2;112;204;138m'
        blue=$'\e[38;2;128;191;240m'
        bold=$'\e[1m'
        reset=$'\e[0m'
    fi
    printf '\n%s     ▄█▄     %s\n' "$green" "$reset"
    printf '%s  ▄███████▄  %s  %sAgora%s   /   Install from source\n' "$green" "$reset" "$bold" "$reset"
    printf "%s   █ █ █ █   %s  Welcome! Let’s get your workspace ready.\n" "$green" "$reset"
    printf '%s  ▀▀▀▀▀▀▀▀▀  %s\n' "$green" "$reset"
    printf '\n  %s01   Build%s\n' "$bold" "$reset"
    printf '  Install to %s\n\n' "$binary"
}

build_step() {
    local label=$1
    shift
    if [[ -t 1 && ${TERM:-dumb} != dumb ]]; then
        printf '  %s...%s  %s' "$blue" "$reset" "$label"
        if ! "$@" </dev/null >"$stage/build.log" 2>&1; then
            printf '\r  Failed: %s\n' "$label" >&2
            cat "$stage/build.log" >&2
            exit 1
        fi
        printf '\r  %s ✓ %s  %s\n' "$green" "$reset" "$label"
    else
        printf '  %s\n' "$label"
        "$@" </dev/null
    fi
}

ask() {
    local prompt=$1 default=$2 answer hint='[y/N]'
    if [[ $default == yes ]]; then hint='[Y/n]'; fi
    while true; do
        read -r -p "  ${blue}> ${prompt}${reset} ${hint} " answer || fail 'Input closed. No further changes.'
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
        printf '\n  No install report sent.\n'
        return
    fi
    printf '\n  %s03   Help improve Agora%s   /   Optional telemetry\n' "$bold" "$reset"
    printf '  Knowing which platforms people use helps us decide what to test.\n'
    printf '  One report to Hugging Face, with just these three fields:\n\n'
    printf '    %s%s%s\n\n' "$bold" "$agent" "$reset"
    echo '  No tracking, user or device IDs, accounts, files, traces or history.'
    echo '  Hugging Face sees your source IP when it receives the request.'
    printf '\n'
    if [[ $report == ask ]] && ! ask 'Send this report once?' no; then
        echo '  No install report sent.'
        return
    fi
    if code=$(curl -q --silent --head --max-time 4 --user-agent "$agent" --output /dev/null \
        --write-out '%{http_code}' https://huggingface.co/api/telemetry/agora/install) && [[ $code == 2?? ]]; then
        echo '  Thanks! Your install report was sent.'
    else
        echo "  We couldn’t confirm delivery. We won’t retry."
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
    printf '\n  %s02   Hugging Face%s   /   Optional\n' "$bold" "$reset"
    echo '  You can back up and restore your workspace with a private Bucket'
    echo '  or share reviewed traces with a private dataset.'
    printf '\n'
    echo '  This choice applies to all your workspaces. You decide when to'
    echo '  sign in and what to transfer. Nothing uploads automatically.'
    printf '\n'
    if [[ $hub == ask ]]; then
        if ask "$prompt" "$enabled"; then hub=yes; else hub=no; fi
    fi
    if [[ $hub == keep ]]; then hub=$enabled; fi
    if [[ $hub == yes ]]; then
        if [[ $enabled == no ]]; then "$binary" hf enable >/dev/null; fi
        echo "  Hub access: on. Sign in with hf auth login when you’re ready."
        echo "  For encrypted backups, you’ll also need age."
    else
        if [[ $enabled == yes ]]; then "$binary" hf disable >/dev/null; fi
        echo '  Hub access: off. You can turn it on later with agora hf enable.'
    fi
}

install_cli() {
    local dir=${HOME:?}/.local/bin replace=no interactive=yes target output tool node_version
    local hub=ask report=ask binary version bold='' blue='' green='' reset=''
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
    welcome
    mkdir -p "$dir"
    stage=$(mktemp -d "$dir/.agora-XXXXXXXX")
    trap 'rm -rf "$stage"' EXIT
    build_step 'Install dashboard dependencies' npm --prefix web ci --no-fund --no-audit
    build_step 'Build the dashboard' npm --prefix web run build
    target=${CARGO_TARGET_DIR:-target}
    build_step 'Compile the CLI and service' cargo build --locked --release --bin agora --target-dir "$target"
    if [[ -n ${CARGO_BUILD_TARGET:-} ]]; then target=$target/$CARGO_BUILD_TARGET; fi
    install -m 755 "$target/release/agora" "$stage/agora"
    output=$("$stage/agora" --version)
    [[ $output =~ ^agora\ ([0-9]+\.[0-9]+\.[0-9]+(-[a-zA-Z0-9.-]+)?)$ ]] || fail 'Unexpected Agora version.'
    version=${BASH_REMATCH[1]}
    if [[ $replace == yes ]]; then mv -f "$stage/agora" "$binary"; else ln "$stage/agora" "$binary"; fi
    printf '  %s ✓ %s  Installed Agora %s\n' "$green" "$reset" "$version"
    configure_hub
    telemetry
    printf "\n  %s%sYou’re all set.%s  Start Agora when you’re ready.\n" "$green" "$bold" "$reset"
    case :$PATH: in *:"$dir":*) ;; *) printf '  First, add %s to your PATH.\n' "$dir" ;; esac
    printf '\n  %sagora serve%s   Start the local service in this terminal.\n' "$blue" "$reset"
    printf '  %sagora open%s    Open the dashboard from a second terminal.\n\n' "$blue" "$reset"
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then install_cli "$@"; fi
