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
    rows: RefCell<Vec<String>>,
    section: Retained<AnyObject>,
    heading: Retained<AnyObject>,
    chart_play: Retained<AnyObject>,
    refresh: Retained<AnyObject>,
    update_button: Retained<AnyObject>,
    updates: crate::updates::Checker,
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
                state.model.show_favorites();
                unsafe { refresh_chart(state); }
            }
        }

        #[unsafe(method(showTrending:))]
        fn trending(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                state.model.show_trending();
                unsafe { refresh_chart(state); }
            }
        }

        #[unsafe(method(numberOfRowsInTableView:))]
        fn row_count(&self, _: &AnyObject) -> isize {
            self.ivars().borrow().as_ref().map_or(0, |state| state.rows.borrow().len() as isize)
        }

        #[unsafe(method_id(tableView:objectValueForTableColumn:row:))]
        fn row_value(&self, _: &AnyObject, _: &AnyObject, row: isize) -> Retained<AnyObject> {
            let state = self.ivars().borrow();
            let value = state.as_ref().and_then(|state| state.rows.borrow().get(row as usize).cloned());
            unsafe { text(value.as_deref().unwrap_or("")) }
        }

        #[unsafe(method(openPlaylist:))]
        fn open_playlist(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                unsafe {
                    let name = field_string(&state.playlist);
                    if name.trim().is_empty() {
                        if let Some(name) = choose_playlist() { state.model.playlist(&name); }
                    } else { state.model.playlist(&name); }
                    refresh_chart(state);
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
                unsafe { let _: () = msg_send![&*state.window, orderOut: self]; }
            }
        }

        #[unsafe(method(quitPlayer:))]
        fn quit(&self, _: &AnyObject) { self.terminate(); }

        #[unsafe(method(checkUpdates:))]
        fn updates(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                unsafe { set_text(&state.status, state.updates.click()); }
            }
        }

        #[unsafe(method(tick:))]
        fn tick(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
                if let Some(notice) = state.updates.poll() {
                    unsafe {
                        let title = text(&notice.label);
                        let _: () = msg_send![&*state.update_button, setTitle: &*title];
                        if let Some(status) = notice.status { set_text(&state.status, &status); }
                    }
                }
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
                        if rows { refresh_chart(state); }
                    }
                }
                if state.model.poll_chart() {
                    unsafe {
                        refresh_chart(state);
                        let _: () = msg_send![&*state.refresh, setEnabled: true];
                    }
                }
                while let Some(event) = state.model.next_status(|index| unsafe {
                    select_row(&state.chart, index);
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

unsafe fn select_row(table: &AnyObject, index: usize) {
    let indexes: Retained<AnyObject> = msg_send![class!(NSIndexSet), indexSetWithIndex: index];
    let _: () = msg_send![table, selectRowIndexes: &*indexes, byExtendingSelection: false];
    let _: () = msg_send![table, scrollRowToVisible: index as isize];
}

unsafe fn refresh_chart(state: &State) {
    set_text(&state.section, state.model.view_title());
    set_text(&state.heading, &state.model.heading());
    let rows = state.model.rows();
    let has_rows = !rows.is_empty();
    *state.rows.borrow_mut() = rows;
    let _: () = msg_send![&*state.chart, reloadData];
    if has_rows {
        select_row(&state.chart, state.model.current_index().unwrap_or(0));
    }
    let _: () = msg_send![&*state.chart_play, setEnabled: has_rows];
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

unsafe fn collection_card(
    parent: &AnyObject,
    atlas: &AnyObject,
    target: &Controller,
    index: usize,
    title: &str,
    action: objc2::runtime::Sel,
    x: f64,
) {
    let width = 264.0;
    let height = 105.0;
    let image: Allocated<AnyObject> = msg_send![class!(NSImage), alloc];
    let image: Retained<AnyObject> = msg_send![image, initWithSize: Size { width, height }];
    let size: Size = msg_send![atlas, size];
    let source = size.width / 3.0;
    let crop = source * height / width;
    let _: () = msg_send![&*image, lockFocus];
    let _: () = msg_send![atlas, drawInRect: rect(0.0, 0.0, width, height),
        fromRect: rect(index as f64 * source, (size.height - crop) / 2.0, source, crop),
        operation: 2usize, fraction: 1.0f64];
    let _: () = msg_send![&*image, unlockFocus];
    let card = button(parent, target, title, action, rect(x, 407.0, width, 142.0));
    let _: () = msg_send![&*card, setImage: &*image];
    let _: () = msg_send![&*card, setImagePosition: 5usize];
    let _: () = msg_send![&*card, setBordered: false];
    let font: Retained<AnyObject> = msg_send![class!(NSFont), boldSystemFontOfSize: 17.0f64];
    let _: () = msg_send![&*card, setFont: &*font];
}

unsafe fn panel(parent: &AnyObject, frame: Rect) {
    let panel: Retained<AnyObject> = msg_send![class!(NSBox), new];
    let color: Retained<AnyObject> = msg_send![class!(NSColor),
        colorWithSRGBRed: 0.10f64, green: 0.11f64, blue: 0.10f64, alpha: 1.0f64];
    let line: Retained<AnyObject> = msg_send![class!(NSColor),
        colorWithSRGBRed: 0.17f64, green: 0.19f64, blue: 0.17f64, alpha: 1.0f64];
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
            window, initWithContentRect: rect(0.0, 0.0, 860.0, 640.0),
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
            colorWithSRGBRed: 0.066f64, green: 0.075f64, blue: 0.066f64, alpha: 1.0f64];
        let _: () = msg_send![&*window, setBackgroundColor: &*background];
        let parent: Retained<AnyObject> = msg_send![&*window, contentView];
        let controller = Controller::alloc().set_ivars(RefCell::new(None));
        let controller: Retained<Controller> = msg_send![super(controller), init];
        let _: () = msg_send![&*window, setDelegate: &*controller];
        let _: () = msg_send![&*app, setDelegate: &*controller];

        panel(&parent, rect(17.0, 12.0, 826.0, 113.0));
        let model = Model::new();
        let title = text("Trend Wave");
        let hero: Retained<AnyObject> = msg_send![class!(NSTextField), labelWithString: &*title];
        let font: Retained<AnyObject> = msg_send![class!(NSFont), boldSystemFontOfSize: 23.0f64];
        let _: () = msg_send![&*hero, setFont: &*font];
        place(&parent, &hero, rect(20.0, 582.0, 270.0, 33.0));
        button(
            &parent,
            &controller,
            tr!("Language", "Ngôn ngữ"),
            sel!(chooseLanguage:),
            rect(740.0, 582.0, 100.0, 33.0),
        );
        let update_button = button(
            &parent,
            &controller,
            crate::updates::button_label(),
            sel!(checkUpdates:),
            rect(532.0, 582.0, 96.0, 33.0),
        );
        let refresh = button(
            &parent,
            &controller,
            tr!("Refresh", "Làm mới"),
            sel!(refreshChart:),
            rect(636.0, 582.0, 96.0, 33.0),
        );

        let bytes = include_bytes!("../../assets/collection-art.jpg");
        let data: Retained<AnyObject> = msg_send![class!(NSData), dataWithBytes: bytes.as_ptr().cast::<std::ffi::c_void>(), length: bytes.len()];
        let atlas: Allocated<AnyObject> = msg_send![class!(NSImage), alloc];
        let atlas: Retained<AnyObject> = msg_send![atlas, initWithData: &*data];
        for (index, (name, action)) in [
            (
                tr!("Trending sounds", "Sound thịnh hành"),
                sel!(showTrending:),
            ),
            (tr!("Favorites", "Yêu thích"), sel!(toggleLibrary:)),
            (tr!("Playlists", "Playlist"), sel!(openPlaylist:)),
        ]
        .into_iter()
        .enumerate()
        {
            collection_card(
                &parent,
                &atlas,
                &controller,
                index,
                name,
                action,
                20.0 + 278.0 * index as f64,
            );
        }

        let empty = text("");
        let title = text(model.view_title());
        let section: Retained<AnyObject> = msg_send![class!(NSTextField), labelWithString: &*title];
        let font: Retained<AnyObject> = msg_send![class!(NSFont), boldSystemFontOfSize: 28.0f64];
        let _: () = msg_send![&*section, setFont: &*font];
        place(&parent, &section, rect(20.0, 366.0, 565.0, 40.0));
        let caption = text(&model.heading());
        let heading: Retained<AnyObject> =
            msg_send![class!(NSTextField), labelWithString: &*caption];
        place(&parent, &heading, rect(22.0, 345.0, 575.0, 22.0));
        let playlist: Retained<AnyObject> =
            msg_send![class!(NSTextField), textFieldWithString: &*empty];
        let placeholder = text(tr!("Playlist name", "Tên playlist"));
        let _: () = msg_send![&*playlist, setPlaceholderString: &*placeholder];
        place(&parent, &playlist, rect(680.0, 372.0, 158.0, 25.0));
        let play = button(
            &parent,
            &controller,
            tr!("Play selected", "Phát bài đã chọn"),
            sel!(playChart:),
            rect(680.0, 338.0, 158.0, 29.0),
        );

        let table: Retained<AnyObject> = msg_send![class!(NSTableView), new];
        let column: Allocated<AnyObject> = msg_send![class!(NSTableColumn), alloc];
        let identifier = text("track");
        let column: Retained<AnyObject> = msg_send![column, initWithIdentifier: &*identifier];
        let _: () = msg_send![&*column, setWidth: 798.0f64];
        let _: () = msg_send![&*table, addTableColumn: &*column];
        let _: () = msg_send![&*table, setHeaderView: std::ptr::null::<AnyObject>()];
        let _: () = msg_send![&*table, setRowHeight: 31.0f64];
        let _: () = msg_send![&*table, setDataSource: &*controller];
        let _: () = msg_send![&*table, setTarget: &*controller];
        let _: () = msg_send![&*table, setDoubleAction: sel!(playChart:)];
        let scroller: Retained<AnyObject> = msg_send![class!(NSScrollView), new];
        let _: () = msg_send![&*scroller, setDocumentView: &*table];
        let _: () = msg_send![&*scroller, setHasVerticalScroller: true];
        place(&parent, &scroller, rect(20.0, 141.0, 818.0, 193.0));

        let initial = text(tr!("Ready to listen", "Sẵn sàng phát"));
        let status: Retained<AnyObject> =
            msg_send![class!(NSTextField), labelWithString: &*initial];
        place(&parent, &status, rect(30.0, 88.0, 210.0, 22.0));
        button(
            &parent,
            &controller,
            tr!("Previous", "Bài trước"),
            sel!(previousTrack:),
            rect(254.0, 81.0, 88.0, 33.0),
        );
        button(
            &parent,
            &controller,
            tr!("Play / Pause", "Phát / Tạm dừng"),
            sel!(togglePlayback:),
            rect(348.0, 81.0, 124.0, 33.0),
        );
        button(
            &parent,
            &controller,
            tr!("Next", "Bài sau"),
            sel!(nextTrack:),
            rect(478.0, 81.0, 88.0, 33.0),
        );
        button(
            &parent,
            &controller,
            tr!("Save audio…", "Lưu audio…"),
            sel!(saveAudio:),
            rect(604.0, 81.0, 113.0, 33.0),
        );
        button(
            &parent,
            &controller,
            tr!("Files", "Tệp đã lưu"),
            sel!(openFiles:),
            rect(731.0, 81.0, 100.0, 33.0),
        );

        let input: Retained<AnyObject> =
            msg_send![class!(NSTextField), textFieldWithString: &*empty];
        let placeholder = text(tr!("Paste a TikTok link", "Dán link TikTok"));
        let _: () = msg_send![&*input, setPlaceholderString: &*placeholder];
        place(&parent, &input, rect(30.0, 32.0, 445.0, 28.0));
        button(
            &parent,
            &controller,
            tr!("Play link", "Phát link"),
            sel!(playLink:),
            rect(484.0, 28.0, 95.0, 34.0),
        );
        button(
            &parent,
            &controller,
            tr!("Play edit", "Phát bản edit"),
            sel!(playMix:),
            rect(587.0, 28.0, 103.0, 34.0),
        );
        button(
            &parent,
            &controller,
            tr!("To menu bar", "Thu vào menu"),
            sel!(hideWindow:),
            rect(697.0, 28.0, 134.0, 34.0),
        );
        let _status_item = status_menu(&controller);
        *controller.ivars().borrow_mut() = Some(State {
            model,
            input,
            status,
            chart: table,
            rows: RefCell::new(Vec::new()),
            section,
            heading,
            chart_play: play,
            refresh,
            update_button,
            updates: crate::updates::Checker::new(),
            playlist,
            window: window.clone(),
            media: RefCell::new(Controls::new(None)),
        });
        if let Some(state) = &*controller.ivars().borrow() {
            refresh_chart(state);
        }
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
