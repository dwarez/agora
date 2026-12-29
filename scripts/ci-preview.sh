#!/usr/bin/env bash
set -euo pipefail

case "$(uname -sm)" in
    'Darwin arm64') target=macos-arm64; chrome='/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' ;;
    'Linux x86_64') target=linux-x86_64; chrome=$(command -v google-chrome) ;;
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
for path in THIRD-PARTY-NOTICES.txt LICENSE COPYRIGHT-library.html SECURITY.md docs/START.md; do
    test -s "$extracted/$path"
done
binary="$extracted/agora"
if [[ $target == macos-arm64 ]]; then
    codesign --verify --strict -R='identifier "local.agora.menu"' "$extracted/macos/Agora.app"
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
