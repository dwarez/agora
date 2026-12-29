#!/usr/bin/env bash
set -euo pipefail

case "$(uname -sm)" in
    'Darwin arm64')
        target=macos-arm64
        chrome='/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'
        notices=410807b98d5176b22e20f4787d71eaf2c570dff77638369cba39094f46800829
        ;;
    'Linux x86_64')
        target=linux-x86_64
        chrome=$(command -v google-chrome)
        notices=eee9fb71f438ef99f0a607174bddadb315bf559f589c4d82f11c5f476b27ecdb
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
for path in SECURITY.md docs/START.md; do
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
