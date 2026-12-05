# Releasing Trend Wave

Version numbers come from `Cargo.toml`. Update the changelog and refresh the lockfile when changing the version. Run CI on the release commit before tagging it.

| Platform | Asset | Packaging |
| --- | --- | --- |
| Windows x64 | `trend-wave-windows-x64-setup.exe` | Inno Setup installer, English and Vietnamese |
| Windows x64 | `trend-wave-windows-x64.exe` | Portable executable, Windows MSVC |
| macOS Intel and Apple Silicon | `trend-wave-macos-universal.dmg` | Universal app bundle, ad-hoc signed |

Run the **Release** workflow manually for test artifacts. Push a tag such as `v0.2.0` to create a draft release with both binaries and `SHA256SUMS.txt`. Review and publish the draft after checking both operating systems.

## Local macOS updates

After changing the package version and lockfile, run `bash packaging/macos.sh` with dmgbuild installed. The script verifies the DMG, copies it to Application Support, and publishes the manifest atomically. Trend Wave 0.2.8 and newer check this manifest and the GitHub Releases feed. On macOS the update button installs and reopens an app in Applications when the local package passes validation. Published macOS releases install in place after verifying the GitHub asset digest, bundle identity, and bundle version. Windows opens the matching release download. CI skips the local manifest. Older apps can receive upgrades through a published GitHub release or a manual install.

## Smoke checks

1. On Windows, confirm setup first displays an English language picker. Check that the wizard and installed app follow the same choice in each language.
2. Open the app and confirm the saved library is available offline.
3. Paste a known public TikTok post and check play, pause, retry and minimizing during playback.
4. Double-click a second saved track while the first is playing and confirm it replaces the current track.
5. On macOS, mount the disk image, copy the app to Applications and verify the Universal binary. The build is ad-hoc signed and has no notarization ticket.
6. With a separate FFmpeg binary, save a video edit as MP3, open Favorites, and replay it offline.
7. Compare the downloaded binaries against the uploaded SHA-256 checksums.
