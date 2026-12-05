use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::{
    catalog::{self, MediaKind, SourceMode},
    language::tr,
};

#[derive(Clone, Copy)]
pub enum Quality {
    Original,
    Mp3,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Saved {
    pub title: String,
    pub artist: String,
    pub url: String,
    pub playlists: Vec<String>,
    pub filename: String,
    pub position_ms: u64,
    pub touched: u64,
    #[serde(skip)]
    pub directory: PathBuf,
}

impl Saved {
    pub fn path(&self) -> PathBuf {
        self.directory.join(&self.filename)
    }

    pub fn persist(&self) -> std::io::Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(&self.directory)?;
        serde_json::to_writer(file.as_file_mut(), self)?;
        file.as_file().sync_all()?;
        file.persist(self.directory.join("track.json"))?;
        Ok(())
    }

    pub fn remember(&mut self, milliseconds: u64) -> std::io::Result<()> {
        self.position_ms = milliseconds;
        self.touched = epoch();
        self.persist()
    }
}

fn epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub fn root() -> Option<PathBuf> {
    Some(crate::language::settings_dir()?.join("Library"))
}

pub fn playlists() -> Vec<String> {
    list()
        .into_iter()
        .flat_map(|track| track.playlists)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

pub fn saved_at(path: &Path) -> Option<Saved> {
    let directory = path.parent()?;
    let saved = read_metadata(directory)?;
    (saved.path() == path).then_some(saved)
}

pub fn remove(path: &Path, album: Option<&str>) -> io::Result<()> {
    let mut saved = saved_at(path)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Track is no longer saved"))?;
    if let Some(album) = album {
        saved.playlists.retain(|name| name != album);
        return saved.persist();
    }
    let root = root().filter(|root| saved.directory.parent() == Some(root.as_path()));
    let root = root.ok_or_else(|| io::Error::other("Track is outside the library"))?;
    let trash = root.join(".Trash");
    fs::create_dir_all(&trash)?;
    let entry = tempfile::Builder::new()
        .prefix("track-")
        .tempdir_in(trash)?;
    fs::rename(saved.directory, entry.path().join("track"))?;
    let _ = entry.keep();
    Ok(())
}

fn read_metadata(directory: &Path) -> Option<Saved> {
    let metadata = File::open(directory.join("track.json")).ok()?;
    let mut record: Saved = serde_json::from_reader(metadata.take(64 * 1024)).ok()?;
    const FILES: &[&str] = &["audio.mp3", "audio.m4a", "source.mp4"];
    if !FILES.contains(&record.filename.as_str()) {
        return None;
    }
    record.directory = directory.into();
    record.path().is_file().then_some(record)
}

pub fn list() -> Vec<Saved> {
    let Some(root) = root() else {
        return Vec::new();
    };
    let Ok(dirs) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut records: Vec<Saved> = dirs
        .filter_map(|entry| {
            let entry = entry.ok()?;
            if !entry.file_type().ok()?.is_dir() {
                return None;
            }
            read_metadata(&entry.path())
        })
        .collect();
    records.sort_by(|a, b| {
        b.touched
            .cmp(&a.touched)
            .then_with(|| a.title.cmp(&b.title))
    });
    records
}

pub struct SaveRequest {
    pub url: String,
    pub title: String,
    pub playlist: String,
    pub mode: SourceMode,
    pub quality: Quality,
    pub local: Option<Saved>,
    pub preview: Option<crate::discovery::Preview>,
}

pub fn save_in_background(request: SaveRequest, done: mpsc::Sender<catalog::Result<Saved>>) {
    std::thread::spawn(move || {
        let _ = done.send(save(request));
    });
}

fn save(request: SaveRequest) -> catalog::Result<Saved> {
    let root = root().ok_or_else(|| fs_error(std::io::Error::other("No library folder")))?;
    save_at(&root, request)
}

fn save_at(root: &Path, request: SaveRequest) -> catalog::Result<Saved> {
    fs::create_dir_all(root).map_err(fs_error)?;
    let mut media = if let Some(saved) = request.local {
        const LIMIT: u64 = 96 * 1024 * 1024;
        let file = File::open(saved.path()).map_err(fs_error)?;
        if file.metadata().map_err(fs_error)?.len() > LIMIT {
            return Err(tr!("Saved audio is too large.", "Tệp đã lưu quá lớn.").into());
        }
        catalog::Media {
            file,
            kind: if saved.filename == "source.mp4" {
                MediaKind::Video
            } else {
                MediaKind::Sound
            },
            title: Some(saved.title),
            artist: Some(saved.artist),
            url: saved.url,
        }
    } else if let Some(preview) = request.preview {
        catalog::load_preview(&preview)?
    } else {
        catalog::load_media(&request.url, request.mode)?
    };
    let directory = tempfile::Builder::new()
        .prefix("track-")
        .tempdir_in(root)
        .map_err(fs_error)?;
    let filename = store_audio(
        directory.path(),
        &mut media.file,
        request.quality,
        media.kind,
    )?;
    let mut saved = Saved {
        title: media
            .title
            .filter(|title| !title.trim().is_empty())
            .unwrap_or(request.title),
        artist: media.artist.unwrap_or_default(),
        url: media.url,
        playlists: if request.playlist.is_empty() {
            Vec::new()
        } else {
            vec![request.playlist]
        },
        filename: filename.into(),
        position_ms: 0,
        touched: epoch(),
        directory: directory.path().to_owned(),
    };
    saved.persist().map_err(fs_error)?;
    saved.directory = directory.keep();
    Ok(saved)
}

pub struct PreparedAlbum {
    _staging: tempfile::TempDir,
    pub tracks: Vec<Saved>,
    pub skipped: usize,
}

fn album_links(input: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    input
        .split_whitespace()
        .filter_map(|word| {
            let word = word.trim_matches(['<', '>', ',', ';', '"']);
            if word.len() > 2048 {
                return None;
            }
            let mut url = url::Url::parse(word)
                .ok()
                .filter(crate::catalog::page_allowed)?;
            url.set_query(None);
            url.set_fragment(None);
            let canonical = url::Url::parse(url.as_str().trim_end_matches('/'))
                .ok()?
                .to_string();
            seen.insert(canonical.clone()).then_some(canonical)
        })
        .take(25)
        .collect()
}

pub fn prepare_album(
    playlist: String,
    input: &str,
) -> Option<mpsc::Receiver<catalog::Result<PreparedAlbum>>> {
    let links = album_links(input);
    if playlist.trim().is_empty() || links.is_empty() {
        return None;
    }
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let result = (|| {
            let root =
                root().ok_or_else(|| fs_error(std::io::Error::other("No library folder")))?;
            let parent = root
                .parent()
                .ok_or_else(|| fs_error(std::io::Error::other("No staging folder")))?;
            fs::create_dir_all(parent).map_err(fs_error)?;
            let staging = tempfile::Builder::new()
                .prefix(".album-")
                .tempdir_in(parent)
                .map_err(fs_error)?;
            let mut tracks = Vec::new();
            let mut canonical = std::collections::HashSet::new();
            let mut skipped = 0;
            for link in links {
                match save_at(
                    staging.path(),
                    SaveRequest {
                        url: link,
                        title: tr!("TikTok sound", "Âm thanh TikTok").into(),
                        playlist: playlist.clone(),
                        mode: SourceMode::PreferSound,
                        quality: Quality::Original,
                        local: None,
                        preview: None,
                    },
                ) {
                    Ok(saved)
                        if File::open(saved.path())
                            .ok()
                            .and_then(|file| rodio::Decoder::try_from(file).ok())
                            .is_some_and(|mut decoder| decoder.next().is_some())
                            && canonical.insert(saved.url.clone()) =>
                    {
                        tracks.push(saved)
                    }
                    _ => skipped += 1,
                }
            }
            Ok(PreparedAlbum {
                _staging: staging,
                tracks,
                skipped,
            })
        })();
        let _ = send.send(result);
    });
    Some(receive)
}

