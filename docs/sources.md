# Sources and architecture

- [TikTok Trends Sound Pages](https://www.gettktrends.com/tiktok-sound/final-game-showdown-7462757141536884753) supply candidate public post links when a music page does not expose playable audio. Trend Wave verifies the sound ID in each TikTok post before loading audio from TikTok. Coverage depends on whether the sound has listed, playable posts.
- [TokConnect Sound Videos](https://tokconnect.com/docs/api/sounds-hashtags-places/) is an optional authenticated lookup. The app uses a candidate post only if the embedded metadata identifies the requested sound.
- [Cobalt](https://github.com/imputnet/cobalt/blob/main/api/src/processing/services/tiktok.js) separates standalone sound and video media routes. [yt-dlp](https://github.com/yt-dlp/yt-dlp/blob/master/yt_dlp/extractor/tiktok.py) illustrates parsing embedded public-page JSON and separating extractor concerns. [tiktok-rs](https://github.com/tiktok-rs/tiktok/tree/main/src) separates download and application APIs. [Hamster Video](https://github.com/SpookSpectrum/hamster-video/blob/main/src/engine.rs) delegates extraction to yt-dlp and FFmpeg; this app decodes audio in process.

For public post links, [TikWM](https://www.tikwm.com/) supplies fallback metadata when the TikTok page does not expose a playable source. Only the cleaned post URL is sent. Audio is downloaded from validated TikTok CDN hosts.

Trending previews use public chart metadata from [vidIQ](https://vidiq.com/trending-tiktok-sounds/), ranked from its sample of public TikTok videos. The Rust client keeps only rows with a direct TikTok CDN preview and fetches media only when selected.

Vietnam uses the public [Chartex 7-day Vietnam sound chart](https://chartex.com/tiktok/sounds/7-days/vietnam), ranked by TikTok video count. Trend Wave reads its rendered page data and uses the supplied TikTok audio URLs.
