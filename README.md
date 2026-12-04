<p align="center"><img src="packaging/icons/trend-wave.png" alt="Trend Wave" width="104"></p>

# Trend Wave

A native Windows and macOS player for discovering and listening to TikTok sounds.

[Tiếng Việt](README.vi.md)

## Install and choose a language

On Windows, open the **setup EXE** and choose **English** or **Tiếng Việt** in the English language picker. Setup and the app use that selection. You can switch later with the **Language** control in the app. The portable EXE and macOS app also support the same setting.

## Listen

Open the app to load the current [TokConnect Hot Sounds chart](https://tokconnect.com/trends/songs/). Select an entry and press **Phát bài đã chọn**, or double-click its row on Windows. The app resolves audio when you select a sound, plays it in memory and advances through available entries when a sound ends. The bottom field accepts a public TikTok post link for direct playback.

The chart shows its publisher, scope and publication date. It describes global hot sounds ranked by total video usage. The linked [TikTok Discover page](https://www.tiktok.com/discover/trending-tiktok-music) serves a topic page and its public HTML did not contain a ranked sound list.

When the public sound page does not provide audio, configure your own `TOKCONNECT_API_KEY` to enable lookup of a public video that uses that sound. [The service](https://tokconnect.com/docs/api/sounds-hashtags-places/) receives the sound ID and may charge API credits. The post-link mode and public chart listing run without a key.

**Refresh** updates the chart while retaining the last successful list if the request fails. Use previous, next or retry in the player controls. The status line shows the selected track and playback result.

## Favorites, playlists and MP3

Paste a public post link and use **Play link** for its standalone sound when available, or **Play edit** for the audio mixed into the video. **Save audio…** uses the current track, or the pasted link if you have not played a track yet.

- **Original quality** preserves an original MP3, or extracts the audio stream to M4A without re-encoding when FFmpeg can remux it. If a video cannot be remuxed, Trend Wave can keep the original MP4 for offline audio playback.
- **MP3 HQ** uses LAME VBR V0 when conversion is needed. An existing MP3 is saved byte-for-byte. Choose **Standalone sound** or **Video edit** in the save menu.
- Use **Trending / Favorites** to switch the list. Type a playlist name before saving to create it or add a track. Clear the name and use **Open playlist** to see saved playlists. Choose a saved track to resume its last stored position.
- **Open files** shows the local library. **To tray** on Windows or **To menu bar** on macOS hides the player with playback available from the system menu. The player also advertises play, pause and track navigation through OS media controls.

MP3 conversion and M4A stream copy require a separate [FFmpeg build](https://ffmpeg.org/download.html) with LAME. Trend Wave looks for it beside the app or on PATH, or you can set `TREND_WAVE_FFMPEG` to its full path. On macOS it also checks the usual Homebrew binary locations. Playback, saving existing MP3 audio and reading the offline library need no FFmpeg.

## Updates

Trend Wave checks GitHub Releases at launch and every 30 minutes. **Updates** checks on demand. When a newer stable release has a matching download, the button shows its version and opens the installer, portable EXE, or DMG in your browser.

## Build

Install [Rust stable](https://rustup.rs/), the Windows SDK and MSVC on Windows, or Xcode command-line tools on macOS.

```sh
cargo test --locked
cargo run --locked
```

The release workflow creates a portable Windows executable and a macOS Universal disk image. A matching version tag creates a GitHub Release draft.

## Implementation

Win32/GDI and AppKit host the interface. A shared Rust resolver reads public post metadata and uses Rodio/CPAL for audio. Media stays in a bounded RAM buffer. If the standalone sound is missing for a pasted video link, its audio track may be used instead. Chart selections verify the original sound ID.

An optional `TIKTOK_CHART` path overrides discovery with a local [chart snapshot](chart.example.json). A `chart.json` next to the executable also works.

[Releasing](docs/RELEASING.md) · [Changelog](CHANGELOG.md) · [Source notes](docs/sources.md)
