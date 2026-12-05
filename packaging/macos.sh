#!/usr/bin/env bash
set -euo pipefail
case "${1:-}" in
  ""|--local-update|--no-local-update) ;;
  *) echo "Usage: $0 [--local-update|--no-local-update]" >&2; exit 2 ;;
esac
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=11.0
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release --locked --target aarch64-apple-darwin
cargo build --release --locked --target x86_64-apple-darwin

stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
app="$stage/Trend Wave.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" dist
lipo -create target/{aarch64,x86_64}-apple-darwin/release/trend-wave \
  -output "$app/Contents/MacOS/trend-wave"
lipo "$app/Contents/MacOS/trend-wave" -verify_arch arm64 x86_64
chmod +x "$app/Contents/MacOS/trend-wave"
cp packaging/icons/trend-wave.icns "$app/Contents/Resources/"
cp packaging/Info.plist "$app/Contents/Info.plist"
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml)
/usr/libexec/PlistBuddy -c "Add :CFBundleShortVersionString string $version" "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
swift packaging/dmg-background.swift "$stage/background.png"
dmg="$stage/trend-wave-macos-universal.dmg"
"${DMGBUILD_BIN:-dmgbuild}" -s packaging/dmg-layout.py \
  -D "app=$app" -D "background=$stage/background.png" \
  -D "icon=$app/Contents/Resources/trend-wave.icns" 'Trend Wave' "$dmg"
hdiutil verify -quiet "$dmg"
mv -f "$dmg" dist/trend-wave-macos-universal.dmg

if [[ "${1:-}" == --local-update || ( -z "${1:-}" && -z "${CI:-}" ) ]]; then
  python3 - "$version" "$PWD/dist/trend-wave-macos-universal.dmg" <<'PUBLISH'
import hashlib
import json
from pathlib import Path
import shutil
import sys
import tempfile

version, artifact = sys.argv[1:]
directory = Path.home() / "Library/Application Support/Trend Wave"
updates = directory / "Updates" / version
updates.mkdir(parents=True, exist_ok=True)
installer = updates / Path(artifact).name
with tempfile.NamedTemporaryFile(dir=updates, delete=False) as package:
    with Path(artifact).open("rb") as source:
        shutil.copyfileobj(source, package)
Path(package.name).replace(installer)
digest = hashlib.sha256(installer.read_bytes()).hexdigest()
with tempfile.NamedTemporaryFile(mode="w", dir=directory, delete=False) as manifest:
    json.dump({"version": version, "path": str(installer), "sha256": digest}, manifest)
Path(manifest.name).replace(directory / "local-update.json")
PUBLISH
fi
