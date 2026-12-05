use crate::language::tr;

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

use crate::{
    audio::{Audio, Event, Input},
    catalog::{self, SourceMode},
    discovery::{self, Preview, Region},
    library::{self, Quality, SaveRequest, Saved},
};

struct Track {
    url: String,
    title: String,
    mode: SourceMode,
    saved: Option<PathBuf>,
    preview: Option<Preview>,
}

#[derive(Clone, PartialEq, Eq)]
enum View {
    Trending,
    Favorites,
    Playlist(String),
}

pub struct Removal {
    path: PathBuf,
    album: Option<String>,
}

impl Removal {
    pub fn label(&self) -> &'static str {
        if self.album.is_some() {
            tr!("Remove from album", "Xoá khỏi album")
        } else {
            tr!("Remove from library", "Xoá khỏi thư viện")
        }
    }
}

struct LibraryState {
    view: View,
    rows: Vec<Saved>,
    saving: bool,
    sender: mpsc::Sender<catalog::Result<Saved>>,
    results: mpsc::Receiver<catalog::Result<Saved>>,
    last_write: Instant,
}

impl LibraryState {
    fn new() -> Self {
        let (sender, results) = mpsc::channel();
        Self {
            view: View::Favorites,
            rows: Vec::new(),
            saving: false,
            sender,
            results,
            last_write: Instant::now(),
        }
    }

    fn refresh(&mut self) {
        self.rows = library::list()
            .into_iter()
            .filter(|track| match &self.view {
                View::Playlist(name) => track.playlists.contains(name),
                _ => true,
            })
            .collect();
    }
}

#[derive(Default)]
struct Trending {
    region: Region,
    rows: Vec<Preview>,
    request: Option<mpsc::Receiver<catalog::Result<Vec<Preview>>>>,
    error: Option<String>,
}

#[derive(Clone, Copy, serde::Deserialize, serde::Serialize)]
#[serde(default)]
struct Preferences {
    volume: u8,
    unmuted_volume: u8,
    pause_when_hidden: bool,
    region: Region,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            volume: 100,
            unmuted_volume: 70,
            pause_when_hidden: false,
            region: Region::Vietnam,
        }
    }
}

fn preferences_path() -> Option<PathBuf> {
    Some(crate::language::settings_dir()?.join("player.json"))
}

pub fn playback_time(position: Option<u64>, duration: Option<u64>) -> String {
    let format_time = |time: u64| {
        let seconds = time / 1000;
        format!("{}:{:02}", seconds / 60, seconds % 60)
    };
    match (position, duration) {
        (Some(position), Some(duration)) => {
            format!("{} / {}", format_time(position), format_time(duration))
        }
        (Some(position), None) => format_time(position),
        _ => "–:––".into(),
    }
}

pub struct Model {
    preferences: Cell<Preferences>,
    sleep_deadline: Cell<Option<Instant>>,
    queue: RefCell<VecDeque<Track>>,
    batch: RefCell<Option<mpsc::Receiver<catalog::Result<library::PreparedAlbum>>>>,
    trending: RefCell<Trending>,
    pub audio: Audio,
    track: RefCell<Option<Track>>,
    library: RefCell<LibraryState>,
}

impl Model {
    pub fn new() -> Self {
        let mut library = LibraryState::new();
        library.refresh();
        let preferences: Preferences = preferences_path()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let audio = Audio::new();
        audio.set_volume(preferences.volume);
        Self {
            preferences: Cell::new(preferences),
            sleep_deadline: Cell::new(None),
            queue: RefCell::default(),
            batch: RefCell::default(),
            trending: RefCell::default(),
            audio,
            track: RefCell::new(None),
            library: RefCell::new(library),
        }
    }

    fn save_preferences(&self, preferences: Preferences) {
        self.preferences.set(preferences);
        let _ = (|| -> Option<()> {
            let path = preferences_path()?;
            let parent = path.parent()?;
            std::fs::create_dir_all(parent).ok()?;
            let file = tempfile::NamedTempFile::new_in(parent).ok()?;
            serde_json::to_writer(file.as_file(), &preferences).ok()?;
            file.persist(path).ok()?;
            Some(())
        })();
    }

    pub fn volume(&self) -> u8 {
        self.preferences.get().volume.min(100)
    }

    pub fn set_volume(&self, volume: u8) {
        let volume = volume.min(100);
        let current = self.preferences.get();
        if current.volume == volume {
            return;
        }
        self.audio.set_volume(volume);
        self.save_preferences(Preferences {
            volume,
            unmuted_volume: if volume > 0 {
                volume
            } else {
                current.volume.clamp(1, 100)
            },
            ..current
        });
    }

