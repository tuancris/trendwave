#!/usr/bin/env bash
set -euo pipefail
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
lipo -verify_arch arm64 x86_64 "$app/Contents/MacOS/trend-wave"
chmod +x "$app/Contents/MacOS/trend-wave"
cp packaging/icons/trend-wave.icns "$app/Contents/Resources/"
cp packaging/Info.plist "$app/Contents/Info.plist"
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml)
/usr/libexec/PlistBuddy -c "Add :CFBundleShortVersionString string $version" "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
ln -s /Applications "$stage/Applications"
hdiutil create -volname 'Trend Wave' -srcfolder "$stage" -format UDZO -ov dist/trend-wave-macos-universal.dmg
