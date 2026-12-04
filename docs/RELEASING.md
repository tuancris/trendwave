# Releasing Trend Wave

Version numbers come from `Cargo.toml`. Update the changelog and refresh the lockfile when changing the version. Run CI on the release commit before tagging it.

| Platform | Asset | Packaging |
| --- | --- | --- |
| Windows x64 | `trend-wave-windows-x64.exe` | Portable executable, Windows MSVC |
| macOS Intel and Apple Silicon | `trend-wave-macos-universal.dmg` | Universal app bundle, ad-hoc signed |

Run the **Release** workflow manually for test artifacts. Push a tag such as `v0.1.0` to create a draft release with both binaries and `SHA256SUMS.txt`. Review and publish the draft after checking both operating systems.

## Smoke checks

1. Open the app and confirm the sound list loads. Refresh once with the network disconnected and check that the loaded list remains visible.
2. Paste a known public TikTok post and check play, pause, retry and minimizing during playback.
3. With a test lookup key, choose a ranked sound and try previous, next and automatic advance.
4. On macOS, mount the disk image, copy the app to Applications and verify the Universal binary. The build is ad-hoc signed and has no notarization ticket.
5. Compare the downloaded binaries against the uploaded SHA-256 checksums.
