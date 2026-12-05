use crate::language::tr;

use std::{
    fs::File,
    io::{self, Read, Seek},
    process::Stdio,
    time::Duration,
};

use reqwest::blocking::{Client, Response};
use serde_json::Value;
use url::Url;

pub type Result<T> = std::result::Result<T, String>;
const PAGE_LIMIT: u64 = 8 * 1024 * 1024;
const MEDIA_LIMIT: u64 = 48 * 1024 * 1024;

fn https(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
}

pub(crate) fn page_allowed(url: &Url) -> bool {
    https(url)
        && matches!(
            url.host_str(),
            Some("www.tiktok.com" | "tiktok.com" | "vm.tiktok.com" | "vt.tiktok.com")
        )
}

pub(crate) fn media_allowed(url: &Url) -> bool {
    https(url)
        && url.host_str().is_some_and(|host| {
            [
                "tiktok.com",
                "tiktokcdn.com",
                "tiktokcdn-us.com",
                "tiktokcdn-eu.com",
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
        .timeout(Duration::from_secs(8))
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
    pub file: File,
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
    let output = curl_read(url, None, PAGE_LIMIT, |input| {
        let mut buffer = Vec::new();
        input.take(PAGE_LIMIT + 1).read_to_end(&mut buffer).ok()?;
        (buffer.len() as u64 <= PAGE_LIMIT).then_some(buffer)
    })?;
    metadata(std::str::from_utf8(&output).ok()?)
}

fn curl_read<T>(
    url: &Url,
    referer: Option<&Url>,
    limit: u64,
    read: impl FnOnce(std::process::ChildStdout) -> Option<T>,
) -> Option<T> {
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
            "6",
            "--max-filesize",
        ])
        .arg(limit.to_string());
    if let Some(referer) = referer {
        command.arg("--referer").arg(referer.as_str());
    }
    let mut child = command
        .arg("--")
        .arg(url.as_str())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let result = child.stdout.take().and_then(read);
    let success = child.wait().ok()?.success();
    result.filter(|_| success)
}

fn spool_media(source: impl Read) -> io::Result<File> {
    let mut file = tempfile::tempfile()?;
    if io::copy(&mut source.take(MEDIA_LIMIT + 1), &mut file)? > MEDIA_LIMIT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Media exceeds the download limit",
        ));
    }
    file.rewind()?;
    Ok(file)
}

pub(crate) fn media_header(file: &mut File) -> io::Result<[u8; 8]> {
    let mut header = [0; 8];
    file.rewind()?;
    // Some media files are shorter than the header.
    let mut read = 0;
    while read < header.len() {
        let size = file.read(&mut header[read..])?;
        if size == 0 {
            break;
        }
        read += size;
    }
    file.rewind()?;
    Ok(header)
}

pub(crate) fn is_mp3(header: &[u8]) -> bool {
    header.starts_with(b"ID3")
        || header
            .get(..2)
            .is_some_and(|bytes| bytes[0] == 0xff && bytes[1] & 0xe6 == 0xe2)
}

fn playable_media(mut file: File, kind: MediaKind) -> Option<File> {
    let header = media_header(&mut file).ok()?;
    let valid =
        header.get(4..8) == Some(b"ftyp") || (!matches!(kind, MediaKind::Video) && is_mp3(&header));
    valid.then_some(file)
}

