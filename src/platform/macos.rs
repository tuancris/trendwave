use crate::language::tr;

use std::{
    cell::{Cell, RefCell},
    ffi::{CStr, CString},
};

use objc2::{
    class, define_class, msg_send,
    rc::{autoreleasepool, Allocated, Retained},
    runtime::{AnyObject, NSObject, NSObjectProtocol},
    sel, AnyThread, DefinedClass,
};

use crate::{
    catalog::SourceMode,
    library::{self, Quality},
    media_controls::{self, Controls},
    model::{Model, Removal},
};

#[link(name = "AppKit", kind = "framework")]
extern "C" {}

#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
    origin: [f64; 2],
    size: [f64; 2],
}

unsafe impl objc2::Encode for Rect {
    const ENCODING: objc2::Encoding = objc2::Encoding::Struct(
        "CGRect",
        &[
            objc2::Encoding::Struct(
                "CGPoint",
                &[objc2::Encoding::Double, objc2::Encoding::Double],
            ),
            objc2::Encoding::Struct(
                "CGSize",
                &[objc2::Encoding::Double, objc2::Encoding::Double],
            ),
        ],
    );
}

#[repr(C)]
struct Point {
    x: f64,
    y: f64,
}

unsafe impl objc2::Encode for Point {
    const ENCODING: objc2::Encoding = objc2::Encoding::Struct(
        "CGPoint",
        &[objc2::Encoding::Double, objc2::Encoding::Double],
    );
}

const WIDE: usize = 2;
const TALL: usize = 16;
const TOP: usize = 8;
const RIGHT: usize = 1;
const CENTER: usize = 1 | 4;
const RAIL_WIDTH: f64 = 206.0;
const TRACK_CELL_INSET: f64 = 8.0;

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        origin: [x, y],
        size: [width, height],
    }
}

struct State {
    model: Model,
    status: Retained<AnyObject>,
    track_heading: Retained<AnyObject>,
    content: Retained<AnyObject>,
    backdrop: Retained<AmbientBackdrop>,
    navigation: [Retained<UiButton>; 3],
    artwork: Retained<AnyObject>,
    covers: [Retained<AnyObject>; 3],
    transport: Retained<UiButton>,
    displayed_playing: Cell<bool>,
    playback_clock: Cell<(Option<u64>, Option<u64>)>,
    seek: Retained<AnyObject>,
    volume: Retained<AnyObject>,
    mute: Retained<UiButton>,
    queue: Retained<UiButton>,
    displayed_queue: Cell<usize>,
    enqueue: Retained<UiButton>,
    region: Retained<UiButton>,
    elapsed: Retained<AnyObject>,
    chart: Retained<AnyObject>,
    scroller: Retained<AnyObject>,
    rows: RefCell<Vec<String>>,
    context_removal: RefCell<Option<Removal>>,
    section: Retained<AnyObject>,
    heading: Retained<AnyObject>,
    chart_play: Retained<UiButton>,
    empty: Retained<AnyObject>,
    open_source: Retained<UiButton>,
    update_button: Retained<UiButton>,
    updates: crate::updates::Checker,
    window: Retained<AnyObject>,
    media: RefCell<Controls>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[ivars = RefCell<Option<State>>]
    struct Controller;

    unsafe impl NSObjectProtocol for Controller {}

    impl Controller {
        #[unsafe(method(importLink:))]
        fn import_link(&self, _: &AnyObject) {
            let Some(window) = self.ivars().borrow().as_ref().map(|state| state.window.clone()) else { return; };
            let Some(import) = (unsafe { import_dialog(&window) }) else { return; };
            if let Some(state) = &*self.ivars().borrow() {
                match import {
                    Import::Album { name, link } => unsafe {
                        set_text(&state.status, state.model.save_link(&name, &link));
                    },
                    Import::Play { link, edit: false } => state.model.play_link(link),
                    Import::Play { link, edit: true } => state.model.play_video(link),
                    Import::Queue(link) => unsafe {
                        if state.model.enqueue_link(link) { queue_changed(state); }
                    },
                }
            }
        }

        #[unsafe(method(sleepTimer:))]
        fn sleep_timer(&self, _: &AnyObject) {
            let Some(minutes) = (unsafe { choose_sleep_timer() }) else { return };
            if let Some(state) = &*self.ivars().borrow() {
                state.model.sleep_after(minutes);
                let message = if minutes == 0 { tr!("Sleep timer off.", "Đã tắt hẹn giờ.").into() }
                    else { format!("{} {minutes} {}", tr!("Pause in", "Tạm dừng sau"), tr!("min", "phút")) };
                unsafe { set_text(&state.status, &message); }
            }
        }

        #[unsafe(method(importAlbum:))]
        fn import_album(&self, _: &AnyObject) {
            let Some((name, links)) = (unsafe { album_dialog() }) else { return };
            if let Some(state) = &*self.ivars().borrow() {
                unsafe { set_text(&state.status, state.model.prepare_album(&name, &links)); }
            }
        }

        #[unsafe(method(changeVolume:))]
        fn volume(&self, sender: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                let value: f64 = unsafe { msg_send![sender, doubleValue] };
                state.model.set_volume(value.round() as u8);
                unsafe { paint_volume(state); }
            }
        }

