use crate::language::tr;

use std::{
    cell::RefCell,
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
    model::Model,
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

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        origin: [x, y],
        size: [width, height],
    }
}

struct State {
    model: Model,
    input: Retained<AnyObject>,
    status: Retained<AnyObject>,
    chart: Retained<AnyObject>,
    heading: Retained<AnyObject>,
    chart_play: Retained<AnyObject>,
    refresh: Retained<AnyObject>,
    playlist: Retained<AnyObject>,
    window: Retained<AnyObject>,
    media: RefCell<Controls>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[ivars = RefCell<Option<State>>]
    struct Controller;

    unsafe impl NSObjectProtocol for Controller {}

    impl Controller {
        #[unsafe(method(playLink:))]
        fn play_link(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                unsafe {
                    let value: Retained<AnyObject> = msg_send![&*state.input, stringValue];
                    let ptr: *const std::ffi::c_char = msg_send![&*value, UTF8String];
                    if !ptr.is_null() {
                        let link = CStr::from_ptr(ptr).to_string_lossy();
                        if !link.is_empty() && link.len() <= 2048 {
                            state.model.play_link(link.into_owned());
                        } else {
                            set_text(&state.status, tr!("Enter a TikTok URL (up to 2,048 characters).", "Dán link TikTok (tối đa 2048 ký tự)."));
                        }
                    }
                }
            }
        }

        #[unsafe(method(togglePlayback:))]
        fn toggle(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                state.model.audio.toggle();
            }
        }

        #[unsafe(method(playChart:))]
        fn play_chart(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                let index: isize = unsafe { msg_send![&*state.chart, indexOfSelectedItem] };
                if index >= 0 {
                    state.model.play_rank(index as usize);
                }
            }
        }

        #[unsafe(method(refreshChart:))]
        fn refresh_chart(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                if state.model.refresh() {
                    unsafe {
                        let _: () = msg_send![&*state.refresh, setEnabled: false];
                        set_text(&state.heading, &state.model.heading());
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
                state.model.toggle_library();
                unsafe { refresh_chart(&state.chart, &state.heading, &state.chart_play, &state.model); }
            }
        }

        #[unsafe(method(openPlaylist:))]
        fn open_playlist(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                unsafe {
                    let name = field_string(&state.playlist);
                    if name.trim().is_empty() {
                        if let Some(name) = choose_playlist() { state.model.playlist(&name); }
                    } else { state.model.playlist(&name); }
                    refresh_chart(&state.chart, &state.heading, &state.chart_play, &state.model);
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

        #[unsafe(method(playMix:))]
        fn mix(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                unsafe {
                    let link = field_string(&state.input);
                    if !link.trim().is_empty() && link.len() <= 2048 { state.model.play_video(link); }
                    else { set_text(&state.status, tr!("Enter a TikTok URL.", "Dán link TikTok.")); }
                }
            }
        }

        #[unsafe(method(saveAudio:))]
        fn save(&self, _: &AnyObject) {
            let choice = unsafe { save_choice() };
            if let (Some((mode, quality)), Some(state)) = (choice, &*self.ivars().borrow()) {
                unsafe {
                    let result = state.model.save(&field_string(&state.playlist), &field_string(&state.input), mode, quality);
                    set_text(&state.status, result);
                    refresh_chart(&state.chart, &state.heading, &state.chart_play, &state.model);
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
                unsafe { let _: () = msg_send![&*state.window, orderOut: self]; }
            }
        }

        #[unsafe(method(quitPlayer:))]
        fn quit(&self, _: &AnyObject) { self.terminate(); }

        #[unsafe(method(tick:))]
        fn tick(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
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
                if let Some((title, position, playing)) = state.model.now_playing() {
                    media.update(&title, playing, position);
                } else { media.stop(); }
            }
            if let Some(state) = &*self.ivars().borrow() {
                if let Some((message, rows)) = state.model.poll_library() {
                    unsafe {
                        set_text(&state.status, &message);
                        if rows { refresh_chart(&state.chart, &state.heading, &state.chart_play, &state.model); }
                    }
                }
                if state.model.poll_chart() {
                    unsafe {
                        refresh_chart(&state.chart, &state.heading, &state.chart_play, &state.model);
                        let _: () = msg_send![&*state.refresh, setEnabled: true];
                    }
                }
                while let Some(event) = state.model.next_status(|index| unsafe {
                    let _: () = msg_send![&*state.chart, selectItemAtIndex: index as isize];
                }) {
                    unsafe { set_text(&state.status, &event); }
                }
            }
        }

        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _: &AnyObject) { self.terminate(); }
    }
);

