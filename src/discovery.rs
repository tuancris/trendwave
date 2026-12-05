use crate::language::tr;

use scraper::{Html, Selector};

use crate::catalog::Result;

const PREVIEW_CHART: &str = "https://vidiq.com/trending-tiktok-sounds/";

const VIETNAM_CHART: &str = "https://chartex.com/tiktok/sounds/7-days/vietnam";

#[derive(Clone, Copy, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum Region {
    #[default]
    Global,
    Vietnam,
}

impl Region {
    pub fn title(self) -> &'static str {
        match self {
            Self::Global => tr!("Global", "Toàn cầu"),
            Self::Vietnam => tr!("Vietnam", "Việt Nam"),
        }
    }

    pub fn chart_label(self) -> &'static str {
        match self {
            Self::Global => tr!("Global · vidIQ", "Toàn cầu · vidIQ"),
            Self::Vietnam => tr!("Vietnam · 7 days · Chartex", "Việt Nam · 7 ngày · Chartex"),
        }
    }
}

#[derive(Clone)]
pub struct Preview {
    pub rank: usize,
    pub title: String,
    pub artist: String,
    pub page: String,
    pub source_name: String,
    pub creator: String,
    pub audio: url::Url,
}

pub fn trending_previews(region: Region) -> Result<Vec<Preview>> {
    let source = match region {
        Region::Global => PREVIEW_CHART,
        Region::Vietnam => VIETNAM_CHART,
    };
    let unavailable = tr!(
        "Trending previews unavailable. Try again.",
        "Chưa tải được nhạc thịnh hành. Hãy thử lại."
    );
    let response = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .and_then(|client| client.get(source).send())
        .map_err(|_| unavailable)?;
    let body = crate::catalog::read(response, 2 * 1024 * 1024).map_err(|_| unavailable)?;
    let html = std::str::from_utf8(&body).map_err(|_| unavailable)?;
    match region {
        Region::Global => parse_previews(html),
        Region::Vietnam => parse_vietnam_previews(html),
    }
    .ok_or_else(|| unavailable.into())
}

fn display_title(title: &str) -> String {
    let lower = title.trim().to_lowercase();
    let generic = [
        "original sound",
        "âm thanh gốc",
        "sonido original",
        "som original",
    ];
    if generic
        .iter()
        .any(|prefix| lower == *prefix || lower.starts_with(&format!("{prefix} -")))
    {
        tr!("Original sound", "Âm thanh gốc").into()
    } else {
        title.trim().chars().take(180).collect()
    }
}

