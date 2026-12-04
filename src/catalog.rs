use crate::language::tr;

use std::{io::Read, path::Path, time::Duration};

use reqwest::blocking::{Client, Response};
use serde::Deserialize;
use serde_json::Value;
use url::Url;

pub type Result<T> = std::result::Result<T, String>;
const PAGE_LIMIT: u64 = 8 * 1024 * 1024;
const MEDIA_LIMIT: u64 = 48 * 1024 * 1024;

#[derive(Deserialize)]
pub struct Chart {
    pub source: String,
    pub region: String,
    pub date: String,
    pub entries: Vec<Entry>,
}

#[derive(Deserialize)]
pub struct Entry {
    pub rank: u8,
    pub title: String,
    pub url: String,
}

impl Chart {
    pub fn load(path: &Path) -> Result<Self> {
        let file = std::fs::File::open(path).map_err(|_| {
            tr!(
                "Chart file could not be opened.",
                "Chưa có chart.json cạnh app."
            )
        })?;
        let mut chart: Self = serde_json::from_reader(file.take(256 * 1024))
            .map_err(|_| tr!("Invalid chart JSON.", "chart.json không hợp lệ."))?;
        if chart.region.trim().is_empty()
            || chart.date.trim().is_empty()
            || chart.source.trim().is_empty()
        {
            return Err(tr!(
                "The chart needs a source, region and date.",
                "Bảng xếp hạng cần có nguồn, khu vực và ngày."
            )
            .into());
        }
        chart.entries.sort_by_key(|entry| entry.rank);
        if chart.entries.len() > 100
            || chart
                .entries
                .windows(2)
                .any(|pair| pair[0].rank == pair[1].rank)
            || chart.entries.iter().any(|entry| {
                !(1..=100).contains(&entry.rank)
                    || entry.title.trim().is_empty()
                    || !Url::parse(&entry.url).is_ok_and(|url| page_allowed(&url))
            })
        {
            return Err(tr!(
                "Invalid chart rank or TikTok link.",
                "Hạng hoặc link TikTok trong chart.json không hợp lệ."
            )
            .into());
        }
        Ok(chart)
    }
}

fn https(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
}

fn page_allowed(url: &Url) -> bool {
    https(url)
        && matches!(
            url.host_str(),
            Some("www.tiktok.com" | "tiktok.com" | "vm.tiktok.com" | "vt.tiktok.com")
        )
}

fn media_allowed(url: &Url) -> bool {
    https(url)
        && url.host_str().is_some_and(|host| {
            [
                "tiktok.com",
                "tiktokcdn.com",
                "tiktokcdn-us.com",
                "tiktokv.com",
                "byteoversea.com",
                "ibyteimg.com",
                "ibytedtos.com",
                "muscdn.com",
            ]
            .iter()
            .any(|domain| {
                host == *domain
                    || host
                        .strip_suffix(domain)
                        .is_some_and(|prefix| prefix.ends_with('.'))
            })
        })
}

fn client(allowed: fn(&Url) -> bool) -> Result<Client> {
    Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent(concat!("TrendWave/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() < 5 && allowed(attempt.url()) {
                attempt.follow()
            } else {
                attempt.error("redirect outside allowed hosts")
            }
        }))
        .build()
        .map_err(|error| error.to_string())
}

pub(crate) fn read(response: Response, limit: u64) -> Result<Vec<u8>> {
    let mut buffer = Vec::new();
    response
        .error_for_status()
        .map_err(|error| format!("TikTok: {:?}", error.status()))?
        .take(limit + 1)
        .read_to_end(&mut buffer)
        .map_err(|_| {
            tr!(
                "Could not read the network response.",
                "Lỗi đọc dữ liệu từ TikTok."
            )
        })?;
    if buffer.len() as u64 > limit {
        return Err(tr!(
            "Media exceeds the buffer limit.",
            "Tệp vượt giới hạn bộ đệm."
        )
        .into());
    }
    Ok(buffer)
}

