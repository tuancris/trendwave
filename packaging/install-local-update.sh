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
[[ "$(basename "$app")" == "Trend Wave.app" && -d "$app" && ! -L "$app" ]]
[[ "$(shasum -a 256 < "$dmg")" == "$expected_sha  -" ]]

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
mkdir "$stage/image"
hdiutil attach -quiet -readonly -nobrowse -noautoopen -mountpoint "$stage/image" "$dmg"
mounted=true
source="$stage/image/Trend Wave.app"
codesign --verify --strict "$source"
plist="$source/Contents/Info.plist"
[[ "$(plutil -extract CFBundleIdentifier raw "$plist")" == org.motlysuana.trend-wave ]]
[[ "$(plutil -extract CFBundleShortVersionString raw "$plist")" == "$version" ]]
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