impl Controller {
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
                let index: isize = msg_send![&*state.chart, indexOfSelectedItem];
                if let Some(next) = state.model.step(usize::try_from(index).ok(), offset) {
                    let _: () = msg_send![&*state.chart, selectItemAtIndex: next as isize];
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

unsafe fn choose_playlist() -> Option<String> {
    let alert: Retained<AnyObject> = msg_send![class!(NSAlert), new];
    let title = text(tr!("Open playlist", "Mở playlist"));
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

unsafe fn button(
    parent: &AnyObject,
    target: &Controller,
    title: &str,
    action: objc2::runtime::Sel,
    frame: Rect,
) -> Retained<AnyObject> {
    let title = text(title);
    let button: Retained<AnyObject> = msg_send![
        class!(NSButton), buttonWithTitle: &*title, target: target, action: action
    ];
    place(parent, &button, frame);
    button
}

unsafe fn refresh_chart(chart: &AnyObject, heading: &AnyObject, play: &AnyObject, model: &Model) {
    set_text(heading, &model.heading());
    let _: () = msg_send![chart, removeAllItems];
    let rows = model.rows();
    for row in &rows {
        let title = text(row);
        let _: () = msg_send![chart, addItemWithTitle: &*title];
    }
    if let Some(index) = model.current_index() {
        let _: () = msg_send![chart, selectItemAtIndex: index as isize];
    }
    let _: () = msg_send![play, setEnabled: !rows.is_empty()];
}

unsafe fn panel(parent: &AnyObject, frame: Rect) {
    let panel: Retained<AnyObject> = msg_send![class!(NSBox), new];
    let color: Retained<AnyObject> = msg_send![class!(NSColor),
        colorWithSRGBRed: 0.15f64, green: 0.11f64, blue: 0.14f64, alpha: 1.0f64];
    let line: Retained<AnyObject> = msg_send![class!(NSColor),
        colorWithSRGBRed: 0.28f64, green: 0.21f64, blue: 0.25f64, alpha: 1.0f64];
    let _: () = msg_send![&*panel, setBoxType: 4usize];
    let _: () = msg_send![&*panel, setFillColor: &*color];
    let _: () = msg_send![&*panel, setBorderColor: &*line];
    let _: () = msg_send![&*panel, setBorderWidth: 1.0f64];
    let _: () = msg_send![&*panel, setCornerRadius: 14.0f64];
    place(parent, &panel, frame);
}

pub fn run() {
    autoreleasepool(|_| unsafe {
        let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
        let _: bool = msg_send![&*app, setActivationPolicy: 0isize];
        let window: Allocated<AnyObject> = msg_send![class!(NSWindow), alloc];
        let window: Retained<AnyObject> = msg_send![
            window, initWithContentRect: rect(0.0, 0.0, 720.0, 440.0),
            styleMask: 7usize, backing: 2usize, defer: false
        ];
        let _: () = msg_send![&*window, setReleasedWhenClosed: false];
        let title = text("Trend Wave");
        let _: () = msg_send![&*window, setTitle: &*title];
        let dark = text("NSAppearanceNameDarkAqua");
        let appearance: Retained<AnyObject> =
            msg_send![class!(NSAppearance), appearanceNamed: &*dark];
        let _: () = msg_send![&*window, setAppearance: &*appearance];
        let background: Retained<AnyObject> = msg_send![class!(NSColor),
            colorWithSRGBRed: 0.067f64, green: 0.054f64, blue: 0.067f64, alpha: 1.0f64];
        let _: () = msg_send![&*window, setBackgroundColor: &*background];
        let parent: Retained<AnyObject> = msg_send![&*window, contentView];
        let controller = Controller::alloc().set_ivars(RefCell::new(None));
        let controller: Retained<Controller> = msg_send![super(controller), init];
        let _: () = msg_send![&*window, setDelegate: &*controller];
        let _: () = msg_send![&*app, setDelegate: &*controller];

        panel(&parent, rect(12.0, 329.0, 696.0, 101.0));
        panel(&parent, rect(12.0, 15.0, 696.0, 188.0));
        let model = Model::new();
        button(
            &parent,
            &controller,
            tr!("Language", "Ngôn ngữ"),
            sel!(chooseLanguage:),
            rect(602.0, 383.0, 98.0, 32.0),
        );
        let hero_text = text("Trend Wave");
        let hero: Retained<AnyObject> =
            msg_send![class!(NSTextField), labelWithString: &*hero_text];
        let font: Retained<AnyObject> = msg_send![class!(NSFont), boldSystemFontOfSize: 30.0f64];
        let _: () = msg_send![&*hero, setFont: &*font];
        place(&parent, &hero, rect(20.0, 375.0, 680.0, 45.0));
        let empty = text("");
        let input: Retained<AnyObject> =
            msg_send![class!(NSTextField), textFieldWithString: &*empty];
        let placeholder = text(tr!(
            "Paste a TikTok video, photo or sound link",
            "Dán link video, bài ảnh hoặc sound TikTok"
        ));
        let _: () = msg_send![&*input, setPlaceholderString: &*placeholder];
        place(&parent, &input, rect(20.0, 32.0, 350.0, 26.0));
        button(
            &parent,
            &controller,
            tr!("Play link", "Phát link"),
            sel!(playLink:),
            rect(378.0, 28.0, 98.0, 32.0),
        );
        button(
            &parent,
            &controller,
            tr!("Play / Pause", "Phát / Tạm dừng"),
            sel!(togglePlayback:),
            rect(598.0, 28.0, 102.0, 32.0),
        );
        let status: Retained<AnyObject> = msg_send![class!(NSTextField), labelWithString: &*empty];
        place(&parent, &status, rect(20.0, 82.0, 680.0, 25.0));

        let heading = text(&model.heading());
        let label: Retained<AnyObject> = msg_send![class!(NSTextField), labelWithString: &*heading];
        place(&parent, &label, rect(20.0, 338.0, 570.0, 25.0));
        let chart: Allocated<AnyObject> = msg_send![class!(NSPopUpButton), alloc];
        let chart: Retained<AnyObject> = msg_send![
            chart, initWithFrame: rect(20.0, 232.0, 520.0, 34.0), pullsDown: false
        ];
        place(&parent, &chart, rect(20.0, 232.0, 520.0, 34.0));
        let play = button(
            &parent,
            &controller,
            tr!("Play selected", "Phát bài đã chọn"),
            sel!(playChart:),
            rect(552.0, 232.0, 148.0, 34.0),
        );
        let refresh = button(
            &parent,
            &controller,
            tr!("Refresh", "Làm mới"),
            sel!(refreshChart:),
            rect(602.0, 333.0, 98.0, 32.0),
        );
        button(
            &parent,
            &controller,
            tr!("Previous", "Bài trước"),
            sel!(previousTrack:),
            rect(20.0, 137.0, 92.0, 32.0),
        );
        button(
            &parent,
            &controller,
            tr!("Next", "Bài sau"),
            sel!(nextTrack:),
            rect(120.0, 137.0, 92.0, 32.0),
        );
        button(
            &parent,
            &controller,
            tr!("Retry", "Thử lại"),
            sel!(retryTrack:),
            rect(220.0, 137.0, 92.0, 32.0),
        );
        button(
            &parent,
            &controller,
            tr!("Play edit", "Phát bản edit"),
            sel!(playMix:),
            rect(484.0, 28.0, 106.0, 32.0),
        );
        button(
            &parent,
            &controller,
            tr!("Save audio…", "Lưu audio…"),
            sel!(saveAudio:),
            rect(326.0, 137.0, 115.0, 32.0),
        );
        button(
            &parent,
            &controller,
            tr!("To menu bar", "Thu vào thanh menu"),
            sel!(hideWindow:),
            rect(535.0, 137.0, 165.0, 32.0),
        );
        button(
            &parent,
            &controller,
            tr!("Trending / Favorites", "Trending / Yêu thích"),
            sel!(toggleLibrary:),
            rect(20.0, 280.0, 158.0, 32.0),
        );
        let playlist: Retained<AnyObject> =
            msg_send![class!(NSTextField), textFieldWithString: &*empty];
        let placeholder = text(tr!("Playlist name (optional)", "Tên playlist (tùy chọn)"));
        let _: () = msg_send![&*playlist, setPlaceholderString: &*placeholder];
        place(&parent, &playlist, rect(184.0, 284.0, 288.0, 24.0));
        button(
            &parent,
            &controller,
            tr!("Open playlist", "Mở playlist"),
            sel!(openPlaylist:),
            rect(478.0, 280.0, 106.0, 32.0),
        );
        button(
            &parent,
            &controller,
            tr!("Open files", "Mở thư mục"),
            sel!(openFiles:),
            rect(590.0, 280.0, 110.0, 32.0),
        );
        refresh_chart(&chart, &label, &play, &model);
        let _status_item = status_menu(&controller);
        *controller.ivars().borrow_mut() = Some(State {
            model,
            input,
            status,
            chart,
            heading: label,
            chart_play: play,
            refresh,
            playlist,
            window: window.clone(),
            media: RefCell::new(Controls::new(None)),
        });
        let timer: Retained<AnyObject> = msg_send![
            class!(NSTimer), scheduledTimerWithTimeInterval: 0.16f64,
            target: &*controller, selector: sel!(tick:),
            userInfo: std::ptr::null::<AnyObject>(), repeats: true
        ];

        let _: () = msg_send![&*window, center];
        let _: () = msg_send![&*window, makeKeyAndOrderFront: &*app];
        let _: () = msg_send![&*app, activateIgnoringOtherApps: true];
        let _: () = msg_send![&*app, run];
        let _: () = msg_send![&*timer, invalidate];
    });
}
