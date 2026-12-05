use std::{
    cell::Cell,
    fs::File,
    path::PathBuf,
    sync::{
        mpsc::{self, Receiver, Sender},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};

use rodio::{Decoder, DeviceSinkBuilder, Player, Source};

use crate::{
    catalog::{self, MediaKind, SourceMode},
    language::tr,
};

pub enum Input {
    Online(String, SourceMode),
    Preview(Box<crate::discovery::Preview>),
    Local(PathBuf),
}

enum Command {
    Play(usize, Input, u64),
    Stop(usize),
    Toggle(Option<bool>),
    Volume(u8),
    Seek(u64),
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
    duration_ms: Option<u64>,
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

    pub fn stop(&self) {
        let id = self.current.get().wrapping_add(1);
        self.current.set(id);
        let _ = self.commands.send(Command::Stop(id));
    }

    pub fn playback(&self) -> Option<(u64, bool, bool)> {
        let state = self.position.lock().ok()?;
        (state.id == self.current.get()).then_some((state.position_ms, state.playing, state.ready))
    }

    pub fn duration(&self) -> Option<u64> {
        let state = self.position.lock().ok()?;
        (state.id == self.current.get())
            .then_some(state.duration_ms)
            .flatten()
    }

    pub fn set_volume(&self, percent: u8) {
        let _ = self.commands.send(Command::Volume(percent.min(100)));
    }

    pub fn seek(&self, milliseconds: u64) {
        if let Some(duration) = self.duration() {
            let _ = self
                .commands
                .send(Command::Seek(milliseconds.min(duration)));
        }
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

enum ReadyAudio {
    File(File, MediaKind),
}

fn fetch(input: Input) -> catalog::Result<ReadyAudio> {
    match input {
        Input::Preview(preview) => {
            catalog::load_preview(&preview).map(|media| ReadyAudio::File(media.file, media.kind))
        }
        Input::Online(url, mode) => {
            catalog::load_media(&url, mode).map(|media| ReadyAudio::File(media.file, media.kind))
        }
        Input::Local(path) => File::open(path)
            .map(|file| ReadyAudio::File(file, MediaKind::Offline))
            .map_err(|_| {
                tr!(
                    "Saved audio could not be opened.",
                    "Không đọc được bài đã lưu."
                )
                .into()
            }),
    }
}

impl ReadyAudio {
    fn enqueue(
        self,
        player: &Player,
    ) -> Result<(MediaKind, Option<u64>), rodio::decoder::DecoderError> {
        fn append(player: &Player, source: impl Source + Send + 'static) -> Option<u64> {
            let duration = source.total_duration().map(|time| time.as_millis() as u64);
            player.append(source);
            duration
        }
        let Self::File(file, kind) = self;
        Ok((kind, append(player, Decoder::try_from(file)?)))
    }
}

fn worker(
    incoming: Receiver<Command>,
    events: Sender<(usize, Event)>,
    position: Arc<Mutex<Playback>>,
) {
    let mut active = None;
    let mut volume = 100;
    let mut should_play = true;
    let (results, loaded) = mpsc::channel::<(usize, u64, bool, catalog::Result<ReadyAudio>)>();
    let mut generation = 0;
    const MAX_DOWNLOADS: usize = 2;
    let mut downloading = 0;
    let mut pending = None;
    loop {
        let command = if active.is_none() && downloading == 0 && pending.is_none() {
            incoming
                .recv()
                .map_err(|_| mpsc::RecvTimeoutError::Disconnected)
        } else {
            incoming.recv_timeout(Duration::from_millis(100))
        };
        match command {
            Ok(Command::Play(id, input, resume_ms)) => {
                generation = id;
                should_play = true;
                if let Some((_, player, _)) = active.take() {
                    let player: Player = player;
                    player.stop();
                }
                *position.lock().unwrap() = Playback {
                    id,
                    position_ms: resume_ms,
                    playing: false,
                    ready: false,
                    duration_ms: None,
                };
                pending = None;
                if matches!(input, Input::Local(_)) {
                    let _ = results.send((id, resume_ms, false, fetch(input)));
                } else {
                    pending = Some((id, input, resume_ms));
                }
                let _ = events.send((
                    id,
                    Event::Status(tr!("Loading audio…", "Đang mở âm thanh…").into()),
                ));
            }
            Ok(Command::Stop(id)) => {
                generation = id;
                pending = None;
                if let Some((_, player, _)) = active.take() {
                    player.stop();
                }
                *position.lock().unwrap() = Playback {
                    id,
                    ..Playback::default()
                };
            }
            Ok(Command::Toggle(requested)) => {
                should_play = requested.unwrap_or(!should_play);
                if let Some((_, player, _)) = active.as_ref() {
                    let player: &Player = player;
                    let message = if should_play {
                        player.play();
                        tr!("Playing", "Đang phát")
                    } else {
                        player.pause();
                        tr!("Paused", "Tạm dừng")
                    };
                    let _ = events.send((generation, Event::Status(message.into())));
                }
            }
            Ok(Command::Volume(percent)) => {
                volume = percent;
                if let Some((_, player, _)) = active.as_ref() {
                    player.set_volume(f32::from(volume) / 100.0);
                }
            }
            Ok(Command::Seek(milliseconds)) => {
                if let Some((_, player, _)) = active.as_ref() {
                    if player
                        .try_seek(Duration::from_millis(milliseconds))
                        .is_err()
                    {
                        let _ = events.send((
                            generation,
                            Event::Status(
                                tr!(
                                    "Seeking is unavailable for this audio.",
                                    "Nguồn âm thanh này không hỗ trợ tua."
                                )
                                .into(),
                            ),
                        ));
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        while let Ok((id, resume, online, result)) = loaded.try_recv() {
            downloading -= usize::from(online);
            if id != generation {
                continue;
            }
            match result.and_then(|audio| {
                let output = DeviceSinkBuilder::open_default_sink().map_err(|_| {
                    tr!(
                        "Could not open the audio device.",
                        "Không mở được thiết bị âm thanh."
                    )
                })?;
                let player = Player::connect_new(output.mixer());
                player.set_volume(f32::from(volume) / 100.0);
                let (kind, duration) = audio.enqueue(&player).map_err(|_| {
                    tr!(
                        "This audio format is unsupported.",
                        "Định dạng nguồn phát chưa được hỗ trợ."
                    )
                })?;
                if resume > 0 {
                    let _ = player.try_seek(Duration::from_millis(resume));
                }
                if !should_play {
                    player.pause();
                }
                Ok(((output, player, duration), kind))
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
        if downloading < MAX_DOWNLOADS {
            if let Some((id, input, resume)) = pending.take() {
                downloading += 1;
                let results = results.clone();
                thread::spawn(move || {
                    let _ = results.send((id, resume, true, fetch(input)));
                });
            }
        }
        if let Some((_, player, duration)) = active.as_ref() {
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
                    duration_ms: *duration,
                };
            }
        }
    }
}