fn parse_previews(html: &str) -> Option<Vec<Preview>> {
    use serde::Deserialize;
    use std::collections::HashMap;

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Chart {
        popular_sound_ids: Vec<String>,
        sounds: Vec<Sound>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Sound {
        meta_song_id: String,
        music_id: String,
        title: String,
        author: String,
        playable_url: Option<String>,
    }
    let (_, script) = html.split_once(r#"id="__NEXT_DATA__""#)?;
    let (_, script) = script.split_once('>')?;
    let (json, _) = script.split_once("</script>")?;
    let mut data: serde_json::Value = serde_json::from_str(json).ok()?;
    let chart: Chart = serde_json::from_value(data.pointer_mut("/props/pageProps")?.take()).ok()?;
    let sounds: HashMap<_, _> = chart
        .sounds
        .into_iter()
        .map(|s| (s.meta_song_id.clone(), s))
        .collect();
    let mut seen = std::collections::HashSet::new();
    let previews: Vec<_> = chart
        .popular_sound_ids
        .iter()
        .take(50)
        .enumerate()
        .filter_map(|(index, key)| {
            let sound = sounds.get(key)?;
            let id = &sound.music_id;
            if !(15..=24).contains(&id.len())
                || !id.bytes().all(|byte| byte.is_ascii_digit())
                || sound.title.trim().is_empty()
            {
                return None;
            }
            let audio = url::Url::parse(sound.playable_url.as_deref()?)
                .ok()
                .filter(crate::catalog::media_allowed)?;
            if !seen.insert(id) {
                return None;
            }
            Some(Preview {
                rank: index + 1,
                title: display_title(&sound.title),
                source_name: sound.title.trim().chars().take(180).collect(),
                creator: sound.author.trim().chars().take(120).collect(),
                artist: sound.author.trim().chars().take(120).collect(),
                page: format!("https://www.tiktok.com/music/-{id}"),
                audio,
            })
        })
        .collect();
    (!previews.is_empty()).then_some(previews)
}

fn parse_vietnam_previews(html: &str) -> Option<Vec<Preview>> {
    use serde::Deserialize;
    #[derive(Deserialize)]
    struct Sound {
        tiktok_rank_by_sorting: usize,
        tiktok_sound_id: String,
        tiktok_name_of_sound: String,
        tiktok_sound_creator_name: Option<String>,
        tiktok_play_url: Option<String>,
        song_name: Option<String>,
        song_artists: Option<String>,
    }
    // Read the same public page data that populates Chartex's 7-day Vietnam table.
    let mut flight = String::new();
    for (_, script) in html
        .split("<script>")
        .filter_map(|part| part.split_once("self.__next_f.push([1,"))
    {
        if let Some((encoded, _)) = script.split_once("])</script>") {
            if let Ok(fragment) = serde_json::from_str::<String>(encoded) {
                flight.push_str(&fragment);
            }
        }
    }
    for line in flight
        .lines()
        .filter(|line| line.contains("tiktok-sounds-chart"))
    {
        let Some((_, json)) = line.split_once(':') else {
            continue;
        };
        let Ok(data) = serde_json::from_str::<serde_json::Value>(json) else {
            continue;
        };
        let Some(queries) = data
            .pointer("/3/state/queries")
            .and_then(|queries| queries.as_array())
        else {
            continue;
        };
        for query in queries {
            if query.pointer("/queryKey/0").and_then(|key| key.as_str())
                != Some("tiktok-sounds-chart")
                || query.pointer("/queryKey/1").and_then(|key| key.as_str())
                    != Some("tiktok_last_7_days_video_count")
                || query.pointer("/queryKey/2").and_then(|key| key.as_str()) != Some("VN")
            {
                continue;
            }
            let entries = query.pointer("/state/data/pages/0/results")?.as_array()?;
            let mut seen = std::collections::HashSet::new();
            let mut rows: Vec<_> = entries
                .iter()
                .take(50)
                .filter_map(|entry| {
                    let sound: Sound = serde_json::from_value(entry.clone()).ok()?;
                    let id = &sound.tiktok_sound_id;
                    let title = sound.tiktok_name_of_sound.trim();
                    if !(15..=24).contains(&id.len())
                        || !id.bytes().all(|b| b.is_ascii_digit())
                        || title.is_empty()
                    {
                        return None;
                    }
                    let audio = url::Url::parse(sound.tiktok_play_url.as_deref()?)
                        .ok()
                        .filter(crate::catalog::media_allowed)?;
                    if !seen.insert(id.clone()) {
                        return None;
                    }
                    let creator: String = sound
                        .tiktok_sound_creator_name
                        .unwrap_or_default()
                        .trim()
                        .chars()
                        .take(120)
                        .collect();
                    let matched = sound
                        .song_name
                        .as_deref()
                        .map(str::trim)
                        .filter(|name| !name.is_empty());
                    Some(Preview {
                        rank: sound.tiktok_rank_by_sorting,
                        title: matched
                            .map(display_title)
                            .unwrap_or_else(|| display_title(title)),
                        artist: matched
                            .and(sound.song_artists.as_deref())
                            .map(str::trim)
                            .filter(|artist| !artist.is_empty())
                            .unwrap_or(&creator)
                            .chars()
                            .take(120)
                            .collect(),
                        source_name: title.chars().take(180).collect(),
                        creator,
                        page: format!("https://www.tiktok.com/music/-{id}"),
                        audio,
                    })
                })
                .collect();
            rows.sort_by_key(|row| row.rank);
            return (!rows.is_empty()).then_some(rows);
        }
    }
    None
}

/// Public directory supplies candidate post links only. Audio and sound identity
/// are resolved directly against TikTok by the catalog.
pub(crate) fn public_sound_posts(sound: &url::Url) -> Result<Vec<url::Url>> {
    let mut lookup = url::Url::parse("https://www.gettktrends.com/tiktok-sound/").unwrap();
    let slug = sound
        .path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default();
    let slug = slug.trim_start_matches('-');
    if slug.is_empty() {
        return Ok(Vec::new());
    }
    lookup
        .path_segments_mut()
        .expect("hierarchical URL")
        .pop_if_empty()
        .push(slug);
    let response = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(7))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .and_then(|client| client.get(lookup).send())
        .map_err(|_| {
            tr!(
                "Could not load matching videos.",
                "Không tải được video dùng sound này."
            )
        })?;
    let bytes = crate::catalog::read(response, 512 * 1024)?;
    let html = std::str::from_utf8(&bytes)
        .map_err(|_| tr!("Invalid video directory.", "Danh mục video không hợp lệ."))?;
    Ok(parse_sound_posts(html))
}

fn parse_sound_posts(html: &str) -> Vec<url::Url> {
    let document = Html::parse_document(html);
    let links = Selector::parse("a[href]").unwrap();
    let mut seen = std::collections::HashSet::new();
    document
        .select(&links)
        .filter_map(|link| link.value().attr("href"))
        .filter_map(crate::catalog::public_post_url)
        .filter(|post| seen.insert(post.path().to_owned()))
        .take(5)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generic_sound_labels_do_not_repeat_the_username() {
        assert_eq!(
            display_title("original sound - creator123"),
            tr!("Original sound", "Âm thanh gốc")
        );
        assert_eq!(
            display_title("âm thanh gốc - Khoa"),
            tr!("Original sound", "Âm thanh gốc")
        );
        assert_eq!(display_title("Ordinary"), "Ordinary");
    }

    #[test]
    fn chart_preserves_rank_and_filters_missing_or_foreign_audio() {
        let html = r#"<script id="__NEXT_DATA__" type="application/json">
            {"props":{"pageProps":{"popularSoundIds":["offline","ready","foreign"],"sounds":[
                {"metaSongId":"offline","musicId":"7710974654478896401","title":"Missing","author":"Artist"},
                {"metaSongId":"ready","musicId":"7710974654478896402","title":"Preview","author":"Artist",
                 "playableUrl":"https://v16.tiktokcdn-us.com/preview.mp3"},
                {"metaSongId":"foreign","musicId":"7710974654478896403","title":"Other","author":"Artist",
                 "playableUrl":"https://other.example/preview.mp3"}
            ]}}}</script>"#;
        let rows = parse_previews(html).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].rank, 2);
        assert_eq!(rows[0].title, "Preview");
    }

    #[test]
    #[ignore = "requires a live chart and audio CDN"]
    fn decodes_top_three_trending_previews() {
        check_previews(Region::Global);
    }

    #[test]
    #[ignore = "requires the public Vietnam chart and audio CDN"]
    fn decodes_top_three_vietnam_previews() {
        check_previews(Region::Vietnam);
    }

    fn check_previews(region: Region) {
        let rows = trending_previews(region).unwrap();
        assert!(rows.len() >= 3);
        for preview in rows.iter().take(3) {
            let started = std::time::Instant::now();
            let media = crate::catalog::load_preview(preview).unwrap();
            let mut decoder = rodio::Decoder::try_from(media.file).unwrap();
            assert!(decoder.next().is_some());
            eprintln!("{} decoded in {:?}", preview.title, started.elapsed());
        }
    }

    #[test]
    fn accepts_only_unique_tiktok_video_links_from_the_directory() {
        let posts = parse_sound_posts(
            r#"
            <a href="https://www.tiktok.com/@artist/video/7710974654478896406?share=1">video</a>
            <a href="https://www.tiktok.com/@artist/video/7710974654478896406">duplicate</a>
            <a href="https://evil.example/@artist/video/7710974654478896406">foreign</a>
            <a href="https://www.tiktok.com/@artist/video/not-a-number">invalid</a>
            <a href="https://www.tiktok.com/@artist">profile</a>"#,
        );
        assert_eq!(posts.len(), 1);
        assert!(posts[0].query().is_none());
    }
}
