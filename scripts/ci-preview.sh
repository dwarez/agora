#!/usr/bin/env bash
set -euo pipefail

case "$(uname -sm)" in
    'Darwin arm64')
        target=macos-arm64
        scanner=darwin_arm64
        digest=b40ab0ae55c505963e365f271a8d3846efbc170aa17f2607f13df610a9aeb6a5
        chrome='/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'
        notices=48467e68b5187e3b4ea5417143bfe9f402f886772a155ec27c783ffdd42dff84
        ;;
    'Linux x86_64')
        target=linux-x86_64
        scanner=linux_x64
        digest=551f6fc83ea457d62a0d98237cbad105af8d557003051f41f3e7ca7b3f2470eb
        chrome=$(command -v google-chrome)
        notices=638511b4dac1e6587f993219c41dfeb3efbf81a02acf9c1255837999fd9c985a
        ;;
    *) echo 'Unsupported preview runner' >&2; exit 1 ;;
esac

preview="$RUNNER_TEMP/preview"
extracted="$RUNNER_TEMP/extracted"
rebuild="$RUNNER_TEMP/rebuild"
mkdir "$preview" "$extracted" "$rebuild"
node scripts/preview.mjs "$preview"
archive="agora-$target.tar.gz"
(cd "$preview" && shasum -a 256 -c SHA256SUMS && tar -xzf "$archive" -C "$extracted")
grep -Fx "Source: $GITHUB_SHA" "$extracted/BUILD.txt"
(
    cd "$extracted"
    printf '%s  %s\n' \
        "$notices" THIRD-PARTY-NOTICES.txt \
        cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30 LICENSE \
        90567e2718bf7fd65a71a3a43c5596488e80e5f51ed02bfea6fec54458b5f3d1 COPYRIGHT-library.html |
        shasum -a 256 -c - || { echo 'Review changed license texts and attributions. See CONTRIBUTING.md#redistribution.' >&2; exit 1; }
)
node scripts/check-docs.mjs "$extracted"
binary="$extracted/agora"
tools=$(mktemp -d)
trap 'rm -rf "$tools"' EXIT
curl -fsSL --retry 2 --proto '=https' "https://github.com/gitleaks/gitleaks/releases/download/v8.30.1/gitleaks_8.30.1_${scanner}.tar.gz" -o "$tools/scanner.tar.gz"
echo "$digest  $tools/scanner.tar.gz" | shasum -a 256 -c -
tar -xzf "$tools/scanner.tar.gz" -C "$tools" gitleaks
"$tools/gitleaks" dir --redact --no-banner "$extracted"
scan_binary() {
    strings -a "$1" | "$tools/gitleaks" stdin --redact --no-banner
}
scan_binary "$binary"
if [[ $target == macos-arm64 ]]; then
    codesign --verify --strict -R='identifier "local.agora.menu"' "$extracted/macos/Agora.app"
    scan_binary "$extracted/macos/Agora.app/Contents/MacOS/Agora"
    test -x "$extracted/macos/install.sh"
    node tests/standalone.mjs "$binary"
else
    sudo unshare --net bash -ec 'ip link set lo up; exec runuser -u "$1" -- "$2" tests/standalone.mjs "$3"' _ "$(id -un)" "$(command -v node)" "$binary"
fi
node web/install.e2e.mjs "$preview" "$chrome"
node tests/memory.mjs "$binary"
node tests/field.mjs "$binary"
node tests/endurance.mjs "$binary"
node tests/notifications.mjs "$binary"
node web/dashboard.e2e.mjs "$binary" "$chrome"
node web/memory.e2e.mjs "$binary" "$chrome"
node scripts/preview.mjs "$rebuild"
cmp "$preview/$archive" "$rebuild/$archive"
cmp "$preview/SHA256SUMS" "$rebuild/SHA256SUMS"
