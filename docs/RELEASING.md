# Releasing Trend Wave

Version numbers come from `Cargo.toml`. Update the changelog and refresh the lockfile when changing the version. Run CI on the release commit before tagging it.

| Platform | Asset | Packaging |
| --- | --- | --- |
| Windows x64 | `trend-wave-windows-x64-setup.exe` | Inno Setup installer, English and Vietnamese |
| Windows x64 | `trend-wave-windows-x64.exe` | Portable executable, Windows MSVC |
| macOS Intel and Apple Silicon | `trend-wave-macos-universal.dmg` | Universal app bundle, ad-hoc signed |

Run the **Release** workflow manually for test artifacts. Push a tag such as `v0.2.0` to create a draft release with both binaries and `SHA256SUMS.txt`. Review and publish the draft after checking both operating systems.

## Smoke checks

1. On Windows, confirm setup first displays an English language picker. Check that the wizard and installed app follow the same choice in each language.
2. Open the app and confirm the sound list loads. Refresh once with the network disconnected and check that the loaded list remains visible.
3. Paste a known public TikTok post and check play, pause, retry and minimizing during playback.
4. With a test lookup key, choose a ranked sound and try previous, next and automatic advance.
5. On macOS, mount the disk image, copy the app to Applications and verify the Universal binary. The build is ad-hoc signed and has no notarization ticket.
6. With a separate FFmpeg binary, save a video edit as MP3, open Favorites, and replay it offline.
7. Compare the downloaded binaries against the uploaded SHA-256 checksums.