#[derive(Clone, Copy)]
pub enum MediaKind {
    Sound,
    Video,
    Offline,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SourceMode {
    PreferSound,
    SoundOnly,
    VideoOnly,
}

pub struct Media {
    pub bytes: Vec<u8>,
    pub kind: MediaKind,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub url: String,
}

fn metadata(html: &str) -> Option<Value> {
    let (_, rest) = html.split_once("id=\"__UNIVERSAL_DATA_FOR_REHYDRATION__\"")?;
    let (_, rest) = rest.split_once('>')?;
    let (json, _) = rest.split_once("</script>")?;
    serde_json::from_str(json).ok()
}

fn fetch_page_with_system_curl(url: &Url) -> Option<Value> {
    let output = fetch_with_system_curl(url, None, PAGE_LIMIT)?;
    metadata(std::str::from_utf8(&output).ok()?)
}

fn fetch_with_system_curl(url: &Url, referer: Option<&Url>, limit: u64) -> Option<Vec<u8>> {
    #[cfg(windows)]
    let curl = std::path::PathBuf::from(std::env::var_os("SystemRoot")?)
        .join("System32")
        .join("curl.exe");
    #[cfg(not(windows))]
    let curl = "/usr/bin/curl";
    let mut command = std::process::Command::new(curl);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
        .args([
            "-q",
            "--fail",
            "--silent",
            "--max-time",
            "12",
            "--max-filesize",
        ])
        .arg(limit.to_string());
    if let Some(referer) = referer {
        command.arg("--referer").arg(referer.as_str());
    }
    let output = command.arg("--").arg(url.as_str()).output().ok()?;
    (output.status.success() && output.stdout.len() as u64 <= limit).then_some(output.stdout)
}

pub fn sound_id(raw: &str) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    if !page_allowed(&url) {
        return None;
    }
    let slug = url.path().trim_end_matches('/').strip_prefix("/music/")?;
    let id = slug.rsplit('-').next()?;
    (!slug.contains('/') && (15..=24).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit()))
        .then(|| id.to_owned())
}

fn post_for_sound(id: &str) -> Result<Url> {
    let key = std::env::var("TOKCONNECT_API_KEY").map_err(|_| {
        tr!(
            "No direct sound URL. Set TOKCONNECT_API_KEY to find a matching post.",
            "TikTok không trả audio cho trang sound. Cần TOKCONNECT_API_KEY để tự tìm bài đăng."
        )
    })?;
    let response = Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .and_then(|client| {
            client
                .get(format!("https://api.tokconnect.com/v1/sounds/{id}/videos"))
                .query(&[("limit", "1")])
                .header("X-API-Key", key)
                .send()
        })
        .map_err(|_| {
            tr!(
                "Could not connect to the sound lookup service.",
                "Không kết nối được nguồn tra cứu sound."
            )
        })?;
    let payload: Value = serde_json::from_slice(&read(response, PAGE_LIMIT)?).map_err(|_| {
        tr!(
            "The sound lookup service returned invalid data.",
            "Nguồn tra cứu sound trả dữ liệu không hợp lệ."
        )
    })?;
    payload
        .pointer("/data/videos/0/url")
        .and_then(Value::as_str)
        .and_then(|raw| Url::parse(raw).ok())
        .filter(page_allowed)
        .filter(|url| url.path().starts_with("/@") && url.path().contains("/video/"))
        .ok_or_else(|| {
            tr!(
                "No public video was found for this sound.",
                "Không tìm được video công khai cho sound này."
            )
            .into()
        })
}

pub fn load_media(input: &str, mode: SourceMode) -> Result<Media> {
    let url = Url::parse(input.trim())
        .map_err(|_| tr!("Enter a complete TikTok link.", "Dán link TikTok đầy đủ."))?;
    if !page_allowed(&url) {
        return Err(tr!(
            "Only HTTPS links from TikTok are supported.",
            "Chỉ hỗ trợ link HTTPS của TikTok."
        )
        .into());
    }
    let requested_sound = sound_id(input.trim());
    match load_page_audio(url, requested_sound.as_deref(), mode) {
        Ok(result) => Ok(result),
        Err(error) => match requested_sound {
            Some(id) if mode != SourceMode::VideoOnly => {
                load_page_audio(post_for_sound(&id)?, Some(&id), mode)
            }
            _ => Err(error),
        },
    }
}

