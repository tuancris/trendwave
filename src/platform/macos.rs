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

use crate::model::Model;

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

        #[unsafe(method(tick:))]
        fn tick(&self, _: &AnyObject) {
            if let Some(state) = &*self.ivars().borrow() {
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
        fn window_will_close(&self, _: &AnyObject) {
            unsafe {
                let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
                let _: () = msg_send![&*app, terminate: self];
            }
        }
    }
);

impl Controller {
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
            window, initWithContentRect: rect(0.0, 0.0, 720.0, 345.0),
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

        panel(&parent, rect(12.0, 234.0, 696.0, 101.0));
        panel(&parent, rect(12.0, 15.0, 696.0, 162.0));
        let model = Model::new();
        button(
            &parent,
            &controller,
            tr!("Language", "Ngôn ngữ"),
            sel!(chooseLanguage:),
            rect(602.0, 288.0, 98.0, 32.0),
        );
        let hero_text = text("Trend Wave");
        let hero: Retained<AnyObject> =
            msg_send![class!(NSTextField), labelWithString: &*hero_text];
        let font: Retained<AnyObject> = msg_send![class!(NSFont), boldSystemFontOfSize: 30.0f64];
        let _: () = msg_send![&*hero, setFont: &*font];
        place(&parent, &hero, rect(20.0, 280.0, 680.0, 45.0));
        let empty = text("");
        let input: Retained<AnyObject> =
            msg_send![class!(NSTextField), textFieldWithString: &*empty];
        let placeholder = text(tr!(
            "Paste a TikTok video, photo or sound link",
            "Dán link video, bài ảnh hoặc sound TikTok"
        ));
        let _: () = msg_send![&*input, setPlaceholderString: &*placeholder];
        place(&parent, &input, rect(20.0, 32.0, 465.0, 26.0));
        button(
            &parent,
            &controller,
            tr!("Play link", "Phát link"),
            sel!(playLink:),
            rect(492.0, 28.0, 96.0, 32.0),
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
        place(&parent, &label, rect(20.0, 243.0, 570.0, 25.0));
        let chart: Allocated<AnyObject> = msg_send![class!(NSPopUpButton), alloc];
        let chart: Retained<AnyObject> = msg_send![
            chart, initWithFrame: rect(20.0, 190.0, 520.0, 34.0), pullsDown: false
        ];
        place(&parent, &chart, rect(20.0, 190.0, 520.0, 34.0));
        let play = button(
            &parent,
            &controller,
            tr!("Play selected", "Phát bài đã chọn"),
            sel!(playChart:),
            rect(552.0, 190.0, 148.0, 34.0),
        );
        let refresh = button(
            &parent,
            &controller,
            tr!("Refresh", "Làm mới"),
            sel!(refreshChart:),
            rect(602.0, 238.0, 98.0, 32.0),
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
        refresh_chart(&chart, &label, &play, &model);
        *controller.ivars().borrow_mut() = Some(State {
            model,
            input,
            status,
            chart,
            heading: label,
            chart_play: play,
            refresh,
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