        #[unsafe(method(toggleMute:))]
        fn mute(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                state.model.toggle_mute();
                unsafe { paint_volume(state); }
            }
        }

        #[unsafe(method(seekTrack:))]
        fn seek(&self, sender: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                let value: f64 = unsafe { msg_send![sender, doubleValue] };
                state.model.audio.seek(value as u64);
            }
        }

        #[unsafe(method(windowDidMiniaturize:))]
        fn minimized(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() { state.model.window_hidden(); }
        }

        #[unsafe(method(playbackSettings:))]
        fn playback_settings(&self, _: &AnyObject) {
            let Some(checked) = self.ivars().borrow().as_ref().map(|state| state.model.pause_when_hidden()) else { return };
            if unsafe { pause_preference(checked) } != Some(!checked) { return; }
            if let Some(state) = &*self.ivars().borrow() { state.model.toggle_pause_when_hidden(); }
        }

        #[unsafe(method(queueTrack:))]
        fn enqueue_track(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                let row: isize = unsafe { msg_send![&*state.chart, selectedRow] };
                if usize::try_from(row).is_ok_and(|index| state.model.enqueue(index)) {
                    unsafe { queue_changed(state); }
                }
            }
        }

        #[unsafe(method(showQueue:))]
        fn show_queue(&self, _: &AnyObject) {
            let Some(titles) = self.ivars().borrow().as_ref().map(|state| state.model.queue_titles()) else { return };
            let choice = unsafe { queue_dialog(&titles) };
            if let Some(state) = &*self.ivars().borrow() {
                match choice {
                    Some(Some(index)) => { state.model.play_queue_item(index); }
                    Some(None) => state.model.clear_queue(),
                    None => return,
                }
                unsafe { update_queue_label(state); }
            }
        }

        #[unsafe(method(openTrending:))]
        fn open_trending(&self, _: &AnyObject) {
            let region = self.ivars().borrow().as_ref().map(|state| state.model.region());
            if let Some(region) = region { self.show_region(region); }
        }

        #[unsafe(method(windowDidResize:))]
        fn resize_window(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                unsafe { layout_content(state); }
            }
        }

        #[unsafe(method(togglePlayback:))]
        fn toggle(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                if state.model.now_playing().is_some() {
                    state.model.audio.toggle();
                } else {
                    let index: isize = unsafe { msg_send![&*state.chart, selectedRow] };
                    if let Ok(index) = usize::try_from(index) { state.model.play_rank(index); }
                }
            }
        }

        #[unsafe(method(playChart:))]
        fn play_chart(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                let selected: isize = unsafe { msg_send![&*state.chart, selectedRow] };
                if let Ok(index) = usize::try_from(selected) {
                    state.model.play_rank(index);
                }
            }
        }

        #[unsafe(method(playClickedTrack:))]
        fn play_clicked_track(&self, table: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                let row: isize = unsafe { msg_send![table, clickedRow] };
                if let Ok(index) = usize::try_from(row) {
                    state.model.play_rank(index);
                }
            }
        }

        #[unsafe(method(removeTrack:))]
        fn remove_track(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                if let Some(removal) = state.context_removal.take() {
                    let status = state.model.remove_track(removal);
                    unsafe {
                        refresh_chart(state);
                        set_text(&state.status, status);
                    }
                }
            }
        }

        #[unsafe(method(previousTrack:))]
        fn previous(&self, _: &AnyObject) { self.step(-1); }

        #[unsafe(method(nextTrack:))]
        fn next(&self, _: &AnyObject) { self.step(1); }

        #[unsafe(method(retryTrack:))]
        fn retry(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                state.model.retry();
            }
        }

        #[unsafe(method(chooseLanguage:))]
        fn choose_language(&self, _: &AnyObject) {
            unsafe {
                let alert: Retained<AnyObject> = msg_send![class!(NSAlert), new];
                let title = text(tr!("Choose your language", "Chọn ngôn ngữ"));
                let _: () = msg_send![&*alert, setMessageText: &*title];
                for name in ["English", "Tiếng Việt", tr!("Cancel", "Hủy")] {
                    let title = text(name);
                    let _: Retained<AnyObject> = msg_send![&*alert, addButtonWithTitle: &*title];
                }
                let answer: isize = msg_send![&*alert, runModal];
                let code = match answer { 1000 => "en", 1001 => "vi", _ => return };
                if code == tr!("en", "vi") { return; }
                if crate::language::restart(code).is_ok() {
                    let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
                    let _: () = msg_send![&*app, terminate: self];
                } else if let Some(state) = &*self.ivars().borrow() {
                    set_text(&state.status, tr!("Could not save the language.", "Không lưu được ngôn ngữ."));
                }
            }
        }

        #[unsafe(method(toggleLibrary:))]
        fn library(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                state.model.show_favorites();
                unsafe { refresh_chart(state); }
            }
        }

        #[unsafe(method(showTrending:))]
        fn trending_menu(&self, button: &AnyObject) {
            use crate::discovery::Region;
            unsafe {
                let menu: Retained<AnyObject> = msg_send![class!(NSMenu), new];
                let empty = text("");
                for (region, action) in [(Region::Global, sel!(trendingGlobal:)), (Region::Vietnam, sel!(trendingVietnam:))] {
                    let title = text(region.title());
                    let item: Retained<AnyObject> = msg_send![&*menu,
                        addItemWithTitle: &*title, action: action, keyEquivalent: &*empty];
                    let _: () = msg_send![&*item, setTarget: self];
                }
                let _: bool = msg_send![&*menu, popUpMenuPositioningItem: std::ptr::null::<AnyObject>(),
                    atLocation: Point { x: 0.0, y: 0.0 }, inView: button];
            }
        }

        #[unsafe(method(trendingGlobal:))]
        fn trending_global(&self, _: &AnyObject) {
            self.show_region(crate::discovery::Region::Global);
        }

        #[unsafe(method(trendingVietnam:))]
        fn trending_vietnam(&self, _: &AnyObject) {
            self.show_region(crate::discovery::Region::Vietnam);
        }

        #[unsafe(method(numberOfRowsInTableView:))]
        fn row_count(&self, _: &AnyObject) -> isize {
            self.ivars().borrow().as_ref().map_or(0, |state| state.rows.borrow().len() as isize)
        }

        #[unsafe(method_id(tableView:rowViewForRow:))]
        fn row_background(&self, _: &AnyObject, _: isize) -> Retained<TrackRow> {
            let row = TrackRow::alloc().set_ivars(());
            unsafe { msg_send![super(row), init] }
        }

        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn track_cell(&self, table: &AnyObject, column: Option<&AnyObject>, row: isize) -> Option<Retained<AnyObject>> {
            (|| {
                let column = column?;
                let state = self.ivars().borrow();
                let rows = state.as_ref()?.rows.borrow();
                let (rank, track) = rows.get(usize::try_from(row).ok()?)?.split_once("    ")?;
                let (title, detail) = track.split_once("  ·  ").unwrap_or((track, ""));
                unsafe {
                    let cell = track_cell(table, column, rank, title, detail);
                    let info = state.as_ref()?.model.preview_detail(row as usize).map(|name| text(&name));
                    let tip = info.as_deref().map_or(std::ptr::null::<AnyObject>(), |value| value as *const AnyObject);
                    let _: () = msg_send![&*cell, setToolTip: tip];
                    Some(cell)
                }
            })()
        }

        #[unsafe(method(openPlaylist:))]
        fn open_playlist(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                unsafe {
                    if let Some(name) = choose_playlist() {
                        state.model.playlist(&name);
                    }
                    refresh_chart(state);
                }
            }
        }

        #[unsafe(method(openSource:))]
        fn open_source(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                let row: isize = unsafe { msg_send![&*state.chart, selectedRow] };
                if let Some(url) = usize::try_from(row).ok().and_then(|row| state.model.selected_url(row)) {
                    let _ = std::process::Command::new("/usr/bin/open").arg(url).spawn();
                }
            }
        }

        #[unsafe(method(openFiles:))]
        fn folder(&self, _: &AnyObject) {
            if let Err(error) = library::open() {
                if let Some(state) = &*self.ivars().borrow() {
                    unsafe { set_text(&state.status, &error); }
                }
            }
        }

        #[unsafe(method(saveAudio:))]
        fn save(&self, _: &AnyObject) {
            let choice = unsafe { save_choice() };
            if let (Some((mode, quality)), Some(state)) = (choice, &*self.ivars().borrow()) {
                unsafe {
                    let result = state.model.save("", "", mode, quality);
                    set_text(&state.status, result);
                    refresh_chart(state);
                }
            }
        }

        #[unsafe(method(restoreWindow:))]
        fn restore(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                unsafe {
                    let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
                    let _: () = msg_send![&*state.window, deminiaturize: self];
                    let _: () = msg_send![&*state.window, makeKeyAndOrderFront: self];
                    let _: () = msg_send![&*app, activateIgnoringOtherApps: true];
                }
            }
        }

        #[unsafe(method(hideWindow:))]
        fn hide(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                state.model.window_hidden();
                unsafe { let _: () = msg_send![&*state.window, orderOut: self]; }
            }
        }

        #[unsafe(method(quitPlayer:))]
        fn quit(&self, _: &AnyObject) { self.terminate(); }

        #[unsafe(method(checkUpdates:))]
        fn updates(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                state.model.remember_position(true);
                unsafe { set_text(&state.status, state.updates.click()); }
            }
        }

        #[unsafe(method(tick:))]
        fn tick(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                if let Some(notice) = state.updates.poll() {
                    unsafe {
                        button_title(&state.update_button, &notice.label, false);
                        if let Some(status) = notice.status { set_text(&state.status, &status); }
                    }
                }
                state.model.poll_sleep_timer();
                let mut media = state.media.borrow_mut();
                while let Some(action) = media.next() {
                    use media_controls::Action::*;
                    match action {
                        Play => state.model.audio.set_playing(true),
                        Pause => state.model.audio.set_playing(false),
                        Toggle => state.model.audio.toggle(),
                        Next => self.step(1),
                        Previous => self.step(-1),
                    }
                }
                let (position, playing) = if let Some((title, position, playing)) = state.model.now_playing() {
                    media.update(&title, playing, position);
                    (Some(position), playing)
                } else {
                    media.stop();
                    (None, false)
                };
                let duration = state.model.audio.duration();
                let clock = (position.map(|ms| ms / 1000), duration);
                unsafe {
                    let previous = state.playback_clock.replace(clock);
                    if previous != clock {
                        set_text(&state.elapsed, &crate::model::playback_time(position, duration));
                        if previous.1 != duration {
                            let _: () = msg_send![&*state.seek, setEnabled: duration.is_some()];
                            let _: () = msg_send![&*state.seek, setMaxValue: duration.unwrap_or(1).max(1) as f64];
                        }
                        let _: () = msg_send![&*state.seek, setDoubleValue: position.unwrap_or(0) as f64];
                    }
                }
                if state.displayed_playing.replace(playing) != playing {
                    unsafe {
                        if playing {
                            symbol(&state.transport, "pause.fill", tr!("Pause", "Tạm dừng"), INK);
                        } else {
                            symbol(&state.transport, "play.fill", tr!("Play", "Phát"), INK);
                        }
                    }
                }
            }
            let prepared = self.ivars().borrow().as_ref().and_then(|state| state.model.poll_album());
            if let Some(result) = prepared {
                let message = match result {
                    Ok(batch) => unsafe { review_album(batch) },
                    Err(error) => error,
                };
                if let Some(state) = &*self.ivars().borrow() {
                    state.model.reload_library();
                    unsafe { set_text(&state.status, &message); refresh_chart(state); }
                }
            }
            if let Some(state) = &*self.ivars().borrow() {
                if let Some((message, rows)) = state.model.poll_library() {
                    unsafe {
                        set_text(&state.status, &message);
                        if rows { refresh_chart(state); }
                    }
                }
                if state.model.poll_trending() { unsafe { refresh_chart(state); } }
                unsafe { update_queue_label(state); }
                while let Some(event) = state.model.next_status(|index| unsafe {
                    select_row(&state.chart, index);
                }) {
                    unsafe {
                        let (title, message) = event.rsplit_once("  ·  ").unwrap_or(("", event.as_str()));
                        if !title.is_empty() {
                            set_text(&state.track_heading, title);
                        }
                        set_text(&state.status, message);
                        let detail = text(&event);
                        let _: () = msg_send![&*state.status, setToolTip: &*detail];
                    }
                }
            }
        }

        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _: &AnyObject) { self.terminate(); }
    }
);

impl Controller {
    fn show_region(&self, region: crate::discovery::Region) {
        if let Some(state) = &*self.ivars().borrow() {
            state.model.show_trending(region);
            unsafe {
                refresh_chart(state);
            }
        }
    }

    fn terminate(&self) {
        if let Some(state) = &*self.ivars().borrow() {
            state.model.remember_position(true);
        }
        unsafe {
            let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
            let _: () = msg_send![&*app, terminate: self];
        }
    }

    fn step(&self, offset: isize) {
        if let Some(state) = &*self.ivars().borrow() {
            unsafe {
                let index: isize = msg_send![&*state.chart, selectedRow];
                if let Some(next) = state.model.step(usize::try_from(index).ok(), offset) {
                    select_row(&state.chart, next);
                }
            }
        }
    }
}

unsafe fn text(value: &str) -> Retained<AnyObject> {
    let value = CString::new(value.replace('\0', "")).expect("internal NUL removed");
    msg_send![class!(NSString), stringWithUTF8String: value.as_ptr()]
}

unsafe fn field_string(field: &AnyObject) -> String {
    let value: Retained<AnyObject> = msg_send![field, stringValue];
    let ptr: *const std::ffi::c_char = msg_send![&*value, UTF8String];
    if ptr.is_null() {
        String::new()
    } else {
        CStr::from_ptr(ptr).to_string_lossy().into_owned()
    }
}

unsafe fn slider(
    parent: &AnyObject,
    controller: &Controller,
    selector: objc2::runtime::Sel,
    frame: Rect,
    mask: usize,
    title: &str,
    max: f64,
) -> Retained<AnyObject> {
    let slider: Allocated<AnyObject> = msg_send![class!(NSSlider), alloc];
    let slider: Retained<AnyObject> = msg_send![slider, initWithFrame: frame];
    let _: () = msg_send![&*slider, setMinValue: 0.0f64];
    let _: () = msg_send![&*slider, setMaxValue: max];
    let _: () = msg_send![&*slider, setTarget: controller];
    let _: () = msg_send![&*slider, setAction: selector];
    let _: () = msg_send![&*slider, setContinuous: false];
    let caption = text(title);
    let _: () = msg_send![&*slider, setAccessibilityLabel: &*caption];
    let _: () = msg_send![&*slider, setToolTip: &*caption];
    let tint = color(ACCENT);
    let _: () = msg_send![&*slider, setTrackFillColor: &*tint];
    place(parent, &slider, frame);
    resize(&slider, mask);
    slider
}

unsafe fn paint_volume(state: &State) {
    let volume = state.model.volume();
    let _: () = msg_send![&*state.volume, setDoubleValue: f64::from(volume)];
    let (icon, caption) = if volume == 0 {
        ("speaker.slash.fill", tr!("Unmute", "Bật tiếng"))
    } else {
        ("speaker.wave.2.fill", tr!("Mute", "Tắt tiếng"))
    };
    symbol(&state.mute, icon, caption, PAPER);
}

unsafe fn update_queue_label(state: &State) {
    let count = state.model.queue_len();
    if state.displayed_queue.replace(count) == count {
        return;
    }
    let title = tr!("Queue", "Hàng đợi");
    let title = if count == 0 {
        title.into()
    } else {
        format!("{title} · {count}")
    };
    button_title(&state.queue, &title, false);
}

unsafe fn queue_changed(state: &State) {
    update_queue_label(state);
    set_text(
        &state.status,
        tr!("Added to the play queue.", "Đã thêm vào hàng đợi."),
    );
}

unsafe fn alert(title: &str, message: &str) -> Retained<AnyObject> {
    let alert: Retained<AnyObject> = msg_send![class!(NSAlert), new];
    let title = text(title);
    let message = text(message);
    let _: () = msg_send![&*alert, setMessageText: &*title];
    let _: () = msg_send![&*alert, setInformativeText: &*message];
    alert
}