    pub fn toggle_mute(&self) {
        self.set_volume(if self.volume() == 0 {
            self.preferences.get().unmuted_volume.clamp(1, 100)
        } else {
            0
        });
    }

    pub fn pause_when_hidden(&self) -> bool {
        self.preferences.get().pause_when_hidden
    }

    pub fn toggle_pause_when_hidden(&self) {
        self.save_preferences(Preferences {
            pause_when_hidden: !self.pause_when_hidden(),
            ..self.preferences.get()
        });
    }

    pub fn window_hidden(&self) {
        if self.pause_when_hidden() {
            self.audio.set_playing(false);
        }
    }

    pub fn sleep_after(&self, minutes: u64) {
        self.sleep_deadline
            .set((minutes > 0).then(|| Instant::now() + Duration::from_secs(minutes * 60)));
    }

    pub fn poll_sleep_timer(&self) -> bool {
        if self
            .sleep_deadline
            .get()
            .is_some_and(|time| Instant::now() >= time)
        {
            self.sleep_deadline.set(None);
            self.audio.set_playing(false);
            true
        } else {
            false
        }
    }

    pub fn region(&self) -> Region {
        self.preferences.get().region
    }

    pub fn show_trending(&self, region: Region) {
        self.remember_position(true);
        if self.region() != region {
            self.save_preferences(Preferences {
                region,
                ..self.preferences.get()
            });
        }
        self.library.borrow_mut().view = View::Trending;
        let mut trending = self.trending.borrow_mut();
        if trending.region != region {
            trending.region = region;
            trending.rows.clear();
        } else if trending.request.is_some() {
            return;
        }
        trending.error = None;
        let (send, receive) = mpsc::channel();
        trending.request = Some(receive);
        std::thread::spawn(move || {
            let _ = send.send(discovery::trending_previews(region));
        });
    }

    pub fn poll_trending(&self) -> bool {
        let mut trending = self.trending.borrow_mut();
        let result = match trending.request.as_ref().map(|request| request.try_recv()) {
            Some(Ok(result)) => result,
            Some(Err(mpsc::TryRecvError::Disconnected)) => Err(tr!(
                "Trending previews unavailable.",
                "Chưa tải được nhạc thịnh hành."
            )
            .into()),
            _ => return false,
        };
        trending.request = None;
        match result {
            Ok(rows) => trending.rows = rows,
            Err(error) => trending.error = Some(error),
        }
        self.is_trending()
    }

    pub fn is_trending(&self) -> bool {
        self.library.borrow().view == View::Trending
    }

    pub fn heading(&self) -> String {
        if self.is_trending() {
            let trending = self.trending.borrow();
            if trending.request.is_some() {
                return format!(
                    "{} · {}",
                    trending.region.title(),
                    tr!("Loading previews…", "Đang tải đoạn nghe thử…")
                );
            }
            if let Some(error) = &trending.error {
                return error.clone();
            }
            return format!(
                "{} {} · {}",
                trending.rows.len(),
                tr!("previews", "đoạn nghe thử"),
                trending.region.chart_label()
            );
        }
        format!(
            "{} {}",
            self.library.borrow().rows.len(),
            tr!("saved tracks", "bài đã lưu")
        )
    }

    pub fn preview_detail(&self, index: usize) -> Option<String> {
        if !self.is_trending() {
            return None;
        }
        let rows = self.trending.borrow();
        let preview = rows.rows.get(index)?;
        Some(format!("{} · {}", preview.source_name, preview.creator))
    }

    pub fn rows(&self) -> Vec<String> {
        if self.is_trending() {
            return self
                .trending
                .borrow()
                .rows
                .iter()
                .map(|track| {
                    format!(
                        "{:02}    {}  ·  {}{}",
                        track.rank,
                        track.title,
                        track.artist,
                        if track.creator != track.artist && !track.creator.is_empty() {
                            format!("  ·  {} {}", tr!("Sound by", "Sound của"), track.creator)
                        } else {
                            String::new()
                        }
                    )
                })
                .collect();
        }
        let library = self.library.borrow();
        library
            .rows
            .iter()
            .enumerate()
            .map(|(index, track)| {
                let position = track.position_ms / 1000;
                let mut title = format!("{:02}    {}", index + 1, track.title);
                if !track.artist.is_empty() {
                    title.push_str(&format!("  ·  {}", track.artist));
                }
                if position > 0 {
                    title.push_str(&format!("  ·  {}:{:02}", position / 60, position % 60));
                }
                title
            })
            .collect()
    }