impl PreparedAlbum {
    pub fn review_text(&self) -> String {
        self.tracks
            .iter()
            .enumerate()
            .map(|(index, track)| {
                format!("{}: {}", index + 1, track.title.replace(['\n', '\r'], " "))
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn save_review(self, review: &str) -> String {
        let mut seen = std::collections::HashSet::new();
        let selections = review
            .lines()
            .filter_map(|line| {
                let (number, title) = line.split_once(':')?;
                let index = number.trim().parse::<usize>().ok()?.checked_sub(1)?;
                seen.insert(index)
                    .then_some((index, title.trim().to_owned()))
            })
            .collect();
        let (saved, failed) = self.save(selections);
        format!(
            "{saved} {} · {failed} {}",
            tr!("saved", "bài đã lưu"),
            tr!("failed", "lỗi lưu")
        )
    }

    pub fn save(self, selections: Vec<(usize, String)>) -> (usize, usize) {
        let mut saved = 0;
        let requested = selections.len();
        if let Some(root) = root().filter(|path| fs::create_dir_all(path).is_ok()) {
            let existing = list();
            for (index, title) in selections {
                let Some(track) = self.tracks.get(index) else {
                    continue;
                };
                let Some(name) = track.directory.file_name() else {
                    continue;
                };
                if let Some(mut prior) = existing.iter().find(|item| item.url == track.url).cloned()
                {
                    if prior
                        .playlists
                        .iter()
                        .any(|album| track.playlists.contains(album))
                    {
                        saved += 1;
                        continue;
                    }
                    prior.playlists.extend(track.playlists.clone());
                    if prior.persist().is_ok() {
                        saved += 1;
                    }
                    continue;
                }
                let mut track = track.clone();
                if !title.trim().is_empty() {
                    track.title = title.trim().chars().take(180).collect();
                }
                if track.persist().is_ok() && fs::rename(&track.directory, root.join(name)).is_ok()
                {
                    saved += 1;
                }
            }
        }
        (saved, requested - saved)
    }
}

fn store_audio(
    directory: &Path,
    source: &mut File,
    quality: Quality,
    kind: MediaKind,
) -> catalog::Result<&'static str> {
    let header = catalog::media_header(source).map_err(fs_error)?;
    if catalog::is_mp3(&header) {
        write_media(&directory.join("audio.mp3"), source)?;
        return Ok("audio.mp3");
    }
    let input = directory.join("input.bin");
    write_media(&input, source)?;
    let copy = matches!(quality, Quality::Original);
    let name = if copy { "audio.m4a" } else { "audio.mp3" };
    let converted = transcode(&input, &directory.join(name), copy);
    match converted {
        Ok(()) => {
            fs::remove_file(input).map_err(fs_error)?;
            Ok(name)
        }
        Err(_) if copy && header.get(4..8) == Some(b"ftyp") => {
            let name = if matches!(kind, MediaKind::Video) {
                "source.mp4"
            } else {
                "audio.m4a"
            };
            let incomplete = directory.join("audio.m4a");
            if incomplete.is_file() {
                fs::remove_file(incomplete).map_err(fs_error)?;
            }
            fs::rename(input, directory.join(name)).map_err(fs_error)?;
            Ok(name)
        }
        Err(error) => Err(error),
    }
}

fn write_media(path: &Path, source: &mut File) -> catalog::Result<()> {
    let mut output = File::create(path).map_err(fs_error)?;
    io::copy(source, &mut output).map_err(fs_error)?;
    output.sync_all().map_err(fs_error)
}

fn transcode(input: &Path, destination: &Path, copy: bool) -> catalog::Result<()> {
    let ffmpeg = std::env::var_os("TREND_WAVE_FFMPEG")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let binary = if cfg!(windows) {
                "ffmpeg.exe"
            } else {
                "ffmpeg"
            };
            if let Ok(exe) = std::env::current_exe() {
                let neighbor = exe.with_file_name(binary);
                if neighbor.is_file() {
                    return neighbor;
                }
            }
            #[cfg(target_os = "macos")]
            for directory in ["/opt/homebrew/bin", "/usr/local/bin"] {
                let installed = Path::new(directory).join(binary);
                if installed.is_file() {
                    return installed;
                }
            }
            PathBuf::from(binary)
        });
    let mut command = Command::new(ffmpeg);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
        .args([
            "-nostdin",
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-protocol_whitelist",
            "file",
            "-i",
        ])
        .arg(input)
        .args(["-map", "0:a:0", "-vn", "-sn", "-dn"]);
    if copy {
        command.args(["-c:a", "copy"]);
    } else {
        command.args(["-c:a", "libmp3lame", "-q:a", "0"]);
    }
    let success = command
        .arg(destination)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| {
            tr!(
                "FFmpeg is needed for this export.",
                "Cần FFmpeg để xuất định dạng này."
            )
        })?;
    if !success.success() {
        return Err(tr!(
            "Could not convert this audio.",
            "Không chuyển đổi được âm thanh này."
        )
        .into());
    }
    fs::OpenOptions::new()
        .write(true)
        .open(destination)
        .and_then(|file| file.sync_all())
        .map_err(fs_error)
}