unsafe fn alert_button(alert: &AnyObject, caption: &str) {
    let title = text(caption);
    let _: Retained<AnyObject> = msg_send![alert, addButtonWithTitle: &*title];
}

unsafe fn choose_sleep_timer() -> Option<u64> {
    let panel = alert(
        tr!("Sleep timer", "Hẹn giờ tắt nhạc"),
        tr!(
            "Playback pauses when the timer ends.",
            "Nhạc sẽ tạm dừng khi hết giờ."
        ),
    );
    for title in [
        tr!("15 min", "15 phút"),
        tr!("30 min", "30 phút"),
        tr!("60 min", "60 phút"),
        tr!("Turn off", "Tắt hẹn giờ"),
        tr!("Cancel", "Hủy"),
    ] {
        alert_button(&panel, title);
    }
    let response: isize = msg_send![&*panel, runModal];
    usize::try_from(response - 1000)
        .ok()
        .and_then(|i| [15, 30, 60, 0].get(i).copied())
}

unsafe fn pause_preference(checked: bool) -> Option<bool> {
    let panel = alert(
        tr!("Playback settings", "Cài đặt phát"),
        tr!(
            "Choose what happens when you minimize the window or send it to the menu bar.",
            "Chọn cách phát khi thu nhỏ cửa sổ hoặc thu vào thanh menu."
        ),
    );
    let caption = text(tr!("Pause when minimized", "Tạm dừng khi thu nhỏ"));
    let checkbox: Retained<AnyObject> = msg_send![class!(NSButton),
        checkboxWithTitle: &*caption, target: std::ptr::null::<AnyObject>(), action: sel!(self)];
    let _: () = msg_send![&*checkbox, setState: isize::from(checked)];
    let _: () = msg_send![&*panel, setAccessoryView: &*checkbox];
    alert_button(&panel, tr!("Save", "Lưu"));
    alert_button(&panel, tr!("Cancel", "Hủy"));
    let result: isize = msg_send![&*panel, runModal];
    let state: isize = msg_send![&*checkbox, state];
    (result == 1000).then_some(state == 1)
}

unsafe fn queue_dialog(titles: &[String]) -> Option<Option<usize>> {
    let panel = alert(
        tr!("Play queue", "Hàng đợi"),
        if titles.is_empty() {
            tr!(
                "Add a track from your library or Trending.",
                "Thêm bài từ thư viện hoặc mục Thịnh hành."
            )
        } else {
            tr!(
                "Choose a queued track to play now.",
                "Chọn một bài trong hàng đợi để phát ngay."
            )
        },
    );
    if titles.is_empty() {
        alert_button(&panel, tr!("Close", "Đóng"));
        let _: isize = msg_send![&*panel, runModal];
        return None;
    }
    let items: Allocated<AnyObject> = msg_send![class!(NSPopUpButton), alloc];
    let items: Retained<AnyObject> =
        msg_send![items, initWithFrame: rect(0.0, 0.0, 300.0, 32.0), pullsDown: false];
    for (index, title) in titles.iter().enumerate() {
        let title = text(&format!("{}. {title}", index + 1));
        let _: () = msg_send![&*items, addItemWithTitle: &*title];
    }
    let _: () = msg_send![&*panel, setAccessoryView: &*items];
    alert_button(&panel, tr!("Play now", "Phát ngay"));
    alert_button(&panel, tr!("Close", "Đóng"));
    alert_button(&panel, tr!("Clear queue", "Xóa hàng đợi"));
    match msg_send![&*panel, runModal] {
        1000isize => {
            let index: isize = msg_send![&*items, indexOfSelectedItem];
            usize::try_from(index).ok().map(Some)
        }
        1002 => Some(None),
        _ => None,
    }
}

unsafe fn album_text_area(
    frame: Rect,
    content: &str,
) -> (Retained<AnyObject>, Retained<AnyObject>) {
    let scroll: Allocated<AnyObject> = msg_send![class!(NSScrollView), alloc];
    let scroll: Retained<AnyObject> = msg_send![scroll, initWithFrame: frame];
    let area: Allocated<AnyObject> = msg_send![class!(NSTextView), alloc];
    let area: Retained<AnyObject> =
        msg_send![area, initWithFrame: rect(0.0, 0.0, frame.size[0], frame.size[1])];
    let _: () = msg_send![&*scroll, setHasVerticalScroller: true];
    let _: () = msg_send![&*scroll, setBorderType: 1usize];
    let _: () = msg_send![&*scroll, setDocumentView: &*area];
    let _: () = msg_send![&*area, setRichText: false];
    let _: () = msg_send![&*area, setVerticallyResizable: true];
    let font: Retained<AnyObject> = msg_send![class!(NSFont), systemFontOfSize: 13.0f64];
    let _: () = msg_send![&*area, setFont: &*font];
    let content = text(content);
    let _: () = msg_send![&*area, setString: &*content];
    (scroll, area)
}

unsafe fn text_area_value(area: &AnyObject) -> String {
    let value: Retained<AnyObject> = msg_send![area, string];
    let pointer: *const std::ffi::c_char = msg_send![&*value, UTF8String];
    if pointer.is_null() {
        String::new()
    } else {
        CStr::from_ptr(pointer).to_string_lossy().into_owned()
    }
}

unsafe fn album_dialog() -> Option<(String, String)> {
    let panel = alert(
        tr!("Import album", "Nhập album"),
        tr!(
            "Enter an album name and paste up to 25 TikTok links, one per line.",
            "Nhập tên album và dán tối đa 25 link TikTok, mỗi dòng một link."
        ),
    );
    let root: Allocated<AnyObject> = msg_send![class!(NSView), alloc];
    let root: Retained<AnyObject> = msg_send![root, initWithFrame: rect(0.0, 0.0, 410.0, 190.0)];
    let (_, name) = rounded_field(
        &root,
        tr!("Album name", "Tên album"),
        tr!("Album name", "Tên album"),
        rect(0.0, 155.0, 410.0, 33.0),
    );
    let (scroll, area) = album_text_area(rect(0.0, 0.0, 410.0, 145.0), "");
    let caption = text(tr!("TikTok links", "Các link TikTok"));
    let _: () = msg_send![&*area, setAccessibilityLabel: &*caption];
    let _: () = msg_send![&*root, addSubview: &*scroll];
    let _: () = msg_send![&*panel, setAccessoryView: &*root];
    alert_button(&panel, tr!("Check links", "Kiểm tra link"));
    alert_button(&panel, tr!("Cancel", "Hủy"));
    let response: isize = msg_send![&*panel, runModal];
    (response == 1000).then(|| (field_string(&name), text_area_value(&area)))
}

unsafe fn review_album(batch: library::PreparedAlbum) -> String {
    let message = format!(
        "{} {} · {} {}",
        batch.tracks.len(),
        tr!("ready", "bài phát được"),
        batch.skipped,
        tr!("skipped", "bài bỏ qua")
    );
    if batch.tracks.is_empty() {
        return message;
    }
    let panel = alert(
        tr!("Review album", "Xem lại album"),
        &format!(
            "{message}\n{}",
            tr!(
                "Edit a title after its number. Delete a line to omit a track.",
                "Sửa tên sau số thứ tự. Xóa một dòng để bỏ bài đó."
            )
        ),
    );
    let titles = batch.review_text();
    let (scroll, area) = album_text_area(rect(0.0, 0.0, 420.0, 180.0), &titles);
    let _: () = msg_send![&*panel, setAccessoryView: &*scroll];
    alert_button(&panel, tr!("Save album", "Lưu album"));
    alert_button(&panel, tr!("Cancel", "Hủy"));
    let response: isize = msg_send![&*panel, runModal];
    if response != 1000 {
        return tr!("Album import canceled.", "Đã hủy nhập album.").into();
    }
    batch.save_review(&text_area_value(&area))
}

unsafe fn choose_playlist() -> Option<String> {
    let alert: Retained<AnyObject> = msg_send![class!(NSAlert), new];
    let title = text(tr!("Open album", "Mở album"));
    let _: () = msg_send![&*alert, setMessageText: &*title];
    let names = library::playlists();
    let items: Allocated<AnyObject> = msg_send![class!(NSPopUpButton), alloc];
    let items: Retained<AnyObject> =
        msg_send![items, initWithFrame: rect(0.0, 0.0, 250.0, 34.0), pullsDown: false];
    for name in std::iter::once(tr!("All favorites", "Tất cả bài yêu thích"))
        .chain(names.iter().map(String::as_str))
    {
        let label = text(name);
        let _: () = msg_send![&*items, addItemWithTitle: &*label];
    }
    let _: () = msg_send![&*alert, setAccessoryView: &*items];
    for label in [tr!("Open", "Mở"), tr!("Cancel", "Hủy")] {
        let label = text(label);
        let _: Retained<AnyObject> = msg_send![&*alert, addButtonWithTitle: &*label];
    }
    let response: isize = msg_send![&*alert, runModal];
    if response != 1000 {
        return None;
    }
    let index: isize = msg_send![&*items, indexOfSelectedItem];
    Some(
        usize::try_from(index - 1)
            .ok()
            .and_then(|index| names.get(index))
            .cloned()
            .unwrap_or_default(),
    )
}

unsafe fn save_choice() -> Option<(SourceMode, Quality)> {
    let alert: Retained<AnyObject> = msg_send![class!(NSAlert), new];
    let title = text(tr!("Save audio to Favorites", "Lưu audio vào Yêu thích"));
    let _: () = msg_send![&*alert, setMessageText: &*title];
    for label in [
        tr!("Original quality", "Chất lượng gốc"),
        tr!("MP3 HQ · Standalone sound", "MP3 HQ · Sound riêng"),
        tr!("MP3 HQ · Video edit", "MP3 HQ · Bản edit"),
        tr!("Video edit · Original quality", "Bản edit · Chất lượng gốc"),
        tr!("Cancel", "Hủy"),
    ] {
        let title = text(label);
        let _: Retained<AnyObject> = msg_send![&*alert, addButtonWithTitle: &*title];
    }
    let response: isize = msg_send![&*alert, runModal];
    match response {
        1000 => Some((SourceMode::PreferSound, Quality::Original)),
        1001 => Some((SourceMode::SoundOnly, Quality::Mp3)),
        1002 => Some((SourceMode::VideoOnly, Quality::Mp3)),
        1003 => Some((SourceMode::VideoOnly, Quality::Original)),
        _ => None,
    }
}