    pub fn current_index(&self) -> Option<usize> {
        let track = self.track.borrow();
        let track = track.as_ref()?;
        if self.is_trending() {
            let preview = track.preview.as_ref()?;
            return self
                .trending
                .borrow()
                .rows
                .iter()
                .position(|row| row.page == preview.page);
        }
        let path = track.saved.as_ref()?;
        self.library
            .borrow()
            .rows
            .iter()
            .position(|item| item.path() == *path)
    }

    pub fn play_link(&self, url: String) {
        self.start(Track {
            mode: SourceMode::PreferSound,
            saved: None,
            preview: None,
            url,
            title: tr!("TikTok link", "Link TikTok").into(),
        });
    }

    pub fn retry(&self) {
        if let Some(track) = &*self.track.borrow() {
            self.play_track(track, false);
        }
    }

    pub fn step(&self, selected: Option<usize>, offset: isize) -> Option<usize> {
        if offset == 1 && self.play_queued() {
            return self.current_index();
        }
        let index = self
            .current_index()
            .or(selected)?
            .checked_add_signed(offset)?;
        self.play_rank(index).then_some(index)
    }

    pub fn next_status(&self, select: impl FnOnce(usize)) -> Option<String> {
        match self.audio.next_event()? {
            Event::Status(message) => {
                let track = self.track.borrow();
                Some(match track.as_ref() {
                    Some(track) => format!("{}  ·  {message}", track.title),
                    None => message,
                })
            }
            Event::Finished => {
                self.remember_position(true);
                if self.play_queued() {
                    if let Some(index) = self.current_index() {
                        select(index);
                    }
                    return Some(
                        tr!("Opening queued track…", "Đang mở bài trong hàng đợi…").into(),
                    );
                }
                if let Some(index) = self.current_index() {
                    let next = index + 1;
                    if self.play_rank(next) {
                        select(next);
                        return Some(tr!("Loading next track…", "Đang mở bài tiếp theo…").into());
                    }
                }
                Some(tr!("Playback finished", "Đã phát xong").into())
            }
        }
    }

    fn track_at(&self, index: usize) -> Option<Track> {
        if self.is_trending() {
            let preview = self.trending.borrow().rows.get(index)?.clone();
            return Some(Track {
                url: preview.page.clone(),
                title: preview.title.clone(),
                mode: SourceMode::SoundOnly,
                saved: None,
                preview: Some(preview),
            });
        }
        let library = self.library.borrow();
        let saved = library.rows.get(index)?;
        Some(Track {
            url: saved.url.clone(),
            title: saved.title.clone(),
            mode: SourceMode::PreferSound,
            saved: Some(saved.path()),
            preview: None,
        })
    }

    pub fn play_rank(&self, index: usize) -> bool {
        let Some(track) = self.track_at(index) else {
            return false;
        };
        self.start(track);
        true
    }

    pub fn enqueue(&self, index: usize) -> bool {
        self.track_at(index)
            .is_some_and(|track| self.push_queue(track))
    }

    pub fn enqueue_link(&self, url: String) -> bool {
        if !url::Url::parse(&url).is_ok_and(|url| catalog::page_allowed(&url)) {
            return false;
        }
        self.push_queue(Track {
            url,
            title: tr!("TikTok link", "Link TikTok").into(),
            mode: SourceMode::PreferSound,
            saved: None,
            preview: None,
        })
    }

    fn push_queue(&self, track: Track) -> bool {
        let mut queue = self.queue.borrow_mut();
        if queue.len() >= 100 {
            return false;
        }
        queue.push_back(track);
        true
    }

    fn play_queued(&self) -> bool {
        let track = self.queue.borrow_mut().pop_front();
        if let Some(track) = track {
            self.start(track);
            true
        } else {
            false
        }
    }

