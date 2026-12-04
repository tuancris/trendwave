use std::{
    cell::Cell,
    io::{Cursor, Read},
    path::PathBuf,
    sync::{
        mpsc::{self, Receiver, Sender},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};

use rodio::{Decoder, DeviceSinkBuilder, Player};

use crate::{
    catalog::{self, MediaKind, SourceMode},
    language::tr,
};

pub enum Input {
    Online(String, SourceMode),
    Local(PathBuf),
}

enum Command {
    Play(usize, Input, u64),
    Toggle(Option<bool>),
}

pub enum Event {
    Status(String),
    Finished,
}

#[derive(Clone, Copy, Default)]
struct Playback {
    id: usize,
    position_ms: u64,
    playing: bool,
    ready: bool,
}

pub struct Audio {
    commands: Sender<Command>,
    events: Receiver<(usize, Event)>,
    current: Cell<usize>,
    position: Arc<Mutex<Playback>>,
}

impl Audio {
    pub fn new() -> Self {
        let (commands, incoming) = mpsc::channel();
        let (outgoing, events) = mpsc::channel();
        let position = Arc::new(Mutex::new(Playback::default()));
        let worker_position = position.clone();
        thread::spawn(move || worker(incoming, outgoing, worker_position));
        Self {
            commands,
            events,
            current: Cell::new(0),
            position,
        }
    }

    pub fn play(&self, input: Input, resume_ms: u64) {
        let id = self.current.get().wrapping_add(1);
        self.current.set(id);
        let _ = self.commands.send(Command::Play(id, input, resume_ms));
    }

    pub fn playback(&self) -> Option<(u64, bool, bool)> {
        let state = self.position.lock().ok()?;
        (state.id == self.current.get()).then_some((state.position_ms, state.playing, state.ready))
    }

    pub fn next_event(&self) -> Option<Event> {
        while let Ok((id, event)) = self.events.try_recv() {
            if id == self.current.get() {
                return Some(event);
            }
        }
        None
    }

    pub fn set_playing(&self, playing: bool) {
        let _ = self.commands.send(Command::Toggle(Some(playing)));
    }

    pub fn toggle(&self) {
        let _ = self.commands.send(Command::Toggle(None));
    }
}

fn fetch(input: Input) -> catalog::Result<(Vec<u8>, MediaKind)> {
    match input {
        Input::Online(url, mode) => {
            catalog::load_media(&url, mode).map(|media| (media.bytes, media.kind))
        }
        Input::Local(path) => {
            const LIMIT: u64 = 96 * 1024 * 1024;
            let mut bytes = Vec::new();
            let file = std::fs::File::open(path).map_err(|_| {
                tr!(
                    "Saved audio could not be opened.",
                    "Không đọc được bài đã lưu."
                )
            })?;
            file.take(LIMIT + 1).read_to_end(&mut bytes).map_err(|_| {
                tr!(
                    "Saved audio could not be read.",
                    "Không đọc được bài đã lưu."
                )
            })?;
            if bytes.len() as u64 > LIMIT {
                return Err(tr!("Saved audio is too large.", "Tệp đã lưu quá lớn.").into());
            }
            Ok((bytes, MediaKind::Offline))
        }
    }
}

fn worker(
    incoming: Receiver<Command>,
    events: Sender<(usize, Event)>,
    position: Arc<Mutex<Playback>>,
) {
    let mut active = None;
    let (results, loaded) = mpsc::channel::<(usize, u64, catalog::Result<(Vec<u8>, MediaKind)>)>();
    let mut generation = 0;
    let mut downloading = false;
    let mut pending = None;
    loop {
        match incoming.recv_timeout(Duration::from_millis(100)) {
            Ok(Command::Play(id, input, resume_ms)) => {
                generation = id;
                active = None;
                *position.lock().unwrap() = Playback {
                    id,
                    position_ms: resume_ms,
                    playing: false,
                    ready: false,
                };
                pending = Some((id, input, resume_ms));
                let _ = events.send((
                    id,
                    Event::Status(tr!("Loading audio…", "Đang mở âm thanh…").into()),
                ));
            }
            Ok(Command::Toggle(requested)) => {
                if let Some((_, player)) = active.as_ref() {
                    let player: &Player = player;
                    let message = if requested.unwrap_or_else(|| player.is_paused()) {
                        player.play();
                        tr!("Playing", "Đang phát")
                    } else {
                        player.pause();
                        tr!("Paused", "Tạm dừng")
                    };
                    let _ = events.send((generation, Event::Status(message.into())));
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        while let Ok((id, resume, result)) = loaded.try_recv() {
            downloading = false;
            if id != generation {
                continue;
            }
            match result.and_then(|(bytes, kind)| {
                let source = Decoder::try_from(Cursor::new(bytes)).map_err(|_| {
                    tr!(
                        "This audio format is unsupported.",
                        "Định dạng nguồn phát chưa được hỗ trợ."
                    )
                })?;
                let output = DeviceSinkBuilder::open_default_sink().map_err(|_| {
                    tr!(
                        "Could not open the audio device.",
                        "Không mở được thiết bị âm thanh."
                    )
                })?;
                let player = Player::connect_new(output.mixer());
                player.append(source);
                if resume > 0 {
                    let _ = player.try_seek(Duration::from_millis(resume));
                }
                Ok(((output, player), kind))
            }) {
                Ok((output, kind)) => {
                    active = Some(output);
                    let message = match kind {
                        MediaKind::Sound => tr!("Playing TikTok sound", "Đang phát sound TikTok"),
                        MediaKind::Video => {
                            tr!("Playing the video's audio", "Đang phát âm thanh của video")
                        }
                        MediaKind::Offline => tr!("Playing offline", "Đang phát ngoại tuyến"),
                    };
                    let _ = events.send((generation, Event::Status(message.into())));
                }
                Err(error) => {
                    let _ = events.send((generation, Event::Status(error)));
                }
            }
        }
        if !downloading {
            if let Some((id, input, resume)) = pending.take() {
                downloading = true;
                let results = results.clone();
                thread::spawn(move || {
                    let _ = results.send((id, resume, fetch(input)));
                });
            }
        }
        if let Some((_, player)) = active.as_ref() {
            if player.empty() {
                active = None;
                *position.lock().unwrap() = Playback {
                    id: generation,
                    ..Playback::default()
                };
                let _ = events.send((generation, Event::Finished));
            } else {
                *position.lock().unwrap() = Playback {
                    id: generation,
                    position_ms: player.get_pos().as_millis() as u64,
                    playing: !player.is_paused(),
                    ready: true,
                };
            }
        }
    }
}