unsafe fn status_menu(controller: &Controller) -> Retained<AnyObject> {
    let bar: Retained<AnyObject> = msg_send![class!(NSStatusBar), systemStatusBar];
    let item: Retained<AnyObject> = msg_send![&*bar, statusItemWithLength: -1.0f64];
    let button: Retained<AnyObject> = msg_send![&*item, button];
    let title = text("♪");
    let _: () = msg_send![&*button, setTitle: &*title];
    let tooltip = text("Trend Wave");
    let _: () = msg_send![&*button, setToolTip: &*tooltip];
    let menu: Retained<AnyObject> = msg_send![class!(NSMenu), new];
    let empty = text("");
    for (label, action) in [
        (
            tr!("Open Trend Wave", "Mở Trend Wave"),
            sel!(restoreWindow:),
        ),
        (
            tr!("Play / Pause", "Phát / Tạm dừng"),
            sel!(togglePlayback:),
        ),
        (tr!("Previous", "Bài trước"), sel!(previousTrack:)),
        (tr!("Next", "Bài sau"), sel!(nextTrack:)),
        (tr!("Retry audio", "Thử lại"), sel!(retryTrack:)),
        (tr!("Quit", "Thoát"), sel!(quitPlayer:)),
    ] {
        let row: Allocated<AnyObject> = msg_send![class!(NSMenuItem), alloc];
        let label = text(label);
        let row: Retained<AnyObject> =
            msg_send![row, initWithTitle: &*label, action: action, keyEquivalent: &*empty];
        let _: () = msg_send![&*row, setTarget: controller];
        let _: () = msg_send![&*menu, addItem: &*row];
    }
    let _: () = msg_send![&*item, setMenu: &*menu];
    item
}

unsafe fn set_text(control: &AnyObject, value: &str) {
    let value = text(value);
    let _: () = msg_send![control, setStringValue: &*value];
}

unsafe fn place(parent: &AnyObject, control: &AnyObject, frame: Rect) {
    let _: () = msg_send![control, setFrame: frame];
    let _: () = msg_send![parent, addSubview: control];
}

unsafe fn select_row(table: &AnyObject, index: usize) {
    let indexes: Retained<AnyObject> = msg_send![class!(NSIndexSet), indexSetWithIndex: index];
    let _: () = msg_send![table, selectRowIndexes: &*indexes, byExtendingSelection: false];
    let _: () = msg_send![table, scrollRowToVisible: index as isize];
}

unsafe fn refresh_chart(state: &State) {
    let index = state.model.view_index();
    if state.backdrop.ivars().replace(index) != index {
        let _: () = msg_send![&*state.backdrop, setNeedsDisplay: true];
    }
    for (i, button) in state.navigation.iter().enumerate() {
        let active = i == index;
        if button.ivars().active.replace(active) != active {
            button_title(button, nav_name(i), active);
            button.paint(false);
        }
    }
    let _: () = msg_send![&*state.artwork, setImage: &*state.covers[index]];
    set_text(&state.section, &state.model.view_title());
    set_text(&state.heading, &state.model.heading());
    let rows = state.model.rows();
    let has_rows = !rows.is_empty();
    *state.rows.borrow_mut() = rows;
    let _: () = msg_send![&*state.chart, reloadData];
    if has_rows {
        select_row(&state.chart, state.model.current_index().unwrap_or(0));
    }
    let _: () = msg_send![&*state.chart_play, setEnabled: has_rows];
    let _: () = msg_send![&*state.enqueue, setEnabled: has_rows];
    let _: () = msg_send![&*state.region, setHidden: !state.model.is_trending()];
    if state.model.is_trending() {
        button_title(
            &state.region,
            &format!("{}  ▾", state.model.region().title()),
            false,
        );
    }
    let _: () = msg_send![&*state.open_source, setEnabled: has_rows];
    let _: () = msg_send![&*state.empty, setHidden: has_rows || state.model.is_trending()];
    let _: () = msg_send![&*state.scroller, setHidden: !has_rows];
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Size {
    width: f64,
    height: f64,
}

unsafe impl objc2::Encode for Size {
    const ENCODING: objc2::Encoding = objc2::Encoding::Struct(
        "CGSize",
        &[objc2::Encoding::Double, objc2::Encoding::Double],
    );
}

unsafe fn field_identifier(column: &AnyObject) -> String {
    let value: Retained<AnyObject> = msg_send![column, identifier];
    let ptr: *const std::ffi::c_char = msg_send![&*value, UTF8String];
    if ptr.is_null() {
        String::new()
    } else {
        CStr::from_ptr(ptr).to_string_lossy().into_owned()
    }
}

unsafe fn resize(control: &AnyObject, mask: usize) {
    let _: () = msg_send![control, setAutoresizingMask: mask];
}

unsafe fn color(hex: u32) -> Retained<AnyObject> {
    translucent(hex, 1.0)
}

unsafe fn translucent(hex: u32, alpha: f64) -> Retained<AnyObject> {
    let channel = |shift: u32| ((hex >> shift) & 255) as f64 / 255.0;
    msg_send![class!(NSColor), colorWithSRGBRed: channel(16), green: channel(8),
        blue: channel(0), alpha: alpha]
}

#[repr(C)]
struct CGColor {
    _private: [u8; 0],
}

unsafe impl objc2::RefEncode for CGColor {
    const ENCODING_REF: objc2::Encoding =
        objc2::Encoding::Pointer(&objc2::Encoding::Struct("CGColor", &[]));
}

unsafe fn surface(view: &AnyObject, hex: u32, radius: f64) {
    surface_color(view, &color(hex), radius);
}

unsafe fn surface_color(view: &AnyObject, fill: &AnyObject, radius: f64) {
    let _: () = msg_send![view, setWantsLayer: true];
    let layer: Retained<AnyObject> = msg_send![view, layer];
    let fill: *const CGColor = msg_send![fill, CGColor];
    let _: () = msg_send![&*layer, setBackgroundColor: fill];
    let _: () = msg_send![&*layer, setCornerRadius: radius];
    let _: () = msg_send![&*layer, setMasksToBounds: true];
}

unsafe fn view(
    parent: &AnyObject,
    frame: Rect,
    mask: usize,
    fill: u32,
    radius: f64,
) -> Retained<AnyObject> {
    let child: Retained<AnyObject> = msg_send![class!(NSView), new];
    place(parent, &child, frame);
    resize(&child, mask);
    surface(&child, fill, radius);
    child
}

const PAPER: u32 = 0xfbf1ea;
const MUTED: u32 = 0xc0a99b;
const ACCENT: u32 = 0xff9258;
const INK: u32 = 0x2a150c;
const BASE: u32 = 0x171111;
const SIDEBAR: u32 = 0x231714;
const RULE: u32 = 0x4b322a;
const ROW_HEIGHT: f64 = 40.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ButtonStyle {
    Quiet,
    Accent,
    Nav,
}

struct ButtonState {
    style: ButtonStyle,
    hovered: Cell<bool>,
    active: Cell<bool>,
}

objc2::extern_class!(
    #[unsafe(super(NSObject))]
    #[name = "NSButton"]
    struct NativeButton;
);

define_class!(
    #[unsafe(super(NativeButton, NSObject))]
    #[ivars = ButtonState]
    struct UiButton;

    impl UiButton {
        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _: &AnyObject) {
            self.ivars().hovered.set(true);
            unsafe { self.paint(false); }
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _: &AnyObject) {
            self.ivars().hovered.set(false);
            unsafe { self.paint(false); }
        }

        #[unsafe(method(highlight:))]
        fn highlight(&self, pressed: bool) {
            unsafe {
                let _: () = msg_send![super(self), highlight: pressed];
                self.paint(pressed);
            }
        }
    }
);

objc2::extern_class!(
    #[unsafe(super(NSObject))]
    #[name = "NSTableView"]
    struct NativeTrackTable;
);

define_class!(
    #[unsafe(super(NativeTrackTable, NSObject))]
    #[ivars = ()]
    struct TrackTable;

    impl TrackTable {
        #[unsafe(method_id(menuForEvent:))]
        fn menu_for_event(&self, event: &AnyObject) -> Option<Retained<AnyObject>> {
            (|| unsafe {
                let controller: Option<Retained<Controller>> = msg_send![self, target];
                let controller = controller?;
                let state = controller.ivars().borrow();
                let state = state.as_ref()?;
                let location: Point = msg_send![event, locationInWindow];
                let point: Point = msg_send![self, convertPoint: location, fromView: std::ptr::null::<AnyObject>()];
                let row: isize = msg_send![self, rowAtPoint: point];
                let removal = state.model.removal_at(usize::try_from(row).ok()?)?;
                let title = text(removal.label());
                state.context_removal.replace(Some(removal));
                select_row(&state.chart, row as usize);
                let menu: Retained<AnyObject> = msg_send![class!(NSMenu), new];
                let item: Allocated<AnyObject> = msg_send![class!(NSMenuItem), alloc];
                let empty = text("");
                let item: Retained<AnyObject> = msg_send![item, initWithTitle: &*title, action: sel!(removeTrack:), keyEquivalent: &*empty];
                let _: () = msg_send![&*item, setTarget: &*controller];
                let _: () = msg_send![&*menu, addItem: &*item];
                Some(menu)
            })()
        }
    }
);

objc2::extern_class!(
    #[unsafe(super(NSObject))]
    #[name = "NSTableHeaderView"]
    struct NativeTrackHeader;
);

define_class!(
    #[unsafe(super(NativeTrackHeader, NSObject))]
    #[ivars = ()]
    struct TrackHeader;

    impl TrackHeader {
        #[unsafe(method(isOpaque))]
        fn is_opaque(&self) -> bool { true }

        #[unsafe(method(drawRect:))]
        fn draw_header(&self, _: Rect) {
            unsafe {
                let table: Option<Retained<AnyObject>> = msg_send![self, tableView];
                let Some(table) = table else { return };
                let bounds: Rect = msg_send![self, bounds];
                let background = color(0x3a251e);
                let _: () = msg_send![&*background, setFill];
                let _: () = msg_send![class!(NSBezierPath), fillRect: bounds];
                let columns: Retained<AnyObject> = msg_send![&*table, tableColumns];
                let count: usize = msg_send![&*columns, count];
                let attributes: Retained<AnyObject> = msg_send![class!(NSMutableDictionary), new];
                let font: Retained<AnyObject> =
                    msg_send![class!(NSFont), systemFontOfSize: 12.0f64, weight: 0.23f64];
                let tint = color(MUTED);
                let font_key = text("NSFont");
                let tint_key = text("NSColor");
                let _: () = msg_send![&*attributes, setObject: &*font, forKey: &*font_key];
                let _: () = msg_send![&*attributes, setObject: &*tint, forKey: &*tint_key];

                for index in 0..count {
                    let column: Retained<AnyObject> = msg_send![&*columns, objectAtIndex: index];
                    let title: Retained<AnyObject> = msg_send![&*column, title];
                    let frame: Rect = msg_send![self, headerRectOfColumn: index as isize];
                    let size: Size = msg_send![&*title, sizeWithAttributes: &*attributes];
                    // Match the additional text inset of the row's NSTextField.
                    let inset = TRACK_CELL_INSET + 2.0;
                    let label = rect(
                        frame.origin[0] + inset,
                        frame.origin[1] + ((frame.size[1] - size.height) / 2.0).floor(),
                        (frame.size[0] - 2.0 * inset).max(0.0),
                        size.height,
                    );
                    let _: () = msg_send![&*title, drawInRect: label, withAttributes: &*attributes];
                }

                let flipped: bool = msg_send![self, isFlipped];
                let bottom = bounds.origin[1] + if flipped { bounds.size[1] - 1.0 } else { 0.0 };
                let line = translucent(PAPER, 0.13);
                let _: () = msg_send![&*line, setFill];
                let _: () = msg_send![class!(NSBezierPath),
                    fillRect: rect(bounds.origin[0], bottom, bounds.size[0], 1.0)];
            }
        }
    }
);