    pub fn prepare_album(&self, name: &str, links: &str) -> &'static str {
        let mut batch = self.batch.borrow_mut();
        if batch.is_some() {
            return tr!("An import is in progress…", "Đang nhập album…");
        }
        let name: String = name.trim().chars().take(80).collect();
        *batch = library::prepare_album(name, links);
        if batch.is_some() {
            tr!(
                "Checking links and preparing audio…",
                "Đang kiểm tra link và chuẩn bị âm thanh…"
            )
        } else {
            tr!(
                "Enter an album name and valid TikTok links.",
                "Nhập tên album và các link TikTok hợp lệ."
            )
        }
    }

    pub fn reload_library(&self) {
        self.library.borrow_mut().refresh();
    }

    pub fn removal_at(&self, index: usize) -> Option<Removal> {
        let state = self.library.borrow();
        let album = match &state.view {
            View::Trending => return None,
            View::Favorites => None,
            View::Playlist(name) => Some(name.clone()),
        };
        Some(Removal {
            path: state.rows.get(index)?.path(),
            album,
        })
    }

    pub fn remove_track(&self, removal: Removal) -> &'static str {
        if library::remove(&removal.path, removal.album.as_deref()).is_err() {
            return tr!("Could not remove the track.", "Không xoá được bài.");
        }
        if removal.album.is_none() {
            self.queue
                .borrow_mut()
                .retain(|track| track.saved.as_ref() != Some(&removal.path));
            let mut current = self.track.borrow_mut();
            if current.as_ref().and_then(|track| track.saved.as_ref()) == Some(&removal.path) {
                self.audio.stop();
                current.take();
            }
        }
        self.reload_library();
        if removal.album.is_some() {
            tr!("Removed from album.", "Đã xoá khỏi album.")
        } else {
            tr!("Removed from library.", "Đã xoá khỏi thư viện.")
        }
    }

    pub fn poll_album(&self) -> Option<catalog::Result<library::PreparedAlbum>> {
        let mut batch = self.batch.borrow_mut();
        let result = match batch.as_ref()?.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err(tr!("Album import failed.", "Nhập album thất bại.").into())
            }
        };
        batch.take();
        Some(result)
    }

    pub fn queue_len(&self) -> usize {
        self.queue.borrow().len()
    }

    pub fn queue_titles(&self) -> Vec<String> {
        self.queue
            .borrow()
            .iter()
            .map(|track| track.title.clone())
            .collect()
    }

    pub fn play_queue_item(&self, index: usize) -> bool {
        let track = self.queue.borrow_mut().remove(index);
        if let Some(track) = track {
            self.start(track);
            true
        } else {
            false
        }
    }

    pub fn clear_queue(&self) {
        self.queue.borrow_mut().clear();
    }

    fn start(&self, track: Track) {
        self.remember_position(true);
        self.play_track(&track, true);
        self.track.replace(Some(track));
    }

    fn play_track(&self, track: &Track, resume: bool) {
        if let Some(path) = &track.saved {
            let position = if resume {
                library::saved_at(path).map_or(0, |item| item.position_ms)
            } else {
                0
            };
            self.audio.play(Input::Local(path.clone()), position);
        } else if let Some(preview) = &track.preview {
            self.audio
                .play(Input::Preview(Box::new(preview.clone())), 0);
        } else {
            self.audio
                .play(Input::Online(track.url.clone(), track.mode), 0);
        }
    }

    pub fn show_favorites(&self) {
        self.playlist("");
    }

    #[cfg(target_os = "macos")]
    pub fn view_index(&self) -> usize {
        match &self.library.borrow().view {
            View::Favorites => 0,
            View::Playlist(_) => 1,
            View::Trending => 2,
        }
    }

    pub fn view_title(&self) -> String {
        match &self.library.borrow().view {
            View::Favorites => tr!("Favorites", "Yêu thích").into(),
            View::Playlist(name) => name.clone(),
            View::Trending => tr!("Trending previews", "Nghe thử thịnh hành").into(),
        }
    }

    pub fn playlist(&self, name: &str) {
        self.remember_position(true);
        let mut state = self.library.borrow_mut();
        state.view = if name.trim().is_empty() {
            View::Favorites
        } else {
            View::Playlist(name.trim().chars().take(80).collect())
        };
        state.refresh();
    }

    pub fn play_video(&self, url: String) {
        self.start(Track {
            url,
            title: tr!("Video mix", "Âm thanh video").into(),
            mode: SourceMode::VideoOnly,
            saved: None,
            preview: None,
        });
    }

    #[cfg(target_os = "macos")]
    pub fn save_link(&self, playlist: &str, link: &str) -> &'static str {
        let url = link.trim();
        if url.len() > 2048 || !url::Url::parse(url).is_ok_and(|url| catalog::page_allowed(&url)) {
            return tr!(
                "Paste a valid TikTok link first.",
                "Hãy dán link TikTok hợp lệ."
            );
        }
        self.save_track(
            playlist,
            &Track {
                url: url.into(),
                title: tr!("TikTok link", "Link TikTok").into(),
                mode: SourceMode::PreferSound,
                saved: None,
                preview: None,
            },
            SourceMode::PreferSound,
            Quality::Original,
        )
    }

    #[cfg(target_os = "macos")]
    pub fn selected_url(&self, index: usize) -> Option<String> {
        let url = if self.is_trending() {
            self.trending.borrow().rows.get(index)?.page.clone()
        } else {
            self.library.borrow().rows.get(index)?.url.clone()
        };
        url::Url::parse(&url)
            .is_ok_and(|url| catalog::page_allowed(&url))
            .then_some(url)
    }

    pub fn save(
        &self,
        playlist: &str,
        draft_link: &str,
        mode: SourceMode,
        quality: Quality,
    ) -> &'static str {
        let fallback = Track {
            url: draft_link.trim().into(),
            title: tr!("TikTok link", "Link TikTok").into(),
            mode,
            saved: None,
            preview: None,
        };
        let active = self.track.borrow();
        let Some(track) = active.as_ref().or_else(|| {
            (!fallback.url.is_empty() && fallback.url.len() <= 2048).then_some(&fallback)
        }) else {
            return tr!(
                "Paste a link or play a track first.",
                "Hãy dán link hoặc phát một bài trước."
            );
        };
        self.save_track(playlist, track, mode, quality)
    }

    fn save_track(
        &self,
        playlist: &str,
        track: &Track,
        mode: SourceMode,
        quality: Quality,
    ) -> &'static str {
        let mut state = self.library.borrow_mut();
        if state.saving {
            return tr!("A save is already in progress.", "Đang lưu một bài khác.");
        }
        let playlist: String = playlist.trim().chars().take(80).collect();
        let local = track.saved.as_deref().and_then(library::saved_at);
        if let Some(mut saved) = local
            .clone()
            .filter(|_| matches!(quality, Quality::Original))
        {
            if playlist.is_empty() || saved.playlists.contains(&playlist) {
                return tr!("Already saved.", "Bài này đã được lưu.");
            }
            saved.playlists.push(playlist);
            if saved.persist().is_err() {
                return tr!(
                    "Could not update the playlist.",
                    "Không cập nhật được playlist."
                );
            }
            state.refresh();
            return tr!("Added to playlist.", "Đã thêm vào playlist.");
        }
        let saving = if playlist.is_empty() {
            tr!("Saving to Favorites…", "Đang lưu vào Yêu thích…")
        } else {
            tr!("Saving to album…", "Đang lưu vào album…")
        };
        state.saving = true;
        library::save_in_background(
            SaveRequest {
                url: track.url.clone(),
                title: track.title.clone(),
                playlist,
                mode: if mode == SourceMode::PreferSound {
                    track.mode
                } else {
                    mode
                },
                quality,
                local,
                preview: (mode != SourceMode::VideoOnly)
                    .then(|| track.preview.clone())
                    .flatten(),
            },
            state.sender.clone(),
        );
        saving
    }

    pub fn poll_library(&self) -> Option<(String, bool)> {
        self.remember_position(false);
        let mut state = self.library.borrow_mut();
        let result = state.results.try_recv().ok()?;
        state.saving = false;
        let update_rows = result.is_ok();
        if update_rows {
            state.refresh();
        }
        Some((
            match result {
                Ok(saved) => format!(
                    "{} · {}",
                    saved
                        .playlists
                        .last()
                        .map(String::as_str)
                        .unwrap_or(tr!("Favorites", "Yêu thích")),
                    saved.title
                ),
                Err(error) => error,
            },
            update_rows,
        ))
    }

    pub fn now_playing(&self) -> Option<(String, u64, bool)> {
        let track = self.track.borrow();
        let title = track.as_ref()?.title.clone();
        let (position, playing, ready) = self.audio.playback()?;
        ready.then_some((title, position, playing))
    }

    pub fn remember_position(&self, flush: bool) {
        let track = self.track.borrow();
        let Some(path) = track.as_ref().and_then(|track| track.saved.as_ref()) else {
            return;
        };
        let mut state = self.library.borrow_mut();
        if !flush && state.last_write.elapsed() < Duration::from_secs(5) {
            return;
        }
        state.last_write = Instant::now();
        let Some((position, _, _)) = self.audio.playback() else {
            return;
        };
        if let Some(mut saved) = library::saved_at(path) {
            if saved.position_ms != position {
                let _ = saved.remember(position);
                if let Some(row) = state.rows.iter_mut().find(|row| row.path() == *path) {
                    row.position_ms = position;
                }
            }
        }
    }
}
