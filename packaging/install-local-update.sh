#!/bin/bash
set -euo pipefail
trap '' HUP

dmg=$1
expected_sha=$2
version=$3
app=$4
pid=$5
relaunch=${6:-yes}
parent=$(dirname "$app")
[[ "$(basename "$app")" == "Trend Wave.app" && -d "$app" && ! -L "$app" ]] || exit 1

stage=$(mktemp -d "$parent/.trend-wave-update.XXXXXX")
mounted=false
restore=false
cleanup() {
    if "$restore"; then
        mv "$stage/previous.app" "$app"
    fi
    if "$mounted"; then
        hdiutil detach -quiet "$stage/image"
    fi
    rm -rf -- "$stage"
}
trap cleanup EXIT
case "$dmg" in
    "https://github.com/tuancris/trendwave/releases/download/v$version/trend-wave-macos-universal.dmg")
        /usr/bin/curl -q --fail --silent --show-error --location \
            --proto '=https' --proto-redir '=https' --max-redirs 4 \
            --connect-timeout 8 --max-time 90 --max-filesize 67108864 \
            --output "$stage/update.dmg" -- "$dmg"
        dmg="$stage/update.dmg"
        ;;
    /*) ;;
    *) exit 1 ;;
esac
[[ "$(shasum -a 256 < "$dmg")" == "$expected_sha  -" ]] || exit 1
mkdir "$stage/image"
hdiutil attach -quiet -readonly -nobrowse -noautoopen -mountpoint "$stage/image" "$dmg"
mounted=true
source="$stage/image/Trend Wave.app"
codesign --verify --strict "$source"
plist="$source/Contents/Info.plist"
[[ "$(plutil -extract CFBundleIdentifier raw "$plist")" == org.motlysuana.trend-wave ]] || exit 1
[[ "$(plutil -extract CFBundleShortVersionString raw "$plist")" == "$version" ]] || exit 1
ditto "$source" "$stage/replacement.app"
hdiutil detach -quiet "$stage/image"
mounted=false

mv "$app" "$stage/previous.app"
restore=true
mv "$stage/replacement.app" "$app"
restore=false

if [[ "$relaunch" == yes ]]; then
    kill -TERM "$pid"
    for attempt in {1..30}; do
        if ! kill -0 "$pid" 2>/dev/null; then break; fi
        sleep 0.2
    done
    open -n "$app"
fi