objc2::extern_class!(
    #[unsafe(super(NSObject))]
    #[name = "NSTableRowView"]
    struct NativeTrackRow;
);

define_class!(
    #[unsafe(super(NativeTrackRow, NSObject))]
    #[ivars = ()]
    struct TrackRow;

    impl TrackRow {
        #[unsafe(method(drawSelectionInRect:))]
        fn draw_selection(&self, _: Rect) {
            unsafe {
                let bounds: Rect = msg_send![self, bounds];
                let selection = color(0x563326);
                let _: () = msg_send![&*selection, setFill];
                let frame = rect(0.0, 2.0, bounds.size[0], (bounds.size[1] - 4.0).max(0.0));
                let path: Retained<AnyObject> = msg_send![class!(NSBezierPath),
                    bezierPathWithRoundedRect: frame, xRadius: 7.0f64, yRadius: 7.0f64];
                let _: () = msg_send![&*path, fill];
            }
        }
    }
);

impl UiButton {
    unsafe fn paint(&self, pressed: bool) {
        let hovered = self.ivars().hovered.get();
        let fill = match (
            self.ivars().style,
            self.ivars().active.get(),
            hovered,
            pressed,
        ) {
            (ButtonStyle::Accent, _, _, true) => 0xe36f38,
            (ButtonStyle::Accent, _, true, _) => 0xffac79,
            (ButtonStyle::Accent, _, _, _) => ACCENT,
            (_, _, _, true) => 0x664031,
            (_, true, _, _) => 0x502f21,
            (_, _, true, _) => 0x4d2f25,
            (ButtonStyle::Quiet, _, _, _) => 0x382720,
            (ButtonStyle::Nav, _, _, _) => {
                surface_color(self, &translucent(SIDEBAR, 0.0), 8.0);
                return;
            }
        };
        surface(self, fill, 8.0);
    }
}

unsafe fn label(
    parent: &AnyObject,
    caption: &str,
    frame: Rect,
    mask: usize,
    size: f64,
    weight: f64,
    tint: u32,
) -> Retained<AnyObject> {
    let caption = text(caption);
    let label: Retained<AnyObject> = msg_send![class!(NSTextField), labelWithString: &*caption];
    let font: Retained<AnyObject> =
        msg_send![class!(NSFont), systemFontOfSize: size, weight: weight];
    let tint = color(tint);
    let _: () = msg_send![&*label, setFont: &*font];
    let _: () = msg_send![&*label, setTextColor: &*tint];
    let _: () = msg_send![&*label, setLineBreakMode: 4usize];
    let Size { height, .. } = msg_send![&*label, intrinsicContentSize];
    let centered = rect(
        frame.origin[0],
        frame.origin[1] + ((frame.size[1] - height) / 2.0).floor(),
        frame.size[0],
        height,
    );
    place(parent, &label, centered);
    resize(&label, mask);
    label
}

unsafe fn button_title(control: &UiButton, title: &str, active: bool) {
    let style = control.ivars().style;
    let attrs: Retained<AnyObject> = msg_send![class!(NSMutableDictionary), new];
    let foreground = text("NSColor");
    let font_key = text("NSFont");
    let tint = color(match (style, active) {
        (ButtonStyle::Accent, _) => INK,
        (_, true) => ACCENT,
        (ButtonStyle::Nav, false) => MUTED,
        _ => PAPER,
    });
    let font: Retained<AnyObject> =
        msg_send![class!(NSFont), systemFontOfSize: 13.0f64, weight: 0.2f64];
    let _: () = msg_send![&*attrs, setObject: &*tint, forKey: &*foreground];
    let _: () = msg_send![&*attrs, setObject: &*font, forKey: &*font_key];
    let value = text(title);
    let a11y_title = value.clone();
    let attributed: Allocated<AnyObject> = msg_send![class!(NSAttributedString), alloc];
    let attributed: Retained<AnyObject> =
        msg_send![attributed, initWithString: &*value, attributes: &*attrs];
    let _: () = msg_send![control, setAttributedTitle: &*attributed];
    let _: () = msg_send![control, setAccessibilityLabel: &*a11y_title];
}

unsafe fn action(
    parent: &AnyObject,
    target: &AnyObject,
    title: &str,
    selector: objc2::runtime::Sel,
    frame: Rect,
    mask: usize,
    style: ButtonStyle,
) -> Retained<UiButton> {
    let allocated = UiButton::alloc().set_ivars(ButtonState {
        style,
        hovered: Cell::new(false),
        active: Cell::new(false),
    });
    let control: Retained<UiButton> = msg_send![super(allocated), initWithFrame: frame];
    let _: () = msg_send![&*control, setTarget: target];
    let _: () = msg_send![&*control, setAction: selector];
    let _: () = msg_send![&*control, setBordered: false];
    let cell: Retained<AnyObject> = msg_send![&*control, cell];
    let _: () = msg_send![&*cell, setHighlightsBy: 0usize];
    let tracking: Allocated<AnyObject> = msg_send![class!(NSTrackingArea), alloc];
    let tracking: Retained<AnyObject> = msg_send![tracking,
        initWithRect: rect(0.0, 0.0, 0.0, 0.0), options: 0x221usize, owner: &*control,
        userInfo: std::ptr::null::<AnyObject>()];
    let _: () = msg_send![&*control, addTrackingArea: &*tracking];
    place(parent, &control, frame);
    resize(&control, mask);
    button_title(&control, title, false);
    control.paint(false);
    control
}

unsafe fn symbol(control: &UiButton, name: &str, spoken: &str, tint: u32) {
    let name = text(name);
    let title = text(spoken);
    let image: Option<Retained<AnyObject>> = msg_send![class!(NSImage), imageWithSystemSymbolName: &*name, accessibilityDescription: &*title];
    let Some(image) = image else {
        button_title(control, spoken, false);
        return;
    };
    let tint = color(tint);
    let _: () = msg_send![control, setImage: &*image];
    let _: () = msg_send![control, setImagePosition: 1usize];
    let _: () = msg_send![control, setContentTintColor: &*tint];
    let _: () = msg_send![control, setAccessibilityLabel: &*title];
    let _: () = msg_send![control, setToolTip: &*title];
}

unsafe fn border(view: &AnyObject, tint: u32) {
    border_color(view, &color(tint));
}

unsafe fn border_color(view: &AnyObject, tint: &AnyObject) {
    let layer: Retained<AnyObject> = msg_send![view, layer];
    let tint: *const CGColor = msg_send![tint, CGColor];
    let _: () = msg_send![&*layer, setBorderColor: tint];
    let _: () = msg_send![&*layer, setBorderWidth: 1.0f64];
}

objc2::extern_class!(
    #[unsafe(super(NSObject))]
    #[name = "NSTextField"]
    struct NativeField;
);

define_class!(
    #[unsafe(super(NativeField, NSObject))]
    #[ivars = ()]
    struct ImportField;

    impl ImportField {
        #[unsafe(method(becomeFirstResponder))]
        fn focus(&self) -> bool {
            unsafe {
                let accepted: bool = msg_send![super(self), becomeFirstResponder];
                if accepted {
                    self.rim(0xe2804d);
                    let editor: Option<Retained<AnyObject>> = msg_send![self, currentEditor];
                    if let Some(editor) = editor {
                        let tint = color(ACCENT);
                        let _: () = msg_send![&*editor, setInsertionPointColor: &*tint];
                    }
                }
                accepted
            }
        }

        #[unsafe(method(textDidEndEditing:))]
        fn end_edit(&self, notification: &AnyObject) {
            unsafe {
                self.rim(RULE);
                let _: () = msg_send![super(self), textDidEndEditing: notification];
            }
        }
    }
);

impl ImportField {
    unsafe fn rim(&self, tint: u32) {
        let parent: Option<Retained<AnyObject>> = msg_send![self, superview];
        if let Some(parent) = parent {
            border(&parent, tint);
        }
    }
}

unsafe fn rounded_field(
    parent: &AnyObject,
    placeholder: &str,
    title: &str,
    frame: Rect,
) -> (Retained<AnyObject>, Retained<ImportField>) {
    let shell = view(parent, frame, 0, 0x2e201c, 9.0);
    border(&shell, RULE);
    let field = ImportField::alloc().set_ivars(());
    let field: Retained<ImportField> =
        msg_send![super(field), initWithFrame: rect(0.0, 0.0, 10.0, 10.0)];
    let accessible = text(title);
    let placeholder = text(placeholder);
    let font: Retained<AnyObject> =
        msg_send![class!(NSFont), systemFontOfSize: 13.0f64, weight: 0.0f64];
    let foreground = color(PAPER);
    let _: () = msg_send![&*field, setFont: &*font];
    let _: () = msg_send![&*field, setTextColor: &*foreground];
    let color_key = text("NSColor");
    let placeholder_color = color(0xad9283);
    let attributes: Retained<AnyObject> = msg_send![class!(NSDictionary),
        dictionaryWithObject: &*placeholder_color, forKey: &*color_key];
    let placeholder_attr: Allocated<AnyObject> = msg_send![class!(NSAttributedString), alloc];
    let placeholder_attr: Retained<AnyObject> = msg_send![placeholder_attr,
        initWithString: &*placeholder, attributes: &*attributes];
    let _: () = msg_send![&*field, setPlaceholderAttributedString: &*placeholder_attr];
    let _: () = msg_send![&*field, setAccessibilityLabel: &*accessible];
    let _: () = msg_send![&*field, setBordered: false];
    let _: () = msg_send![&*field, setBezeled: false];
    let _: () = msg_send![&*field, setDrawsBackground: false];
    let _: () = msg_send![&*field, setFocusRingType: 1usize];
    let _: () = msg_send![&*field, setUsesSingleLineMode: true];
    let _: () = msg_send![&*field, setMaximumNumberOfLines: 1isize];
    let cell: Retained<AnyObject> = msg_send![&*field, cell];
    // The field editor must scroll for long values because the shell is one line tall.
    let _: () = msg_send![&*cell, setWraps: false];
    let _: () = msg_send![&*cell, setLineBreakMode: 2usize];
    let _: () = msg_send![&*cell, setScrollable: true];
    let Size { height, .. } = msg_send![&*field, intrinsicContentSize];
    place(
        &shell,
        &field,
        rect(
            10.0,
            ((frame.size[1] - height) / 2.0).floor(),
            frame.size[0] - 20.0,
            height,
        ),
    );
    (shell, field)
}

