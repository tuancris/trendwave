<p align="center"><img src="packaging/icons/trend-wave.png" alt="" width="88"></p>

# Trend Wave

A native TikTok audio player for macOS and Windows. Paste a public TikTok link, preview its audio, and organize tracks into albums you can play offline.

[Download the latest release](https://github.com/tuancris/trendwave/releases/latest) · [Tiếng Việt](README.vi.md) · [Changelog](CHANGELOG.md)

## Install

| Platform | File |
| --- | --- |
| macOS · Apple Silicon and Intel | `trend-wave-macos-universal.dmg` |
| Windows 11 · x64 installer | `trend-wave-windows-x64-setup.exe` |
| Windows 11 · x64 portable | `trend-wave-windows-x64.exe` |

On macOS, open the DMG and drag **Trend Wave** into **Applications**. The public build has an ad-hoc signature and is unsigned by a Developer ID. On Windows, choose English or Vietnamese in the installer, or run the portable EXE. Change the interface language later via **Language**.

Use **Updates** to check for published releases. Local macOS builds can also offer updates directly on the development machine.

## Listen and save

- **Paste a link.** Play standalone TikTok audio, listen to the audio mixed into a video, or queue the link. Public photo posts can use their soundtrack.
- **Browse Trending.** Choose Vietnam for the Chartex seven-day chart or Global for vidIQ's public-video sample. The rankings are calculated by those providers. When Chartex supplies a song match, the app shows the title and artist alongside the TikTok sound attribution. The preview uses the actual TikTok sound.
- **Import an album.** Paste up to 25 links. Review the playable items, edit their names, and remove any you want to skip before saving. Saved tracks play offline.
- **Control playback.** Seek when the source reports duration, set app volume separately, queue tracks, set a sleep timer, or enable pause when minimized. The app also supports system media controls.

Existing MP3 audio can be saved directly. MP3 conversion and optional extraction from a video into M4A use [FFmpeg](https://ffmpeg.org/download.html). Set `TREND_WAVE_FFMPEG` or put the binary on your PATH. A video can also be kept as a source file for offline audio playback.

## Memory benchmark

| Application | Median physical footprint |
| --- | ---: |
| Trend Wave 0.2.11 | 30.2 MiB |
| Google Chrome 158, one playback tab and helpers | 260.8 MiB |

Both played the same AAC file on macOS 15.8.3. See [the full benchmark and methodology](docs/memory.md). Trend Wave uses Rust with AppKit on macOS and Win32/GDI on Windows. Online audio is downloaded to bounded temporary files and decoded from disk. A third-party lookup may be used if TikTok's page lacks playback metadata. See [data sources](docs/sources.md).

## Develop

Install Rust stable and the Xcode Command Line Tools on macOS or the MSVC toolchain and Windows SDK on Windows.

```sh
cargo test --locked
cargo run --locked
```

See [build and release instructions](docs/RELEASING.md). Installers, portable binaries, and checksums live on the Releases page. Build output stays out of Git.