fn fs_error(_: std::io::Error) -> String {
    tr!(
        "Could not write to your library.",
        "Không ghi được vào thư viện của bạn."
    )
    .into()
}

fn open_path(path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    let mut command = Command::new("explorer.exe");
    #[cfg(not(windows))]
    let mut command = Command::new("/usr/bin/open");
    command.arg(path).spawn()?;
    Ok(())
}

pub fn open() -> catalog::Result<()> {
    let directory = root().ok_or_else(|| fs_error(std::io::Error::other("No library folder")))?;
    fs::create_dir_all(&directory).map_err(fs_error)?;
    open_path(&directory).map_err(fs_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn album_links_are_cleaned_and_deduplicated() {
        let link = "https://www.tiktok.com/@creator/photo/7708212452827204884";
        let batch = format!("{link}?share=1\n{link}/#preview\nhttps://example.com/video/123");
        assert_eq!(album_links(&batch), [link]);
    }

    #[test]
    fn keeps_original_mp3_exactly() {
        let temp = tempfile::tempdir().unwrap();
        let bytes = b"ID3mock";
        let input = temp.path().join("fixture");
        fs::write(&input, bytes).unwrap();
        let mut source = File::open(input).unwrap();
        let file = store_audio(
            temp.path(),
            &mut source,
            Quality::Original,
            MediaKind::Sound,
        )
        .unwrap();
        assert_eq!(fs::read(temp.path().join(file)).unwrap(), bytes);
    }

    #[test]
    #[ignore = "requires an accessible public TikTok link"]
    fn saves_public_audio_to_offline_library() {
        let temp = tempfile::tempdir().unwrap();
        let url = std::env::var("TIKTOK_TEST_URL").unwrap();
        let mut track = save_at(
            temp.path(),
            SaveRequest {
                url,
                title: "Fixture".into(),
                playlist: "Test mix".into(),
                mode: SourceMode::PreferSound,
                quality: Quality::Original,
                local: None,
                preview: None,
            },
        )
        .unwrap();
        assert_eq!(track.playlists, ["Test mix"]);
        let mut decoder = rodio::Decoder::try_from(File::open(track.path()).unwrap()).unwrap();
        assert!(decoder.next().is_some());
        track.remember(1500).unwrap();
        let metadata = File::open(track.directory.join("track.json")).unwrap();
        let stored: Saved = serde_json::from_reader(metadata).unwrap();
        assert_eq!(stored.position_ms, 1500);
    }

    #[test]
    #[ignore = "requires FFmpeg and a playable public video"]
    fn saves_public_video_edit_as_mp3() {
        let root = tempfile::tempdir().unwrap();
        let input = std::env::var("TIKTOK_TEST_URL").unwrap();
        let track = save_at(
            root.path(),
            SaveRequest {
                url: input,
                title: "Video mix".into(),
                playlist: String::new(),
                mode: SourceMode::VideoOnly,
                quality: Quality::Mp3,
                local: None,
                preview: None,
            },
        )
        .unwrap();
        assert_eq!(track.filename, "audio.mp3");
        let mut decoder = rodio::Decoder::try_from(File::open(track.path()).unwrap()).unwrap();
        assert!(decoder.next().is_some());
    }

    #[test]
    #[ignore = "requires FFmpeg with libmp3lame"]
    fn exports_decodable_mp3() {
        let temp = tempfile::tempdir().unwrap();
        let input = temp.path().join("sample.wav");
        let mut wav = Vec::new();
        let samples = 4410u32;
        wav.extend(b"RIFF");
        wav.extend((36 + samples * 2).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend(1u16.to_le_bytes());
        wav.extend(1u16.to_le_bytes());
        wav.extend(44100u32.to_le_bytes());
        wav.extend(88200u32.to_le_bytes());
        wav.extend(2u16.to_le_bytes());
        wav.extend(16u16.to_le_bytes());
        wav.extend(b"data");
        wav.extend((samples * 2).to_le_bytes());
        wav.resize(wav.len() + samples as usize * 2, 0);
        fs::write(&input, &wav).unwrap();
        let out = temp.path().join("sample.mp3");
        transcode(&input, &out, false).unwrap();
        let mut decoder = rodio::Decoder::try_from(File::open(out).unwrap()).unwrap();
        assert!(decoder.next().is_some());
    }
}