enum Import {
    Album { name: String, link: String },
    Play { link: String, edit: bool },
    Queue(String),
}

struct ImportForm {
    input: Retained<ImportField>,
    album: Retained<ImportField>,
    album_label: Retained<AnyObject>,
    album_shell: Retained<AnyObject>,
    choices: [Retained<UiButton>; 4],
    submit: Retained<UiButton>,
    message: Retained<AnyObject>,
    mode: Cell<usize>,
    result: RefCell<Option<Import>>,
}

objc2::extern_class!(
    #[unsafe(super(NSObject))]
    #[name = "NSPanel"]
    struct NativePanel;
);

define_class!(
    #[unsafe(super(NativePanel, NSObject))]
    #[ivars = ()]
    struct ImportPanel;

    impl ImportPanel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool { true }
    }
);

define_class!(
    #[unsafe(super(NSObject))]
    #[ivars = RefCell<Option<ImportForm>>]
    struct ImportController;

    impl ImportController {
        #[unsafe(method(chooseImport:))]
        fn choose(&self, sender: &AnyObject) {
            if let Some(form) = self.ivars().borrow().as_ref() {
                let tag: isize = unsafe { msg_send![sender, tag] };
                if let Ok(mode) = usize::try_from(tag) {
                    unsafe { select_import_mode(form, mode); }
                }
            }
        }

        #[unsafe(method(cancelImport:))]
        fn cancel(&self, _: &AnyObject) {
            unsafe { end_import(); }
        }

        #[unsafe(method(submitImport:))]
        fn submit(&self, _: &AnyObject) {
            if let Some(form) = self.ivars().borrow().as_ref() {
                unsafe {
                    let link = field_string(&form.input).trim().to_owned();
                    let name = field_string(&form.album).trim().to_owned();
                    let mode = form.mode.get();
                    if link.len() > 2048 || !url::Url::parse(&link).is_ok_and(|url| crate::catalog::page_allowed(&url)) {
                        import_error(form, &form.input, tr!("Paste a valid TikTok link.", "Hãy dán link TikTok hợp lệ."));
                        return;
                    }
                    if mode == 0 && name.is_empty() {
                        import_error(form, &form.album, tr!("Enter an album name.", "Hãy nhập tên album."));
                        return;
                    }
                    form.result.replace(Some(if mode == 0 { Import::Album { name, link } }
                        else if mode == 3 { Import::Queue(link) } else { Import::Play { link, edit: mode == 2 } }));
                    end_import();
                }
            }
        }
    }
);

unsafe fn end_import() {
    let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
    let _: () = msg_send![&*app, stopModal];
}

unsafe fn import_error(form: &ImportForm, field: &ImportField, message: &str) {
    set_text(&form.message, message);
    let window: Retained<AnyObject> = msg_send![field, window];
    let _: bool = msg_send![&*window, makeFirstResponder: field];
}

fn import_choice(index: usize) -> &'static str {
    [
        tr!("Save to album", "Lưu vào album"),
        tr!("Play sound", "Phát sound"),
        tr!("Play video edit", "Phát bản edit"),
        tr!("Queue", "Xếp hàng"),
    ][index]
}

unsafe fn select_import_mode(form: &ImportForm, mode: usize) {
    form.mode.set(mode);
    set_text(&form.message, "");
    for (index, button) in form.choices.iter().enumerate() {
        button.ivars().active.set(index == mode);
        button_title(button, import_choice(index), index == mode);
        button.paint(false);
    }
    let _: () = msg_send![&*form.album_shell, setHidden: mode != 0];
    let _: () = msg_send![&*form.album_label, setHidden: mode != 0];
    let next: &AnyObject = if mode == 0 { &form.album } else { &form.submit };
    let _: () = msg_send![&*form.input, setNextKeyView: next];
    button_title(
        &form.submit,
        if mode == 0 {
            tr!("Save to album", "Lưu vào album")
        } else if mode == 3 {
            tr!("Queue", "Xếp hàng")
        } else {
            tr!("Play", "Phát ngay")
        },
        false,
    );
}

unsafe fn import_dialog(owner: &AnyObject) -> Option<Import> {
    let frame: Rect = msg_send![owner, frame];
    let width = 464.0;
    let height = 330.0;
    let window_frame = rect(
        frame.origin[0] + (frame.size[0] - width) / 2.0,
        frame.origin[1] + (frame.size[1] - height) / 2.0,
        width,
        height,
    );
    let panel = ImportPanel::alloc().set_ivars(());
    let panel: Retained<ImportPanel> = msg_send![super(panel),
        initWithContentRect: window_frame, styleMask: 0usize, backing: 2usize, defer: false];
    let _: () = msg_send![&*panel, setReleasedWhenClosed: false];
    let _: () = msg_send![&*panel, setOpaque: false];
    let _: () = msg_send![&*panel, setHasShadow: true];
    let _: () = msg_send![&*panel, setMovableByWindowBackground: true];
    let appearance: Retained<AnyObject> = msg_send![owner, appearance];
    let _: () = msg_send![&*panel, setAppearance: &*appearance];
    let clear: Retained<AnyObject> = msg_send![class!(NSColor), clearColor];
    let _: () = msg_send![&*panel, setBackgroundColor: &*clear];
    let parent: Retained<AnyObject> = msg_send![&*panel, contentView];
    let root = glass(&parent, rect(0.0, 0.0, width, height), 0, 19.0, true);
    let target = ImportController::alloc().set_ivars(RefCell::new(None));
    let target: Retained<ImportController> = msg_send![super(target), init];

    label(
        &root,
        tr!("Add from TikTok", "Thêm từ TikTok"),
        rect(22.0, 274.0, 418.0, 37.0),
        0,
        21.0,
        0.42,
        PAPER,
    );
    label(
        &root,
        tr!("TikTok link", "Link TikTok"),
        rect(22.0, 247.0, 418.0, 19.0),
        0,
        11.0,
        0.27,
        MUTED,
    );
    let (_, input) = rounded_field(
        &root,
        "https://www.tiktok.com/…",
        tr!("TikTok link", "Link TikTok"),
        rect(22.0, 204.0, 420.0, 38.0),
    );

    let choices = std::array::from_fn(|index| {
        let button = action(
            &root,
            &target,
            import_choice(index),
            sel!(chooseImport:),
            rect(22.0 + index as f64 * 107.0, 157.0, 99.0, 31.0),
            0,
            ButtonStyle::Quiet,
        );
        let _: () = msg_send![&*button, setTag: index as isize];
        button
    });
    let album_label = label(
        &root,
        tr!("Album name", "Tên album"),
        rect(22.0, 127.0, 418.0, 20.0),
        0,
        11.0,
        0.27,
        MUTED,
    );
    let (album_shell, album) = rounded_field(
        &root,
        tr!("e.g. Weekend mix", "Ví dụ: Nhạc cuối tuần"),
        tr!("Album name", "Tên album"),
        rect(22.0, 84.0, 420.0, 38.0),
    );
    let message = label(
        &root,
        "",
        rect(22.0, 56.0, 420.0, 23.0),
        0,
        12.0,
        0.15,
        0xffb5a4,
    );
    view(&root, rect(22.0, 55.0, 420.0, 1.0), 0, RULE, 0.0);
    let cancel = action(
        &root,
        &target,
        tr!("Cancel", "Hủy"),
        sel!(cancelImport:),
        rect(230.0, 17.0, 78.0, 34.0),
        0,
        ButtonStyle::Quiet,
    );
    let submit = action(
        &root,
        &target,
        import_choice(0),
        sel!(submitImport:),
        rect(316.0, 17.0, 126.0, 34.0),
        0,
        ButtonStyle::Accent,
    );
    let escape = text("\x1b");
    let enter = text("\r");
    let _: () = msg_send![&*cancel, setKeyEquivalent: &*escape];
    let _: () = msg_send![&*submit, setKeyEquivalent: &*enter];
    let _: () = msg_send![&*input, setNextKeyView: &*album];
    let _: () = msg_send![&*album, setNextKeyView: &*input];
    let _: () = msg_send![&*panel, setInitialFirstResponder: &*input];
    let _: bool = msg_send![&*panel, makeFirstResponder: &*input];

    let form = ImportForm {
        input,
        album,
        album_label,
        album_shell,
        choices,
        submit,
        message,
        mode: Cell::new(0),
        result: RefCell::new(None),
    };
    select_import_mode(&form, 0);
    *target.ivars().borrow_mut() = Some(form);
    let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
    let _: isize = msg_send![&*app, runModalForWindow: &*panel];
    let _: () = msg_send![&*panel, orderOut: &*target];
    let result = target.ivars().borrow().as_ref()?.result.take();
    result
}

unsafe fn cover_images() -> [Retained<AnyObject>; 3] {
    let bytes = include_bytes!("../../assets/collection-art.jpg");
    let data: Retained<AnyObject> = msg_send![class!(NSData), dataWithBytes: bytes.as_ptr().cast::<std::ffi::c_void>(), length: bytes.len()];
    let atlas: Allocated<AnyObject> = msg_send![class!(NSImage), alloc];
    let atlas: Retained<AnyObject> = msg_send![atlas, initWithData: &*data];
    let Size { width, height } = msg_send![&*atlas, size];
    let side = width / 3.0;
    std::array::from_fn(|index| {
        let image: Allocated<AnyObject> = msg_send![class!(NSImage), alloc];
        let image: Retained<AnyObject> =
            msg_send![image, initWithSize: Size { width: 144.0, height: 144.0 }];
        let _: () = msg_send![&*image, lockFocus];
        let _: () = msg_send![&*atlas, drawInRect: rect(0.0, 0.0, 144.0, 144.0),
            fromRect: rect([1.0, 2.0, 0.0][index] * side, (height - side) / 2.0, side, side),
            operation: 2usize, fraction: 1.0f64];
        let _: () = msg_send![&*image, unlockFocus];
        image
    })
}

