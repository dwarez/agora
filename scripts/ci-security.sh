#!/usr/bin/env bash
set -euo pipefail

tools=$(mktemp -d)
trap 'rm -rf "$tools"' EXIT

fetch() {
    curl --fail --silent --show-error --location --retry 2 --proto '=https' "$1" -o "$tools/tool.tar.gz"
    echo "$2  $tools/tool.tar.gz" | sha256sum --check
    tar -xzf "$tools/tool.tar.gz" -C "$tools" --no-same-owner "$3"
}

fetch https://github.com/rhysd/actionlint/releases/download/v1.7.12/actionlint_1.7.12_linux_amd64.tar.gz \
    8aca8db96f1b94770f1b0d72b6dddcb1ebb8123cb3712530b08cc387b349a3d8 actionlint
"$tools/actionlint"
shellcheck -x install.sh scripts/*.sh macos/*.sh tests/installer.sh

fetch https://github.com/gitleaks/gitleaks/releases/download/v8.30.1/gitleaks_8.30.1_linux_x64.tar.gz \
    551f6fc83ea457d62a0d98237cbad105af8d557003051f41f3e7ca7b3f2470eb gitleaks
"$tools/gitleaks" git --redact --no-banner --log-opts='--all' .

fetch https://github.com/EmbarkStudios/cargo-deny/releases/download/0.22.3/cargo-deny-0.22.3-x86_64-unknown-linux-musl.tar.gz \
    f035cdae94653ba549241b4ef9e442b35649e9f7f5c1ee462381571763a9ff8c cargo-deny-0.22.3-x86_64-unknown-linux-musl/cargo-deny
"$tools/cargo-deny-0.22.3-x86_64-unknown-linux-musl/cargo-deny" --locked check advisories --warn unmaintained
npm --prefix web audit --audit-level=high