fn load_page_audio(url: Url, requested_sound: Option<&str>, mode: SourceMode) -> Result<Media> {
    let response = client(page_allowed)?.get(url).send().map_err(|_| {
        tr!(
            "Could not open the TikTok post.",
            "Không mở được bài đăng TikTok."
        )
    })?;
    let referer = response.url().clone();
    let html = String::from_utf8(read(response, PAGE_LIMIT)?)
        .map_err(|_| tr!("Invalid TikTok page.", "Trang TikTok không hợp lệ."))?;
    let data = if mode == SourceMode::VideoOnly {
        fetch_page_with_system_curl(&referer).or_else(|| metadata(&html))
    } else {
        metadata(&html).or_else(|| fetch_page_with_system_curl(&referer))
    }
    .ok_or(tr!(
        "TikTok returned no public metadata for this link.",
        "TikTok không trả metadata công khai cho link này."
    ))?;
    let client = client(media_allowed)?;
    let item = "/__DEFAULT_SCOPE__/webapp.video-detail/itemInfo/itemStruct";
    let photo = "/__DEFAULT_SCOPE__/webapp.photo-detail/itemInfo/itemStruct";
    let sound = "/__DEFAULT_SCOPE__/webapp.music-detail/musicInfo/music/playUrl";
    for (path, kind) in [
        (format!("{item}/music/playUrl"), MediaKind::Sound),
        (format!("{photo}/music/playUrl"), MediaKind::Sound),
        (sound.into(), MediaKind::Sound),
        (format!("{item}/video/playAddr"), MediaKind::Video),
        (
            format!("{item}/video/PlayAddrStruct/UrlList"),
            MediaKind::Video,
        ),
        (
            format!("{item}/video/bitrateInfo/0/PlayAddr/UrlList"),
            MediaKind::Video,
        ),
    ] {
        if (mode == SourceMode::SoundOnly && matches!(kind, MediaKind::Video))
            || (mode == SourceMode::VideoOnly && matches!(kind, MediaKind::Sound))
        {
            continue;
        }
        if let Some(expected) = requested_sound {
            if matches!(kind, MediaKind::Video)
                || data
                    .pointer(&path.replace("/playUrl", "/id"))
                    .and_then(Value::as_str)
                    != Some(expected)
            {
                continue;
            }
        }
        let Some(candidate) = data.pointer(&path) else {
            continue;
        };
        let urls: Vec<&str> = if let Some(url) = candidate.as_str() {
            vec![url]
        } else {
            candidate
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .take(4)
                .collect()
        };
        for raw in urls {
            let Some(url) = Url::parse(raw).ok().filter(media_allowed) else {
                continue;
            };
            let request = client.get(url.clone()).header("Referer", referer.as_str());
            let bytes = request
                .send()
                .ok()
                .and_then(|response| read(response, MEDIA_LIMIT).ok())
                .filter(|bytes| {
                    !bytes.is_empty()
                        && (!matches!(kind, MediaKind::Video) || bytes.get(4..8) == Some(b"ftyp"))
                });
            let bytes = bytes.or_else(|| {
                if matches!(kind, MediaKind::Video) && url.host_str() == Some("www.tiktok.com") {
                    fetch_with_system_curl(&url, Some(&referer), MEDIA_LIMIT)
                        .filter(|bytes| bytes.get(4..8) == Some(b"ftyp"))
                } else {
                    None
                }
            });
            if let Some(bytes) = bytes {
                let (title, artist) = if matches!(kind, MediaKind::Sound) {
                    let base = path.trim_end_matches("/playUrl");
                    (
                        field(&data, &format!("{base}/title")),
                        field(&data, &format!("{base}/authorName")),
                    )
                } else {
                    (
                        field(&data, &format!("{item}/desc")),
                        field(&data, &format!("{item}/author/nickname")),
                    )
                };
                let mut canonical = referer.clone();
                canonical.set_query(None);
                canonical.set_fragment(None);
                return Ok(Media {
                    bytes,
                    kind,
                    title,
                    artist,
                    url: canonical.into(),
                });
            }
        }
    }
    Err(tr!(
        "No playable audio is available for this link.",
        "TikTok không cung cấp nguồn phát khả dụng cho link này."
    )
    .into())
}

fn field(data: &Value, path: &str) -> Option<String> {
    let value = data.pointer(path)?.as_str()?.trim();
    (!value.is_empty()).then(|| value.chars().take(180).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires internet and current public availability"]
    fn resolves_and_decodes_public_sound() {
        let url = std::env::var("TIKTOK_TEST_URL").expect("set TIKTOK_TEST_URL");
        let bytes = load_media(&url, SourceMode::PreferSound)
            .expect("public media")
            .bytes;
        let mut decoder =
            rodio::Decoder::try_from(std::io::Cursor::new(bytes)).expect("MP3 or MP4");
        assert!(decoder.next().is_some());
    }

    #[test]
    fn reads_embedded_json() {
        let html = "<script id=\"__UNIVERSAL_DATA_FOR_REHYDRATION__\" type=\"application/json\">{\"id\":42}</script>";
        assert_eq!(metadata(html).unwrap()["id"], 42);
    }

    #[test]
    fn restricts_media_and_post_hosts() {
        assert!(media_allowed(
            &Url::parse("https://v16.tiktokcdn.com/audio").unwrap()
        ));
        for raw in [
            "https://not-tiktokcdn.com/audio",
            "https://tiktok.com.example.org/audio",
            "http://tiktok.com/audio",
        ] {
            let url = Url::parse(raw).unwrap();
            assert!(!media_allowed(&url));
            assert!(!page_allowed(&url));
        }
    }
}