unsafe fn install_menu(app: &AnyObject) {
    let menu: Retained<AnyObject> = msg_send![class!(NSMenu), new];
    for (name, items) in [
        (
            "Trend Wave",
            vec![(
                tr!("Quit Trend Wave", "Thoát Trend Wave"),
                sel!(terminate:),
                "q",
            )],
        ),
        (
            tr!("Edit", "Sửa"),
            vec![
                (tr!("Cut", "Cắt"), sel!(cut:), "x"),
                (tr!("Copy", "Sao chép"), sel!(copy:), "c"),
                (tr!("Paste", "Dán"), sel!(paste:), "v"),
                (tr!("Select All", "Chọn tất cả"), sel!(selectAll:), "a"),
            ],
        ),
    ] {
        let name = text(name);
        let submenu: Retained<AnyObject> = msg_send![class!(NSMenu), new];
        let _: () = msg_send![&*submenu, setTitle: &*name];
        for (title, selector, key) in items {
            let title = text(title);
            let key = text(key);
            let _: Retained<AnyObject> = msg_send![&*submenu, addItemWithTitle: &*title, action: selector, keyEquivalent: &*key];
        }
        let item: Retained<AnyObject> = msg_send![class!(NSMenuItem), new];
        let _: () = msg_send![&*item, setSubmenu: &*submenu];
        let _: () = msg_send![&*menu, addItem: &*item];
    }
    let _: () = msg_send![app, setMainMenu: &*menu];
}

objc2::extern_class!(
    #[unsafe(super(NSObject))]
    #[name = "NSView"]
    struct NativeView;
);

define_class!(
    #[unsafe(super(NativeView, NSObject))]
    #[ivars = Cell<usize>]
    struct AmbientBackdrop;

    impl AmbientBackdrop {
        #[unsafe(method(drawRect:))]
        fn draw(&self, _: Rect) {
            unsafe {
                let bounds: Rect = msg_send![self, bounds];
                let top = color([0x573126, 0x503028, 0x573126][self.ivars().get()]);
                let bottom = color(0x170f12);
                let gradient: Allocated<AnyObject> = msg_send![class!(NSGradient), alloc];
                let gradient: Retained<AnyObject> = msg_send![gradient, initWithStartingColor: &*bottom,
                    endingColor: &*top];
                let _: () = msg_send![&*gradient, drawInRect: bounds, angle: 125.0f64];
            }
        }
    }
);

unsafe fn plain(parent: &AnyObject, frame: Rect, mask: usize) -> Retained<AnyObject> {
    let child: Retained<AnyObject> = msg_send![class!(NSView), new];
    place(parent, &child, frame);
    resize(&child, mask);
    child
}

define_class!(
    #[unsafe(super(NativeView, NSObject))]
    #[ivars = (f64, bool)]
    struct TintedPanel;

    impl TintedPanel {
        #[unsafe(method(drawRect:))]
        fn draw(&self, _: Rect) {
            unsafe {
                let bounds: Rect = msg_send![self, bounds];
                let (radius, modal) = *self.ivars();
                let frame = rect(0.5, 0.5, (bounds.size[0] - 1.0).max(0.0), (bounds.size[1] - 1.0).max(0.0));
                let bezel: Retained<AnyObject> = msg_send![class!(NSBezierPath),
                    bezierPathWithRoundedRect: frame, xRadius: radius, yRadius: radius];
                let fill = translucent(0x271914, if modal { 0.98 } else { 0.55 });
                let _: () = msg_send![&*fill, setFill];
                let _: () = msg_send![&*bezel, fill];
                let border = translucent(0xffc49f, 0.20);
                let _: () = msg_send![&*border, setStroke];
                let _: () = msg_send![&*bezel, setLineWidth: 1.0f64];
                let _: () = msg_send![&*bezel, stroke];
            }
        }
    }
);

unsafe fn glass(
    parent: &AnyObject,
    frame: Rect,
    mask: usize,
    radius: f64,
    modal: bool,
) -> Retained<TintedPanel> {
    let panel = TintedPanel::alloc().set_ivars((radius, modal));
    let panel: Retained<TintedPanel> = msg_send![super(panel), initWithFrame: frame];
    // Warm translucent panels share the window backing store, without blur surfaces.
    place(parent, &panel, frame);
    resize(&panel, mask);
    panel
}

unsafe fn layout_content(state: &State) {
    let parent: Retained<AnyObject> = msg_send![&*state.window, contentView];
    let bounds: Rect = msg_send![&*parent, bounds];
    let available = bounds.size[0] - RAIL_WIDTH;
    let width = (available - 56.0).min(1100.0);
    let x = RAIL_WIDTH + (available - width) / 2.0;
    let _: () = msg_send![&*state.content, setFrame: rect(x, 78.0, width, bounds.size[1] - 78.0)];
}

unsafe fn track_cell(
    table: &AnyObject,
    column: &AnyObject,
    rank: &str,
    title: &str,
    detail: &str,
) -> Retained<AnyObject> {
    let name = field_identifier(column);
    let (value, weight, tint) = match name.as_str() {
        "rank" => (rank, 0.0, MUTED),
        "detail" => (detail, 0.0, MUTED),
        _ => (title, 0.32, PAPER),
    };
    let identifier: Retained<AnyObject> = msg_send![column, identifier];
    let reused: Option<Retained<AnyObject>> = msg_send![table, makeViewWithIdentifier: &*identifier,
        owner: std::ptr::null::<AnyObject>()];
    if let Some(cell) = reused {
        let field: Retained<AnyObject> = msg_send![&*cell, textField];
        set_text(&field, value);
        return cell;
    }

    let width: f64 = msg_send![column, width];
    let cell: Allocated<AnyObject> = msg_send![class!(NSTableCellView), alloc];
    let cell: Retained<AnyObject> =
        msg_send![cell, initWithFrame: rect(0.0, 0.0, width, ROW_HEIGHT)];
    let _: () = msg_send![&*cell, setIdentifier: &*identifier];
    let field = label(
        &cell,
        value,
        rect(
            TRACK_CELL_INSET,
            0.0,
            (width - 2.0 * TRACK_CELL_INSET).max(0.0),
            ROW_HEIGHT,
        ),
        WIDE,
        13.0,
        weight,
        tint,
    );
    let _: () = msg_send![&*cell, setTextField: &*field];
    cell
}

const NAV_NAMES: [(&str, &str, f64); 3] = [
    ("Favorites", "Yêu thích", 507.0),
    ("Albums…", "Album…", 461.0),
    ("Trending", "Thịnh hành", 415.0),
];

fn nav_name(index: usize) -> &'static str {
    let (en, vi, _) = NAV_NAMES[index];
    match crate::language::current() {
        crate::language::Language::English => en,
        crate::language::Language::Vietnamese => vi,
    }
}

const MAIN_WINDOW_MIN: Size = Size {
    width: 920.0,
    height: 582.0,
};

