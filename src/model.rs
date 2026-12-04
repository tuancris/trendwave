use crate::language::tr;

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

use crate::{
    audio::{Audio, Event, Input},
    catalog::{self, Chart, SourceMode},
    discovery,
    library::{self, Quality, SaveRequest, Saved},
};

struct Track {
    url: String,
    title: String,
    from_chart: bool,
    mode: SourceMode,
    saved: Option<PathBuf>,
}

#[derive(Clone, PartialEq, Eq)]
enum View {
    Trending,
    Favorites,
    Playlist(String),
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
            view: View::Trending,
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

pub struct Model {
    pub audio: Audio,
    chart: RefCell<Result<Chart, String>>,
    notice: RefCell<Option<String>>,
    source: Option<PathBuf>,
    fetching: Cell<bool>,
    sender: mpsc::Sender<Result<Chart, String>>,
    updates: mpsc::Receiver<Result<Chart, String>>,
    track: RefCell<Option<Track>>,
    library: RefCell<LibraryState>,
}

impl Model {
    pub fn new() -> Self {
        let (sender, updates) = mpsc::channel();
        let model = Self {
            audio: Audio::new(),
            chart: RefCell::new(Err(
                tr!("Loading trending sounds…", "Đang tải danh sách…").into()
            )),
            notice: RefCell::new(None),
            source: snapshot(),
            fetching: Cell::new(false),
            sender,
            updates,
            track: RefCell::new(None),
            library: RefCell::new(LibraryState::new()),
        };
        model.refresh();
        model
    }

    pub fn refresh(&self) -> bool {
        if self.fetching.replace(true) {
            return false;
        }
        self.notice.replace(Some(
            tr!("Loading trending sounds…", "Đang tải danh sách…").into(),
        ));
        let tx = self.sender.clone();
        let source = self.source.clone();
        std::thread::spawn(move || {
            let result = match source {
                Some(path) => Chart::load(&path),
                None => discovery::fetch(),
            };
            let _ = tx.send(result);
        });
        true
    }

    pub fn poll_chart(&self) -> bool {
        let Ok(update) = self.updates.try_recv() else {
            return false;
        };
        self.fetching.set(false);
        self.notice.replace(None);
        match update {
            Ok(chart) => *self.chart.borrow_mut() = Ok(chart),
            Err(message) => {
                if self.chart.borrow().is_ok() {
                    self.notice.replace(Some(
                        tr!(
                            "Refresh failed · Showing the last loaded chart",
                            "Cập nhật thất bại · Đang hiện bảng đã tải"
                        )
                        .into(),
                    ));
                } else {
                    *self.chart.borrow_mut() = Err(message);
                }
            }
        }
        true
    }

    pub fn heading(&self) -> String {
        let library = self.library.borrow();
        let title = match &library.view {
            View::Trending => None,
            View::Favorites => Some(tr!("Favorites", "Yêu thích")),
            View::Playlist(name) => Some(name.as_str()),
        };
        if let Some(title) = title {
            return format!(
                "{title}  ·  {} {}",
                library.rows.len(),
                tr!("saved tracks", "bài đã lưu")
            );
        }
        drop(library);
        if let Some(notice) = &*self.notice.borrow() {
            return notice.clone();
        }
        match &*self.chart.borrow() {
            Ok(chart) => format!(
                "{} {}  ·  {}  ·  {}  ·  {}",
                chart.entries.len(),
                tr!("tracks", "bài"),
                chart.region,
                chart.date,
                chart.source
            ),
            Err(message) => message.clone(),
        }
    }