fn read_media(response: Response, kind: MediaKind) -> Option<File> {
    let file = spool_media(response.error_for_status().ok()?).ok()?;
    playable_media(file, kind)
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

pub(crate) fn public_post_url(raw: &str) -> Option<Url> {
    let mut url = Url::parse(raw).ok().filter(page_allowed)?;
    let (author, id) = url
        .path()
        .trim_end_matches('/')
        .split_once("/video/")
        .or_else(|| url.path().trim_end_matches('/').split_once("/photo/"))?;
    if !author.starts_with("/@")
        || author[2..].is_empty()
        || author[2..].contains('/')
        || !(15..=24).contains(&id.len())
        || !id.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    url.set_query(None);
    url.set_fragment(None);
    Some(url)
}

fn posts_for_sound(id: &str, key: &str) -> Result<Vec<Url>> {
    let response = Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .and_then(|client| {
            client
                .get(format!("https://api.tokconnect.com/v1/sounds/{id}/videos"))
                .query(&[("limit", "3")])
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
    Ok(payload
        .pointer("/data/videos")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|video| video.get("url")?.as_str())
        .filter_map(public_post_url)
        .take(3)
        .collect())
}

pub fn load_preview(preview: &crate::discovery::Preview) -> Result<Media> {
    let unavailable = tr!(
        "This preview is unavailable. Reopen Trending to refresh.",
        "Đoạn nghe thử không khả dụng. Mở lại mục Thịnh hành để tải mới."
    );
    if !media_allowed(&preview.audio) {
        return Err(unavailable.into());
    }
    let response = client(media_allowed)?
        .get(preview.audio.clone())
        .send()
        .map_err(|_| unavailable)?;
    let file = read_media(response, MediaKind::Sound).ok_or(unavailable)?;
    Ok(Media {
        file,
        kind: MediaKind::Sound,
        title: Some(preview.title.clone()),
        artist: Some(preview.artist.clone()),
        url: preview.page.clone(),
    })
}

pub fn load_media(input: &str, mode: SourceMode) -> Result<Media> {
    let mut url = Url::parse(input.trim())
        .map_err(|_| tr!("Enter a complete TikTok link.", "Dán link TikTok đầy đủ."))?;
    if !page_allowed(&url) {
        return Err(tr!(
            "Only HTTPS links from TikTok are supported.",
            "Chỉ hỗ trợ link HTTPS của TikTok."
        )
        .into());
    }
    url.set_query(None);
    url.set_fragment(None);
    let requested_sound = sound_id(url.as_str());
    let result = load_page_audio(url.clone(), requested_sound.as_deref(), mode);
    match (result, requested_sound) {
        (Err(_), Some(id)) if mode != SourceMode::VideoOnly => {
            let mut posts = crate::discovery::public_sound_posts(&url).unwrap_or_default();
            if let Some(key) = std::env::var("TOKCONNECT_API_KEY")
                .ok()
                .filter(|key| !key.trim().is_empty())
            {
                if let Ok(mut found) = posts_for_sound(&id, &key) {
                    // Try the keyed source before public-directory results when configured.
                    found.append(&mut posts);
                    posts = found;
                }
            }
            let mut tried = std::collections::HashSet::new();
            for post in posts
                .into_iter()
                .filter(|post| tried.insert(post.path().to_owned()))
                .take(5)
            {
                if let Ok(mut media) = load_page_audio(post, Some(&id), mode) {
                    media.url = url.into();
                    return Ok(media);
                }
            }
            Err(tr!(
                "TikTok has no playable audio for this sound here. Open it on TikTok or paste a public video link.",
                "Sound này chưa có nguồn phát trong app. Mở trên TikTok hoặc dán link một video công khai."
            ).into())
        }
        (Err(direct_error), None) if is_post_link(&url) => load_post_fallback(url, mode)
            .map_err(|fallback_error| format!("{fallback_error} · {direct_error}")),
        (result, _) => result,
    }
}

fn is_post_link(url: &Url) -> bool {
    public_post_url(url.as_str()).is_some()
        || matches!(url.host_str(), Some("vm.tiktok.com" | "vt.tiktok.com"))
        || url.path().starts_with("/t/")
}

fn load_post_fallback(url: Url, mode: SourceMode) -> Result<Media> {
    let unavailable = tr!(
        "No playable audio was found for this post.",
        "Chưa tìm thấy âm thanh cho bài đăng này."
    );
    // Only the cleaned public URL is sent to the metadata provider.
    let response = Client::builder()
        .timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .and_then(|client| {
            client
                .get("https://www.tikwm.com/api/")
                .query(&[("url", url.as_str())])
                .send()
        })
        .map_err(|_| {
            tr!(
                "The backup source did not respond.",
                "Nguồn dự phòng không phản hồi."
            )
        })?;
    let payload: Value =
        serde_json::from_slice(&read(response, 512 * 1024)?).map_err(|_| unavailable)?;
    let post = payload
        .get("data")
        .filter(|_| payload["code"].as_i64() == Some(0))
        .ok_or(unavailable)?;
    if let Some(canonical) = public_post_url(url.as_str()) {
        let id = canonical
            .path()
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or_default();
        if !matches_sound(&post["id"], id) {
            return Err(unavailable.into());
        }
    }

    let photo = post["images"]
        .as_array()
        .is_some_and(|images| !images.is_empty())
        || url.path().contains("/photo/");
    // A photo post has a soundtrack, even when the user chooses audio from the post itself.
    let candidates = [
        (
            "/music",
            MediaKind::Sound,
            mode != SourceMode::VideoOnly || photo,
        ),
        (
            "/music_info/play",
            MediaKind::Sound,
            mode != SourceMode::VideoOnly || photo,
        ),
        (
            "/play",
            MediaKind::Video,
            mode != SourceMode::SoundOnly && !photo,
        ),
    ];
    let client = client(media_allowed)?;
    for (path, kind, enabled) in candidates {
        if !enabled {
            continue;
        }
        let Some(media_url) = post
            .pointer(path)
            .and_then(Value::as_str)
            .and_then(|raw| Url::parse(raw).ok())
            .filter(media_allowed)
        else {
            continue;
        };
        let file = client
            .get(media_url)
            .header("Referer", url.as_str())
            .send()
            .ok()
            .and_then(|response| read_media(response, kind));
        if let Some(file) = file {
            let (title, artist) = if matches!(kind, MediaKind::Sound) {
                (
                    field(post, "/music_info/title"),
                    field(post, "/music_info/author"),
                )
            } else {
                (field(post, "/title"), field(post, "/author/nickname"))
            };
            return Ok(Media {
                file,
                kind,
                title,
                artist,
                url: url.into(),
            });
        }
    }
    Err(unavailable.into())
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
    let data = metadata(&html)
        .filter(|data| {
            data["__DEFAULT_SCOPE__"].as_object().is_some_and(|scope| {
                [
                    "webapp.video-detail",
                    "webapp.photo-detail",
                    "webapp.music-detail",
                ]
                .iter()
                .any(|key| scope.contains_key(*key))
            })
        })
        .or_else(|| fetch_page_with_system_curl(&referer))
        .ok_or(tr!(
            "TikTok returned no public metadata for this link.",
            "TikTok không trả metadata công khai cho link này."
        ))?;
    let is_photo = referer.path().contains("/photo/");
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
            || (mode == SourceMode::VideoOnly && !is_photo && matches!(kind, MediaKind::Sound))
        {
            continue;
        }
        if let Some(expected) = requested_sound {
            let id_path = if path.starts_with(item) {
                format!("{item}/music/id")
            } else if path.starts_with(photo) {
                format!("{photo}/music/id")
            } else {
                path.replace("/playUrl", "/id")
            };
            if !data
                .pointer(&id_path)
                .is_some_and(|value| matches_sound(value, expected))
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
            let file = request
                .send()
                .ok()
                .and_then(|response| read_media(response, kind));
            let file = file.or_else(|| {
                if matches!(kind, MediaKind::Video) && url.host_str() == Some("www.tiktok.com") {
                    curl_read(&url, Some(&referer), MEDIA_LIMIT, |input| {
                        spool_media(input).ok()
                    })
                    .and_then(|file| playable_media(file, kind))
                } else {
                    None
                }
            });
            if let Some(file) = file {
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
                    file,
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

fn matches_sound(value: &Value, expected: &str) -> bool {
    value.as_str() == Some(expected)
        || value
            .as_u64()
            .is_some_and(|id| expected.parse::<u64>() == Ok(id))
}

fn field(data: &Value, path: &str) -> Option<String> {
    let value = data.pointer(path)?.as_str()?.trim();
    (!value.is_empty()).then(|| value.chars().take(180).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spools_media_from_the_start_and_rejects_oversized_downloads() {
        let file = spool_media(&b"ID3fixture"[..]).unwrap();
        let mut file = playable_media(file, MediaKind::Sound).unwrap();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"ID3fixture");
        let excess = io::repeat(0).take(MEDIA_LIMIT + 1);
        assert_eq!(
            spool_media(excess).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    #[ignore = "requires internet and current public availability"]
    fn resolves_and_decodes_public_sound() {
        let url = std::env::var("TIKTOK_TEST_URL").expect("set TIKTOK_TEST_URL");
        let file = load_media(&url, SourceMode::PreferSound)
            .expect("public media")
            .file;
        let mut decoder = rodio::Decoder::try_from(file).expect("MP3 or MP4");
        assert!(decoder.next().is_some());
    }

    #[test]
    fn reads_embedded_json() {
        let html = "<script id=\"__UNIVERSAL_DATA_FOR_REHYDRATION__\" type=\"application/json\">{\"id\":42}</script>";
        assert_eq!(metadata(html).unwrap()["id"], 42);
    }

    #[test]
    fn uses_exact_sound_identity_for_string_and_numeric_ids() {
        let id = "7462757141536884753";
        assert!(matches_sound(&serde_json::json!(id), id));
        assert!(matches_sound(
            &serde_json::json!(7462757141536884753_u64),
            id
        ));
        assert!(!matches_sound(
            &serde_json::json!(7462757141536884752_u64),
            id
        ));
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
