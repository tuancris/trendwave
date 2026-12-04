use crate::language::tr;

use std::{
    cell::Cell,
    io::Cursor,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Duration,
};

use rodio::{Decoder, DeviceSinkBuilder, Player};

use crate::catalog::{self, MediaKind};

enum Command {
    Play(usize, String),
    Toggle,
}

pub enum Event {
    Status(String),
    Finished,
}

pub struct Audio {
    commands: Sender<Command>,
    events: Receiver<(usize, Event)>,
    current: Cell<usize>,
}

impl Audio {
    pub fn new() -> Self {
        let (commands, incoming) = mpsc::channel();
        let (outgoing, events) = mpsc::channel();
        thread::spawn(move || worker(incoming, outgoing));
        Self {
            commands,
            events,
            current: Cell::new(0),
        }
    }

    pub fn play(&self, url: String) {
        let id = self.current.get().wrapping_add(1);
        self.current.set(id);
        let _ = self.commands.send(Command::Play(id, url));
    }

    pub fn next_event(&self) -> Option<Event> {
        while let Ok((id, event)) = self.events.try_recv() {
            if id == self.current.get() {
                return Some(event);
            }
        }
        None
    }

    pub fn toggle(&self) {
        let _ = self.commands.send(Command::Toggle);
    }
}

fn worker(incoming: Receiver<Command>, events: Sender<(usize, Event)>) {
    let mut active = None;
    let (results, loaded) = mpsc::channel::<(usize, catalog::Result<(Vec<u8>, MediaKind)>)>();
    let mut generation = 0;
    let mut downloading = false;
    let mut pending = None;
    loop {
        match incoming.recv_timeout(Duration::from_millis(100)) {
            Ok(Command::Play(id, url)) => {
                generation = id;
                active = None;
                pending = Some((generation, url));
                let _ = events.send((
                    generation,
                    Event::Status(tr!("Loading audio…", "Đang mở âm thanh…").into()),
                ));
            }
            Ok(Command::Toggle) => {
                if let Some((_, player)) = active.as_ref() {
                    let player: &Player = player;
                    if player.is_paused() {
                        player.play();
                        let _ = events.send((
                            generation,
                            Event::Status(tr!("Playing", "Đang phát").into()),
                        ));
                    } else {
                        player.pause();
                        let _ = events
                            .send((generation, Event::Status(tr!("Paused", "Tạm dừng").into())));
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        while let Ok((id, result)) = loaded.try_recv() {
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
                Ok(((output, player), kind))
            }) {
                Ok((output, kind)) => {
                    active = Some(output);
                    let _ = events.send((
                        generation,
                        Event::Status(
                            match kind {
                                MediaKind::Sound => {
                                    tr!("Playing TikTok sound", "Đang phát sound TikTok")
                                }
                                MediaKind::Video => {
                                    tr!("Playing the video's audio", "Đang phát âm thanh của video")
                                }
                            }
                            .into(),
                        ),
                    ));
                }
                Err(error) => {
                    let _ = events.send((generation, Event::Status(error)));
                }
            }
        }
        if !downloading {
            if let Some((id, url)) = pending.take() {
                downloading = true;
                let results = results.clone();
                thread::spawn(move || {
                    let _ = results.send((id, catalog::load_audio(&url)));
                });
            }
        }
        if active.as_ref().is_some_and(|(_, player)| player.empty()) {
            active = None;
            let _ = events.send((generation, Event::Finished));
        }
    }
}
