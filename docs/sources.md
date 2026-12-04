# Sources and architecture

- [TokConnect Hot Sounds](https://tokconnect.com/trends/songs/) supplies a dated list of up to 100 displayed rows. The live source currently provides 50. The app reads the public table and preserves its rank. It does not treat global usage counts as a Vietnam-specific chart.
- [TikTok Discover](https://www.tiktok.com/discover/trending-tiktok-music) configures a keyword page. The public HTML inspected on December 4, 2026 did not include sound IDs or a ranked table.
- [TokConnect Sound Videos](https://tokconnect.com/docs/api/sounds-hashtags-places/) is an optional authenticated lookup. The app uses a candidate post only if the embedded metadata identifies the requested sound.
- [Cobalt](https://github.com/imputnet/cobalt/blob/main/api/src/processing/services/tiktok.js) separates standalone sound and video media routes. [yt-dlp](https://github.com/yt-dlp/yt-dlp/blob/master/yt_dlp/extractor/tiktok.py) illustrates parsing embedded public-page JSON and separating extractor concerns. [tiktok-rs](https://github.com/tiktok-rs/tiktok/tree/main/src) separates download and application APIs. [Hamster Video](https://github.com/SpookSpectrum/hamster-video/blob/main/src/engine.rs) delegates extraction to yt-dlp and FFmpeg; this app decodes audio in process.

Rank discovery runs asynchronously. Playback resolves only the selected item, discards stale downloads on track change, verifies CDN hosts and limits media size. A public post metadata request can fall back to the operating system's curl. The optional JSON snapshot accepts `source`, `region`, `date` and `entries` containing `rank`, `title` and a TikTok `url`.

For a release smoke test, verify that the list loads, try a public post link, and check background playback on both operating systems. For chart playback with the lookup provider, use an authorized test key.
