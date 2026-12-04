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