    pub fn rows(&self) -> Vec<String> {
        let library = self.library.borrow();
        if library.view != View::Trending {
            return library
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
                .collect();
        }
        drop(library);
        self.chart
            .borrow()
            .as_ref()
            .map(|chart| {
                chart
                    .entries
                    .iter()
                    .map(|entry| format!("{:02}    {}", entry.rank, entry.title))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn current_index(&self) -> Option<usize> {
        let track = self.track.borrow();
        let track = track.as_ref()?;
        let library = self.library.borrow();
        if library.view != View::Trending {
            let path = track.saved.as_ref()?;
            return library.rows.iter().position(|item| item.path() == *path);
        }
        if !track.from_chart {
            return None;
        }
        self.chart
            .borrow()
            .as_ref()
            .ok()?
            .entries
            .iter()
            .position(|entry| entry.url == track.url)
    }

    pub fn play_link(&self, url: String) {
        self.start(Track {
            mode: SourceMode::PreferSound,
            saved: None,
            url,
            title: tr!("TikTok link", "Link TikTok").into(),
            from_chart: false,
        });
    }

    pub fn retry(&self) {
        if let Some(track) = &*self.track.borrow() {
            self.play_track(track, false);
        }
    }

    pub fn step(&self, selected: Option<usize>, offset: isize) -> Option<usize> {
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
                let track_is_saved = self
                    .track
                    .borrow()
                    .as_ref()
                    .is_some_and(|track| track.saved.is_some());
                let visible_library = self.library.borrow().view != View::Trending;
                if track_is_saved == visible_library {
                    if let Some(index) = self.current_index() {
                        let next = index + 1;
                        if self.play_rank(next) {
                            select(next);
                            return Some(
                                tr!("Loading next track…", "Đang mở bài tiếp theo…").into(),
                            );
                        }
                    }
                }
                Some(tr!("Playback finished", "Đã phát xong").into())
            }
        }
    }

    pub fn play_rank(&self, index: usize) -> bool {
        let library = self.library.borrow();
        if library.view != View::Trending {
            let saved = library.rows.get(index).cloned();
            drop(library);
            if let Some(saved) = saved {
                self.start(Track {
                    url: saved.url.clone(),
                    title: saved.title.clone(),
                    from_chart: false,
                    mode: SourceMode::PreferSound,
                    saved: Some(saved.path()),
                });
                return true;
            }
            return false;
        }
        drop(library);
        let chart = self.chart.borrow();
        let Some(entry) = chart
            .as_ref()
            .ok()
            .and_then(|chart| chart.entries.get(index))
        else {
            return false;
        };
        self.start(Track {
            url: entry.url.clone(),
            title: entry.title.clone(),
            from_chart: true,
            mode: SourceMode::PreferSound,
            saved: None,
        });
        true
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
        } else {
            self.audio
                .play(Input::Online(track.url.clone(), track.mode), 0);
        }
    }

    pub fn show_trending(&self) {
        self.remember_position(true);
        self.library.borrow_mut().view = View::Trending;
    }

    pub fn show_favorites(&self) {
        self.playlist("");
    }

    pub fn view_title(&self) -> &str {
        match &self.library.borrow().view {
            View::Trending => tr!("Trending sounds", "Sound thịnh hành"),
            View::Favorites => tr!("Favorites", "Yêu thích"),
            View::Playlist(_) => tr!("Your playlist", "Playlist của bạn"),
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
            from_chart: false,
        });
    }

    pub fn save(
        &self,
        playlist: &str,
        draft_link: &str,
        mode: SourceMode,
        quality: Quality,
    ) -> &'static str {
        let mut state = self.library.borrow_mut();
        if state.saving {
            return tr!("A save is already in progress.", "Đang lưu một bài khác.");
        }
        let fallback = Track {
            url: draft_link.trim().into(),
            title: tr!("TikTok link", "Link TikTok").into(),
            from_chart: false,
            mode,
            saved: None,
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
            },
            state.sender.clone(),
        );
        tr!("Saving to Favorites…", "Đang lưu vào Yêu thích…")
    }

    pub fn poll_library(&self) -> Option<(String, bool)> {
        self.remember_position(false);
        let mut state = self.library.borrow_mut();
        let result = state.results.try_recv().ok()?;
        state.saving = false;
        let update_rows = state.view != View::Trending;
        if update_rows {
            state.refresh();
        }
        Some((
            match result {
                Ok(saved) => format!(
                    "{} · {}",
                    tr!("Saved to Favorites", "Đã lưu vào Yêu thích"),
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

fn snapshot() -> Option<PathBuf> {
    std::env::var_os("TIKTOK_CHART")
        .map(PathBuf::from)
        .or_else(|| {
            let path = std::env::current_exe().ok()?.parent()?.join("chart.json");
            path.is_file().then_some(path)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Entry;

    fn chart(urls: &[&str]) -> Chart {
        Chart {
            source: "Fixture".into(),
            region: "Global".into(),
            date: "2026-12-04".into(),
            entries: urls
                .iter()
                .enumerate()
                .map(|(index, url)| Entry {
                    rank: (index + 1) as u8,
                    title: format!("Track {index}"),
                    url: (*url).into(),
                })
                .collect(),
        }
    }

    #[test]
    fn refresh_preserves_rows_on_error_and_matches_current_track_after_reorder() {
        let (sender, updates) = mpsc::channel();
        let model = Model {
            audio: Audio::new(),
            chart: RefCell::new(Ok(chart(&["first", "second"]))),
            notice: RefCell::new(None),
            source: None,
            fetching: Cell::new(true),
            sender: sender.clone(),
            updates,
            track: RefCell::new(Some(Track {
                url: "second".into(),
                title: "Track 2".into(),
                from_chart: true,
                mode: SourceMode::PreferSound,
                saved: None,
            })),
            library: RefCell::new(LibraryState::new()),
        };
        sender.send(Err("offline".into())).unwrap();
        assert!(model.poll_chart());
        assert_eq!(model.rows().len(), 2);
        assert_eq!(model.current_index(), Some(1));
        assert!(model
            .heading()
            .contains(tr!("Refresh failed", "Cập nhật thất bại")));

        sender.send(Ok(chart(&["second", "first"]))).unwrap();
        assert!(model.poll_chart());
        assert_eq!(model.current_index(), Some(0));
        assert!(model.heading().contains("Fixture"));
    }
}
