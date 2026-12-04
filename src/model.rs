use crate::language::tr;

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    sync::mpsc,
};

use crate::{
    audio::{Audio, Event},
    catalog::Chart,
    discovery,
};

struct Track {
    url: String,
    title: String,
    from_chart: bool,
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
        let track = track.as_ref().filter(|track| track.from_chart)?;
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
            url,
            title: tr!("TikTok link", "Link TikTok").into(),
            from_chart: false,
        });
    }

    pub fn retry(&self) {
        if let Some(track) = &*self.track.borrow() {
            self.audio.play(track.url.clone());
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

    pub fn play_rank(&self, index: usize) -> bool {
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
        });
        true
    }

    fn start(&self, track: Track) {
        self.audio.play(track.url.clone());
        self.track.replace(Some(track));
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
            })),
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
