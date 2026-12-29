#!/bin/bash
set -euo pipefail
umask 077

cd "$(dirname "$0")/.."
cli="$HOME/.local/bin/agora"
app="$HOME/Applications/Agora.app"
agents="$HOME/Library/LaunchAgents"
domain="gui/$(id -u)"
server=local.agora.service
menu=local.agora.menu

unload() {
    if launchctl print "$domain/$1" >/dev/null 2>&1; then
        launchctl bootout "$domain/$1"
    fi
}

if [[ -e "$app" ]] && [[ $(plutil -extract CFBundleIdentifier raw "$app/Contents/Info.plist") != "$menu" ]]; then
    echo "Refusing to replace an unrelated $app" >&2
    exit 1
fi

if [[ ${1:-} == --uninstall ]]; then
    unload "$menu"
    unload "$server"
    rm -f "$agents/$menu.plist" "$agents/$server.plist"
    rm -rf "$app"
    echo 'Removed the menu and login jobs. The CLI and workspace are unchanged.'
    exit 0
fi
if [[ $# != 0 || ! -x "$cli" ]]; then
    echo 'Install the Agora executable at ~/.local/bin/agora, then run bash macos/install.sh [--uninstall].' >&2
    exit 1
fi
launchctl print "$domain" >/dev/null
mkdir -p "$HOME/Applications" "$agents" "$HOME/Library/Logs"
stage=$(mktemp -d "$HOME/Applications/.agora-install.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
contents="$stage/Agora.app/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources"
xcrun swiftc -target "$(uname -m)-apple-macosx14.0" -parse-as-library -O macos/*.swift -o "$contents/MacOS/Agora"
cp web/public/agora.svg "$contents/Resources/agora.svg"
info="$contents/Info.plist"
plutil -create xml1 "$info"
plutil -insert CFBundleIdentifier -string "$menu" "$info"
plutil -insert CFBundleName -string Agora "$info"
plutil -insert CFBundleExecutable -string Agora "$info"
plutil -insert CFBundlePackageType -string APPL "$info"
plutil -insert CFBundleVersion -string 1 "$info"
plutil -insert LSUIElement -bool YES "$info"
codesign --force --sign - "$stage/Agora.app"

agent() {
    local file="$stage/$1.plist"
    plutil -create xml1 "$file"
    plutil -insert Label -string "$1" "$file"
    plutil -insert ProgramArguments -array "$file"
    plutil -insert ProgramArguments.0 -string "$2" "$file"
    plutil -insert RunAtLoad -bool YES "$file"
    plutil -insert StandardErrorPath -string "$HOME/Library/Logs/Agora.log" "$file"
    if [[ $1 == "$server" ]]; then
        plutil -insert ProgramArguments.1 -string --home "$file"
        plutil -insert ProgramArguments.2 -string "$HOME/.agora" "$file"
        plutil -insert ProgramArguments.3 -string serve "$file"
        plutil -insert KeepAlive -bool YES "$file"
    else
        plutil -insert LimitLoadToSessionType -string Aqua "$file"
        plutil -insert KeepAlive -dictionary "$file"
        plutil -insert KeepAlive.SuccessfulExit -bool NO "$file"
    fi
    plutil -lint "$file"
}
agent "$server" "$cli"
agent "$menu" "$app/Contents/MacOS/Agora"
if ! launchctl print "$domain/$server" >/dev/null 2>&1 && /usr/sbin/lsof -nP -iTCP:4747 -sTCP:LISTEN >/dev/null; then
    echo 'Port 4747 is in use. Stop the foreground server before installation.' >&2
    exit 1
fi
unload "$menu"
if [[ -d "$app" ]]; then mv "$app" "$stage/previous.app"; fi
mv "$stage/Agora.app" "$app"
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$app"
for job in "$server" "$menu"; do
    mv "$stage/$job.plist" "$agents/$job.plist"
    if ! launchctl print "$domain/$job" >/dev/null 2>&1; then
        launchctl bootstrap "$domain" "$agents/$job.plist"
    fi
done
echo 'Installed Agora. The service and menu start at login.'