pub fn run() {
    let (app, timer, _status_item, _controller) = autoreleasepool(|_| unsafe {
        let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
        let _: bool = msg_send![&*app, setActivationPolicy: 0isize];
        let window: Allocated<AnyObject> = msg_send![class!(NSWindow), alloc];
        let window: Retained<AnyObject> = msg_send![
            window, initWithContentRect: rect(0.0, 0.0, 1120.0, 728.0),
            styleMask: 15usize, backing: 2usize, defer: false
        ];
        let _: () = msg_send![&*window, setContentMinSize: MAIN_WINDOW_MIN];
        let _: () = msg_send![&*window, setReleasedWhenClosed: false];
        let title = text("Trend Wave");
        let _: () = msg_send![&*window, setTitle: &*title];
        let dark = text("NSAppearanceNameDarkAqua");
        let appearance: Retained<AnyObject> =
            msg_send![class!(NSAppearance), appearanceNamed: &*dark];
        let _: () = msg_send![&*window, setAppearance: &*appearance];
        let background = color(BASE);
        let _: () = msg_send![&*window, setBackgroundColor: &*background];
        let parent: Retained<AnyObject> = msg_send![&*window, contentView];
        let controller = Controller::alloc().set_ivars(RefCell::new(None));
        let controller: Retained<Controller> = msg_send![super(controller), init];
        let _: () = msg_send![&*window, setDelegate: &*controller];
        install_menu(&app);
        let model = Model::new();
        let backdrop = AmbientBackdrop::alloc().set_ivars(Cell::new(0));
        let backdrop: Retained<AmbientBackdrop> = msg_send![super(backdrop), init];
        place(&parent, &backdrop, rect(0.0, 0.0, 1120.0, 728.0));
        resize(&backdrop, WIDE | TALL);

        let rail = glass(&parent, rect(10.0, 91.0, 198.0, 627.0), TALL, 20.0, false);
        let badge = view(&rail, rect(18.0, 574.0, 36.0, 36.0), TOP, 0x543022, 10.0);
        label(
            &badge,
            "♫",
            rect(10.0, 0.0, 20.0, 36.0),
            0,
            18.0,
            0.5,
            ACCENT,
        );
        label(
            &rail,
            "Trend Wave",
            rect(64.0, 574.0, 123.0, 36.0),
            TOP,
            19.0,
            0.36,
            PAPER,
        );
        label(
            &rail,
            tr!("LIBRARY", "THƯ VIỆN"),
            rect(22.0, 548.0, 162.0, 20.0),
            TOP,
            10.0,
            0.54,
            MUTED,
        );
        let actions = [
            sel!(toggleLibrary:),
            sel!(openPlaylist:),
            sel!(openTrending:),
        ];
        let navigation = std::array::from_fn(|i| {
            let y = NAV_NAMES[i].2;
            let name = nav_name(i);
            action(
                &rail,
                &controller,
                name,
                actions[i],
                rect(14.0, y, 170.0, 37.0),
                TOP,
                ButtonStyle::Nav,
            )
        });
        for (caption, selector, y) in [
            (
                tr!("Import album…", "Nhập album…"),
                sel!(importAlbum:),
                369.0,
            ),
            (
                tr!("Playback settings…", "Cài đặt phát…"),
                sel!(playbackSettings:),
                323.0,
            ),
            (tr!("Sleep timer…", "Hẹn giờ…"), sel!(sleepTimer:), 277.0),
        ] {
            action(
                &rail,
                &controller,
                caption,
                selector,
                rect(14.0, y, 170.0, 37.0),
                TOP,
                ButtonStyle::Nav,
            );
        }
        view(&rail, rect(20.0, 141.0, 166.0, 1.0), 0, RULE, 0.0);
        action(
            &rail,
            &controller,
            tr!("Saved files", "Tệp đã lưu"),
            sel!(openFiles:),
            rect(14.0, 101.0, 170.0, 34.0),
            0,
            ButtonStyle::Nav,
        );
        action(
            &rail,
            &controller,
            tr!("Language", "Ngôn ngữ"),
            sel!(chooseLanguage:),
            rect(14.0, 60.0, 170.0, 34.0),
            0,
            ButtonStyle::Nav,
        );
        let update_button = action(
            &rail,
            &controller,
            crate::updates::button_label(),
            sel!(checkUpdates:),
            rect(14.0, 19.0, 170.0, 34.0),
            0,
            ButtonStyle::Nav,
        );

        let main = plain(&parent, rect(234.0, 78.0, 858.0, 650.0), 0);
        let hero = glass(
            &main,
            rect(0.0, 460.0, 858.0, 161.0),
            TOP | WIDE,
            21.0,
            false,
        );
        let covers = cover_images();
        let artwork: Retained<AnyObject> = msg_send![class!(NSImageView), new];
        place(&hero, &artwork, rect(14.0, 14.0, 133.0, 133.0));
        let _: () = msg_send![&*artwork, setImageScaling: 0usize];
        surface(&artwork, SIDEBAR, 9.0);
        let section = label(
            &hero,
            &model.view_title(),
            rect(169.0, 71.0, 489.0, 44.0),
            WIDE,
            29.0,
            0.36,
            PAPER,
        );
        let heading = label(
            &hero,
            &model.heading(),
            rect(170.0, 39.0, 489.0, 24.0),
            WIDE,
            12.0,
            0.1,
            MUTED,
        );
        action(
            &hero,
            &controller,
            tr!("+  Add TikTok link", "+  Thêm link TikTok"),
            sel!(importLink:),
            rect(676.0, 64.0, 163.0, 36.0),
            RIGHT,
            ButtonStyle::Accent,
        );

        label(
            &main,
            tr!("Tracks", "Danh sách bài"),
            rect(0.0, 394.0, 204.0, 38.0),
            TOP,
            19.0,
            0.36,
            PAPER,
        );
        let region = action(
            &hero,
            &controller,
            model.region().title(),
            sel!(showTrending:),
            rect(700.0, 25.0, 139.0, 28.0),
            RIGHT,
            ButtonStyle::Quiet,
        );
        let enqueue = action(
            &main,
            &controller,
            tr!("Queue track", "Thêm vào hàng đợi"),
            sel!(queueTrack:),
            rect(472.0, 395.0, 132.0, 33.0),
            TOP | RIGHT,
            ButtonStyle::Quiet,
        );
        let open_source = action(
            &main,
            &controller,
            tr!("Open on TikTok", "Mở trên TikTok"),
            sel!(openSource:),
            rect(612.0, 395.0, 116.0, 33.0),
            TOP | RIGHT,
            ButtonStyle::Quiet,
        );
        let chart_play = action(
            &main,
            &controller,
            tr!("Play selected", "Phát bài đã chọn"),
            sel!(playChart:),
            rect(736.0, 395.0, 122.0, 33.0),
            TOP | RIGHT,
            ButtonStyle::Quiet,
        );

        let table = TrackTable::alloc().set_ivars(());
        let table: Retained<TrackTable> = msg_send![super(table), init];
        for (key, title, width, resize) in [
            ("rank", "#", 55.0f64, 0usize),
            ("track", tr!("Track", "Tên bài"), 501.0, 1),
            ("detail", tr!("Details", "Chi tiết"), 246.0, 1),
        ] {
            let column: Allocated<AnyObject> = msg_send![class!(NSTableColumn), alloc];
            let identifier = text(key);
            let column: Retained<AnyObject> = msg_send![column, initWithIdentifier: &*identifier];
            let title = text(title);
            let _: () = msg_send![&*column, setTitle: &*title];
            let _: () = msg_send![&*column, setWidth: width];
            let _: () =
                msg_send![&*column, setMinWidth: if key == "track" { 224.0f64 } else { 48.0 }];
            let _: () = msg_send![&*column, setResizingMask: resize];
            let _: () = msg_send![&*table, addTableColumn: &*column];
        }
        let _: () = msg_send![&*table, setStyle: 4isize];
        let background: Retained<AnyObject> = msg_send![class!(NSColor), clearColor];
        let _: () = msg_send![&*table, setBackgroundColor: &*background];
        let header = TrackHeader::alloc().set_ivars(());
        let header: Retained<TrackHeader> =
            msg_send![super(header), initWithFrame: rect(0.0, 0.0, 858.0, 32.0)];
        let _: () = msg_send![&*table, setHeaderView: &*header];
        let _: () = msg_send![&*table, setColumnAutoresizingStyle: 1usize];
        let _: () = msg_send![&*table, setRowHeight: ROW_HEIGHT];
        let _: () = msg_send![&*table, setIntercellSpacing: Size { width: 0.0, height: 2.0 }];
        let _: () = msg_send![&*table, setDataSource: &*controller];
        let _: () = msg_send![&*table, setDelegate: &*controller];
        let _: () = msg_send![&*table, setTarget: &*controller];
        let _: () = msg_send![&*table, setDoubleAction: sel!(playClickedTrack:)];
        let scroller: Retained<AnyObject> = msg_send![class!(NSScrollView), new];
        place(&main, &scroller, rect(0.0, 18.0, 858.0, 361.0));
        resize(&scroller, WIDE | TALL);
        let _: () = msg_send![&*scroller, setDrawsBackground: false];
        let _: () = msg_send![&*scroller, setDocumentView: &*table];
        let _: () = msg_send![&*scroller, setHasVerticalScroller: true];
        let _: () = msg_send![&*scroller, setAutohidesScrollers: true];
        let _: () = msg_send![&*scroller, setScrollerStyle: 1isize];
        let empty = label(
            &main,
            tr!(
                "No tracks here yet. Add a TikTok link to start your library.",
                "Chưa có bài nào. Thêm link TikTok để bắt đầu thư viện."
            ),
            rect(0.0, 280.0, 858.0, 32.0),
            TOP | WIDE,
            13.0,
            0.0,
            MUTED,
        );
        let _: () = msg_send![&*empty, setAlignment: 2usize];

        let player = glass(&parent, rect(10.0, 10.0, 1100.0, 68.0), WIDE, 21.0, false);
        let player_badge = view(&player, rect(20.0, 16.0, 36.0, 36.0), 0, 0x502f21, 8.0);
        label(
            &player_badge,
            "♫",
            rect(10.0, 0.0, 20.0, 36.0),
            0,
            16.0,
            0.5,
            ACCENT,
        );
        let track_heading = label(
            &player,
            tr!("Playback", "Trình phát"),
            rect(68.0, 40.0, 240.0, 20.0),
            0,
            12.0,
            0.35,
            PAPER,
        );
        let status = label(
            &player,
            tr!("Ready to listen", "Sẵn sàng phát"),
            rect(68.0, 19.0, 240.0, 23.0),
            0,
            12.0,
            0.0,
            MUTED,
        );
        let transport_group = plain(&player, rect(416.0, 0.0, 268.0, 68.0), CENTER);
        let previous = action(
            &transport_group,
            &controller,
            tr!("Previous", "Bài trước"),
            sel!(previousTrack:),
            rect(70.0, 27.0, 33.0, 30.0),
            0,
            ButtonStyle::Quiet,
        );
        symbol(
            &previous,
            "backward.end.fill",
            tr!("Previous", "Bài trước"),
            PAPER,
        );
        let transport = action(
            &transport_group,
            &controller,
            tr!("Play", "Phát"),
            sel!(togglePlayback:),
            rect(111.0, 24.0, 42.0, 36.0),
            0,
            ButtonStyle::Accent,
        );
        symbol(&transport, "play.fill", tr!("Play", "Phát"), INK);
        let next = action(
            &transport_group,
            &controller,
            tr!("Next", "Bài sau"),
            sel!(nextTrack:),
            rect(161.0, 27.0, 33.0, 30.0),
            0,
            ButtonStyle::Quiet,
        );
        symbol(&next, "forward.end.fill", tr!("Next", "Bài sau"), PAPER);
        let elapsed = label(
            &transport_group,
            "–:––",
            rect(179.0, 3.0, 89.0, 20.0),
            0,
            12.0,
            0.2,
            MUTED,
        );
        let seek = slider(
            &transport_group,
            &controller,
            sel!(seekTrack:),
            rect(0.0, 4.0, 166.0, 18.0),
            0,
            tr!("Playback position", "Vị trí phát"),
            1.0,
        );
        let _: () = msg_send![&*seek, setEnabled: false];
        let mute = action(
            &player,
            &controller,
            tr!("Mute", "Tắt tiếng"),
            sel!(toggleMute:),
            rect(784.0, 31.0, 31.0, 28.0),
            RIGHT,
            ButtonStyle::Quiet,
        );
        let volume = slider(
            &player,
            &controller,
            sel!(changeVolume:),
            rect(822.0, 36.0, 125.0, 18.0),
            RIGHT,
            tr!("Volume", "Âm lượng"),
            100.0,
        );
        let queue = action(
            &player,
            &controller,
            tr!("Queue", "Hàng đợi"),
            sel!(showQueue:),
            rect(954.0, 31.0, 130.0, 28.0),
            RIGHT,
            ButtonStyle::Quiet,
        );
        action(
            &player,
            &controller,
            tr!("Save track…", "Lưu bài…"),
            sel!(saveAudio:),
            rect(784.0, 5.0, 110.0, 24.0),
            RIGHT,
            ButtonStyle::Quiet,
        );
        action(
            &player,
            &controller,
            tr!("To menu bar", "Thu vào menu"),
            sel!(hideWindow:),
            rect(904.0, 5.0, 180.0, 24.0),
            RIGHT,
            ButtonStyle::Quiet,
        );
        let status_item = status_menu(&controller);
        *controller.ivars().borrow_mut() = Some(State {
            model,
            status,
            track_heading,
            content: main,
            backdrop,
            navigation,
            artwork,
            covers,
            transport,
            displayed_playing: Cell::new(false),
            playback_clock: Cell::new((None, None)),
            seek,
            volume,
            mute,
            queue,
            enqueue,
            region,
            displayed_queue: Cell::new(usize::MAX),
            elapsed,
            chart: table.into_super().into_super().into_super(),
            scroller,
            rows: RefCell::new(Vec::new()),
            context_removal: RefCell::new(None),
            section,
            heading,
            chart_play,
            empty,
            open_source,
            update_button,
            updates: crate::updates::Checker::new(),
            window: window.clone(),
            media: RefCell::new(Controls::new(None)),
        });
        if let Some(state) = &*controller.ivars().borrow() {
            layout_content(state);
            refresh_chart(state);
            paint_volume(state);
        }
        let timer: Retained<AnyObject> = msg_send![
            class!(NSTimer), scheduledTimerWithTimeInterval: 0.25f64,
            target: &*controller, selector: sel!(tick:),
            userInfo: std::ptr::null::<AnyObject>(), repeats: true
        ];
        let _: () = msg_send![&*window, center];
        let _: () = msg_send![&*window, makeKeyAndOrderFront: &*app];
        let _: () = msg_send![&*app, activateIgnoringOtherApps: true];
        (app, timer, status_item, controller)
    });
    // Drain startup objects while NSApplication owns the normal event-loop pools.
    unsafe {
        let _: () = msg_send![&*app, run];
        let _: () = msg_send![&*timer, invalidate];
    }
}
