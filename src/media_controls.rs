use std::{ffi::c_void, sync::mpsc, time::Duration};

use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
};

pub enum Action {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
}

pub struct Controls {
    state: Option<MediaControls>,
    events: mpsc::Receiver<MediaControlEvent>,
    last: Option<(String, bool)>,
}

impl Controls {
    pub fn new(hwnd: Option<*mut c_void>) -> Self {
        let (sender, events) = mpsc::channel();
        let state = MediaControls::new(PlatformConfig {
            display_name: "Trend Wave",
            dbus_name: "trend_wave",
            hwnd,
        })
        .ok()
        .and_then(|mut controls| {
            controls
                .attach(move |event| {
                    let _ = sender.send(event);
                })
                .ok()?;
            Some(controls)
        });
        Self {
            state,
            events,
            last: None,
        }
    }

    pub fn next(&self) -> Option<Action> {
        self.events.try_iter().find_map(|event| match event {
            MediaControlEvent::Play => Some(Action::Play),
            MediaControlEvent::Pause => Some(Action::Pause),
            MediaControlEvent::Toggle => Some(Action::Toggle),
            MediaControlEvent::Next => Some(Action::Next),
            MediaControlEvent::Previous => Some(Action::Previous),
            _ => None,
        })
    }

    pub fn update(&mut self, title: &str, playing: bool, position_ms: u64) {
        if self
            .last
            .as_ref()
            .is_some_and(|(name, state)| name == title && *state == playing)
        {
            return;
        }
        let Some(controls) = &mut self.state else {
            return;
        };
        let _ = controls.set_metadata(MediaMetadata {
            title: Some(title),
            album: Some("Trend Wave"),
            ..Default::default()
        });
        let progress = Some(MediaPosition(Duration::from_millis(position_ms)));
        let state = if playing {
            MediaPlayback::Playing { progress }
        } else {
            MediaPlayback::Paused { progress }
        };
        let _ = controls.set_playback(state);
        self.last = Some((title.into(), playing));
    }

    pub fn stop(&mut self) {
        if self.last.take().is_some() {
            if let Some(controls) = &mut self.state {
                let _ = controls.set_playback(MediaPlayback::Stopped);
            }
        }
    }
}
