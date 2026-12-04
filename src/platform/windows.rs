use crate::language::tr;

use std::{cell::RefCell, ffi::c_void, mem, ptr};

use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    Graphics::{Dwm::DwmSetWindowAttribute, Gdi::*},
    System::{
        Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED},
        LibraryLoader::GetModuleHandleW,
        SystemServices::{
            APPCOMMAND_MEDIA_NEXTTRACK, APPCOMMAND_MEDIA_PLAY_PAUSE, APPCOMMAND_MEDIA_PREVIOUSTRACK,
        },
    },
    UI::{
        Controls::{
            DRAWITEMSTRUCT, EM_LIMITTEXT, MEASUREITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED,
        },
        Input::KeyboardAndMouse::EnableWindow,
        Shell::{
            Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
        },
        WindowsAndMessaging::*,
    },
};

use crate::{
    catalog::SourceMode,
    library::{self, Quality},
    media_controls::{self, Controls},
    model::Model,
};

const PLAY: usize = 1;
const TOGGLE: usize = 2;
const CHART: usize = 3;
const PLAY_CHART: usize = 4;
const REFRESH: usize = 5;
const PREVIOUS: usize = 6;
const NEXT: usize = 7;
const RETRY: usize = 8;
const LANGUAGE: usize = 9;
const FAVORITES: usize = 10;
const SAVE: usize = 11;
const PLAYLIST: usize = 12;
const FOLDER: usize = 13;
const MIX: usize = 14;
const TRAY: usize = 15;
const TRAY_MESSAGE: u32 = WM_APP + 1;
const TOOLBAR: u32 = 0x00241B23;
const ACCENT: u32 = 0x005B78FF;
const SURFACE: u32 = 0x00231B1B;
const BACKGROUND: u32 = 0x00110E11;
const FOREGROUND: u32 = 0x00F9F3F6;

thread_local! {
    static BACKGROUND_BRUSH: HBRUSH = unsafe { CreateSolidBrush(BACKGROUND) };
    static SURFACE_BRUSH: HBRUSH = unsafe { CreateSolidBrush(SURFACE) };
    static TOOLBAR_BRUSH: HBRUSH = unsafe { CreateSolidBrush(TOOLBAR) };
    static HERO_FONT: HFONT = unsafe {
        CreateFontW(-34, 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, 5, 0, wide("Segoe UI").as_ptr())
    };
}

struct Window {
    model: Model,
    hero: HWND,
    heading: HWND,
    input: HWND,
    input_label: HWND,
    status: HWND,
    chart: HWND,
    play: HWND,
    toggle: HWND,
    chart_play: HWND,
    refresh: HWND,
    previous: HWND,
    next: HWND,
    retry: HWND,
    language: HWND,
    favorites: HWND,
    save: HWND,
    playlist_input: HWND,
    playlist_label: HWND,
    playlist: HWND,
    folder: HWND,
    mix: HWND,
    tray: HWND,
    media: RefCell<Controls>,
}

thread_local! {
    static STATE: RefCell<Option<Window>> = const { RefCell::new(None) };
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub fn run() {
    unsafe {
        let instance = GetModuleHandleW(ptr::null());
        let class = wide("TrendWaveWindow");
        let mut wc: WNDCLASSW = mem::zeroed();
        wc.lpfnWndProc = Some(handle_message);
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        wc.hIcon = LoadIconW(instance, std::ptr::without_provenance(1));
        wc.hCursor = LoadCursorW(ptr::null_mut(), IDC_ARROW);
        wc.hbrBackground = BACKGROUND_BRUSH.with(|brush| *brush);
        if RegisterClassW(&wc) == 0 {
            return;
        }

        let com = CoInitializeEx(ptr::null(), COINIT_APARTMENTTHREADED as u32) >= 0;
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            wide("Trend Wave").as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            940,
            700,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null(),
        );
        if hwnd.is_null() {
            if com {
                CoUninitialize();
            }
            return;
        }
        let dark = 1i32;
        DwmSetWindowAttribute(hwnd, 20, (&dark as *const i32).cast(), 4);
        let mut message: MSG = mem::zeroed();
        while GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        if com {
            CoUninitialize();
        }
    }
}

unsafe fn control(window: HWND, name: &str, text: &str, id: usize, style: u32) -> HWND {
    let handle = CreateWindowExW(
        0,
        wide(name).as_ptr(),
        wide(text).as_ptr(),
        WS_CHILD | WS_VISIBLE | style,
        0,
        0,
        0,
        0,
        window,
        id as *mut c_void,
        ptr::null_mut(),
        ptr::null(),
    );
    SendMessageW(
        handle,
        WM_SETFONT,
        GetStockObject(DEFAULT_GUI_FONT) as usize,
        1,
    );
    handle
}

unsafe fn button(hwnd: HWND, label: &str, id: usize) -> HWND {
    control(hwnd, "BUTTON", label, id, WS_TABSTOP | BS_OWNERDRAW as u32)
}

unsafe fn create(hwnd: HWND) -> Window {
    let model = Model::new();
    let chart = control(
        hwnd,
        "LISTBOX",
        "",
        CHART,
        WS_BORDER
            | WS_VSCROLL
            | WS_TABSTOP
            | (LBS_NOTIFY | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS) as u32,
    );
    let input = control(
        hwnd,
        "EDIT",
        "",
        0,
        WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
    );
    let placeholder = wide(tr!(
        "Paste a TikTok video, photo or sound link",
        "Dán link video, bài ảnh hoặc sound TikTok"
    ));
    SendMessageW(input, 0x1501, 1, placeholder.as_ptr() as LPARAM);
    let chart_play = control(
        hwnd,
        "BUTTON",
        tr!("Play selected", "Phát bài đã chọn"),
        PLAY_CHART,
        WS_TABSTOP | BS_OWNERDRAW as u32,
    );

    let hero = control(hwnd, "STATIC", "Trend Wave", 0, 0);
    HERO_FONT.with(|font| SendMessageW(hero, WM_SETFONT, *font as usize, 1));
    let window = Window {
        hero,
        heading: control(hwnd, "STATIC", &model.heading(), 0, 0),
        status: control(hwnd, "STATIC", "", 0, 0),
        play: control(
            hwnd,
            "BUTTON",
            tr!("Play link", "Phát link"),
            PLAY,
            WS_TABSTOP | BS_OWNERDRAW as u32,
        ),
        toggle: control(
            hwnd,
            "BUTTON",
            tr!("Play / Pause", "Phát / Tạm dừng"),
            TOGGLE,
            WS_TABSTOP | BS_OWNERDRAW as u32,
        ),
        input,
        input_label: control(
            hwnd,
            "STATIC",
            tr!("Play a TikTok link", "Phát từ link bài đăng TikTok"),
            0,
            0,
        ),
        chart,
        chart_play,
        refresh: button(hwnd, tr!("Refresh", "Làm mới"), REFRESH),
        previous: button(hwnd, tr!("Previous", "Bài trước"), PREVIOUS),
        next: button(hwnd, tr!("Next", "Bài sau"), NEXT),
        retry: button(hwnd, tr!("Retry", "Thử lại"), RETRY),
        language: button(hwnd, tr!("Language", "Ngôn ngữ"), LANGUAGE),
        favorites: button(
            hwnd,
            tr!("Trending / Favorites", "Trending / Yêu thích"),
            FAVORITES,
        ),
        save: button(hwnd, tr!("Save audio…", "Lưu audio…"), SAVE),
        playlist_input: control(
            hwnd,
            "EDIT",
            "",
            0,
            WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
        ),
        playlist_label: control(hwnd, "STATIC", tr!("Playlist name", "Tên playlist"), 0, 0),
        playlist: button(hwnd, tr!("Open playlist", "Mở playlist"), PLAYLIST),
        folder: button(hwnd, tr!("Open files", "Mở thư mục"), FOLDER),
        mix: button(hwnd, tr!("Play edit", "Phát bản edit"), MIX),
        tray: button(hwnd, tr!("To tray", "Thu vào khay"), TRAY),
        media: RefCell::new(Controls::new(Some(hwnd))),
        model,
    };
    let name = wide(tr!("Playlist name (optional)", "Tên playlist (tùy chọn)"));
    SendMessageW(window.playlist_input, 0x1501, 1, name.as_ptr() as LPARAM);
    SendMessageW(window.playlist_input, EM_LIMITTEXT, 80, 0);
    refresh_chart(&window);
    window
}

unsafe fn refresh_chart(window: &Window) {
    SetWindowTextW(window.heading, wide(&window.model.heading()).as_ptr());
    let rows = window.model.rows();
    SendMessageW(window.chart, LB_RESETCONTENT, 0, 0);
    for row in &rows {
        SendMessageW(window.chart, LB_ADDSTRING, 0, wide(row).as_ptr() as LPARAM);
    }
    if !rows.is_empty() {
        SendMessageW(
            window.chart,
            LB_SETCURSEL,
            window.model.current_index().unwrap_or(0),
            0,
        );
    }
    EnableWindow(window.chart_play, i32::from(!rows.is_empty()));
}

unsafe fn resize(window: &Window, width: i32, height: i32) {
    let width = width.max(735);
    let band = (height - 172).max(220);
    MoveWindow(window.hero, 42, 22, width - 170, 45, 1);
    MoveWindow(window.heading, 44, 73, width - 180, 25, 1);
    MoveWindow(window.refresh, width - 134, 67, 96, 30, 1);
    MoveWindow(window.language, width - 134, 27, 96, 30, 1);
    MoveWindow(window.favorites, 24, 115, 150, 28, 1);
    MoveWindow(window.playlist_label, 185, 122, 90, 18, 1);
    MoveWindow(window.playlist_input, 279, 116, width - 514, 26, 1);
    MoveWindow(window.playlist, width - 225, 115, 95, 28, 1);
    MoveWindow(window.folder, width - 120, 115, 96, 28, 1);
    MoveWindow(window.chart, 24, 153, width - 48, (band - 169).max(38), 1);
    MoveWindow(window.chart_play, 39, band + 4, 140, 30, 1);
    MoveWindow(window.toggle, 189, band + 4, 127, 30, 1);
    MoveWindow(window.previous, 326, band + 4, 76, 30, 1);
    MoveWindow(window.next, 412, band + 4, 76, 30, 1);
    MoveWindow(window.retry, 498, band + 4, 70, 30, 1);
    MoveWindow(window.save, 578, band + 4, 106, 30, 1);
    MoveWindow(window.tray, width - 140, band + 124, 101, 30, 1);
    MoveWindow(window.status, 41, band + 42, width - 82, 24, 1);
    MoveWindow(window.input_label, 41, band + 70, width - 82, 17, 1);
    MoveWindow(window.input, 39, band + 91, width - 294, 25, 1);
    MoveWindow(window.play, width - 246, band + 88, 101, 30, 1);
    MoveWindow(window.mix, width - 140, band + 88, 101, 30, 1);
}
unsafe fn round_panel(dc: HDC, left: i32, top: i32, right: i32, bottom: i32, color: u32) {
    let brush = CreateSolidBrush(color);
    let before_brush = SelectObject(dc, brush);
    let before_pen = SelectObject(dc, GetStockObject(NULL_PEN));
    RoundRect(dc, left, top, right, bottom, 17, 17);
    SelectObject(dc, before_pen);
    SelectObject(dc, before_brush);
    DeleteObject(brush);
}

unsafe fn choose_language(window: HWND, button: HWND) -> Option<&'static str> {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return None;
    }
    let checked = crate::language::current() == crate::language::Language::English;
    AppendMenuW(
        menu,
        if checked { MF_CHECKED } else { MF_STRING },
        1,
        wide("English").as_ptr(),
    );
    AppendMenuW(
        menu,
        if checked { MF_STRING } else { MF_CHECKED },
        2,
        wide("Tiếng Việt").as_ptr(),
    );
    let mut frame = mem::zeroed();
    GetWindowRect(button, &mut frame);
    let selected = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_NONOTIFY,
        frame.left,
        frame.bottom,
        0,
        window,
        ptr::null(),
    );
    DestroyMenu(menu);
    match selected {
        1 => Some("en"),
        2 => Some("vi"),
        _ => None,
    }
}

unsafe fn text_value(control: HWND, limit: i32) -> String {
    let size = GetWindowTextLengthW(control);
    if !(1..=limit).contains(&size) {
        return String::new();
    }
    let mut buffer = vec![0; size as usize + 1];
    let len = GetWindowTextW(control, buffer.as_mut_ptr(), size + 1);
    String::from_utf16_lossy(&buffer[..len as usize])
}

unsafe fn popup(window: HWND, x: i32, y: i32, labels: &[&str]) -> usize {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return 0;
    }
    for (index, label) in labels.iter().enumerate() {
        AppendMenuW(menu, MF_STRING, index + 1, wide(label).as_ptr());
    }
    let command = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_NONOTIFY,
        x,
        y,
        0,
        window,
        ptr::null(),
    );
    DestroyMenu(menu);
    command as usize
}

unsafe fn save_choice(window: HWND, button: HWND) -> Option<(SourceMode, Quality)> {
    let mut frame = mem::zeroed();
    GetWindowRect(button, &mut frame);
    match popup(
        window,
        frame.left,
        frame.bottom,
        &[
            tr!("Keep original quality", "Giữ chất lượng gốc"),
            tr!("MP3 HQ · Standalone sound", "MP3 HQ · Sound riêng"),
            tr!("MP3 HQ · Video edit", "MP3 HQ · Bản edit"),
            tr!("Keep video edit audio", "Giữ audio bản edit"),
        ],
    ) {
        1 => Some((SourceMode::PreferSound, Quality::Original)),
        2 => Some((SourceMode::SoundOnly, Quality::Mp3)),
        3 => Some((SourceMode::VideoOnly, Quality::Mp3)),
        4 => Some((SourceMode::VideoOnly, Quality::Original)),
        _ => None,
    }
}

unsafe fn notify_icon(window: HWND, add: bool) -> bool {
    let mut icon: NOTIFYICONDATAW = mem::zeroed();
    icon.cbSize = mem::size_of::<NOTIFYICONDATAW>() as u32;
    icon.hWnd = window;
    icon.uID = 1;
    icon.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    icon.uCallbackMessage = TRAY_MESSAGE;
    icon.hIcon = LoadIconW(
        GetModuleHandleW(ptr::null()),
        std::ptr::without_provenance(1),
    );
    let name = wide("Trend Wave");
    icon.szTip[..name.len()].copy_from_slice(&name);
    Shell_NotifyIconW(if add { NIM_ADD } else { NIM_DELETE }, &icon) != 0
}

unsafe fn restore_window(hwnd: HWND) {
    ShowWindow(hwnd, SW_RESTORE);
    SetForegroundWindow(hwnd);
    notify_icon(hwnd, false);
}

unsafe extern "system" fn handle_message(
    hwnd: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
) -> LRESULT {
    match message {
        WM_ERASEBKGND => {
            let dc = w as HDC;
            let mut frame = mem::zeroed();
            GetClientRect(hwnd, &mut frame);
            BACKGROUND_BRUSH.with(|brush| FillRect(dc, &frame, *brush));
            let band = (frame.bottom - 172).max(220);
            round_panel(dc, 24, 12, frame.right - 24, 105, TOOLBAR);
            round_panel(
                dc,
                24,
                band - 7,
                frame.right - 24,
                frame.bottom - 12,
                TOOLBAR,
            );
            1
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let dc = w as HDC;
            let surface = message != WM_CTLCOLORSTATIC;
            SetTextColor(dc, FOREGROUND);
            if !surface {
                SetBkMode(dc, TRANSPARENT as i32);
            }
            SetBkColor(dc, if surface { SURFACE } else { TOOLBAR });
            if surface {
                SURFACE_BRUSH.with(|brush| *brush as LRESULT)
            } else {
                let playlist_label = STATE.with(|state| {
                    state
                        .try_borrow()
                        .ok()
                        .and_then(|state| state.as_ref().map(|window| window.playlist_label))
                });
                if playlist_label == Some(l as HWND) {
                    SetBkColor(dc, BACKGROUND);
                    BACKGROUND_BRUSH.with(|brush| *brush as LRESULT)
                } else {
                    TOOLBAR_BRUSH.with(|brush| *brush as LRESULT)
                }
            }
        }
        WM_MEASUREITEM if w == CHART => {
            let item = &mut *(l as *mut MEASUREITEMSTRUCT);
            item.itemHeight = 35;
            1
        }
        WM_DRAWITEM if w == CHART => {
            let item = &*(l as *const DRAWITEMSTRUCT);
            let selected = item.itemState & ODS_SELECTED != 0;
            let brush = CreateSolidBrush(if selected {
                0x004B3345
            } else if item.itemID.is_multiple_of(2) {
                SURFACE
            } else {
                0x002A2024
            });
            FillRect(item.hDC, &item.rcItem, brush);
            DeleteObject(brush);
            if item.itemID != u32::MAX {
                let index = item.itemID as usize;
                let length = SendMessageW(item.hwndItem, LB_GETTEXTLEN, index, 0);
                if (1..=2048).contains(&length) {
                    let mut label = vec![0u16; length as usize + 1];
                    SendMessageW(
                        item.hwndItem,
                        LB_GETTEXT,
                        index,
                        label.as_mut_ptr() as LPARAM,
                    );
                    SetBkMode(item.hDC, TRANSPARENT as i32);
                    SetTextColor(item.hDC, FOREGROUND);
                    let mut text = item.rcItem;
                    if length >= 6 {
                        let mut rank = item.rcItem;
                        rank.left += 17;
                        rank.right = rank.left + 40;
                        SetTextColor(item.hDC, if selected { ACCENT } else { 0x00AE9AAE });
                        DrawTextW(
                            item.hDC,
                            label.as_mut_ptr(),
                            2,
                            &mut rank,
                            DT_SINGLELINE | DT_VCENTER,
                        );
                        SetTextColor(item.hDC, FOREGROUND);
                    }
                    text.left += 53;
                    text.right -= 12;
                    DrawTextW(
                        item.hDC,
                        label.as_mut_ptr(),
                        length as i32,
                        &mut text,
                        DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
                    );
                }
            }
            if item.itemState & ODS_FOCUS != 0 {
                DrawFocusRect(item.hDC, &item.rcItem);
            }
            1
        }
        WM_DRAWITEM => {
            let item = &*(l as *const DRAWITEMSTRUCT);
            let background = if item.itemState & ODS_DISABLED != 0 {
                SURFACE
            } else if item.itemState & ODS_SELECTED != 0 {
                0x004862F0
            } else if w == PLAY_CHART {
                ACCENT
            } else {
                SURFACE
            };
            let brush = CreateSolidBrush(background);
            FillRect(item.hDC, &item.rcItem, brush);
            DeleteObject(brush);
            SetBkMode(item.hDC, TRANSPARENT as i32);
            SetTextColor(
                item.hDC,
                if item.itemState & ODS_DISABLED != 0 {
                    0x008A8186
                } else {
                    FOREGROUND
                },
            );
            let mut label = [0u16; 80];
            let count = GetWindowTextW(item.hwndItem, label.as_mut_ptr(), label.len() as i32);
            let mut frame = item.rcItem;
            DrawTextW(
                item.hDC,
                label.as_mut_ptr(),
                count,
                &mut frame,
                DT_SINGLELINE | DT_CENTER | DT_VCENTER,
            );
            if item.itemState & ODS_FOCUS != 0 {
                DrawFocusRect(item.hDC, &frame);
            }
            1
        }
        TRAY_MESSAGE => {
            match l as u32 {
                WM_LBUTTONUP => restore_window(hwnd),
                WM_RBUTTONUP => {
                    let mut point = mem::zeroed();
                    GetCursorPos(&mut point);
                    SetForegroundWindow(hwnd);
                    match popup(
                        hwnd,
                        point.x,
                        point.y,
                        &[
                            tr!("Open Trend Wave", "Mở Trend Wave"),
                            tr!("Play / Pause", "Phát / Tạm dừng"),
                            tr!("Previous", "Bài trước"),
                            tr!("Next", "Bài sau"),
                            tr!("Exit", "Thoát"),
                        ],
                    ) {
                        1 => restore_window(hwnd),
                        2 => {
                            PostMessageW(hwnd, WM_COMMAND, TOGGLE, 0);
                        }
                        3 => {
                            PostMessageW(hwnd, WM_COMMAND, PREVIOUS, 0);
                        }
                        4 => {
                            PostMessageW(hwnd, WM_COMMAND, NEXT, 0);
                        }
                        5 => {
                            PostMessageW(hwnd, WM_CLOSE, 0, 0);
                        }
                        _ => {}
                    }
                    PostMessageW(hwnd, WM_NULL, 0, 0);
                }
                _ => {}
            }
            0
        }
        WM_APPCOMMAND => {
            let command = ((l >> 16) & 0xfff) as u32;
            let action = match command {
                APPCOMMAND_MEDIA_PLAY_PAUSE => TOGGLE,
                APPCOMMAND_MEDIA_NEXTTRACK => NEXT,
                APPCOMMAND_MEDIA_PREVIOUSTRACK => PREVIOUS,
                _ => return DefWindowProcW(hwnd, message, w, l),
            };
            PostMessageW(hwnd, WM_COMMAND, action, 0);
            1
        }
        WM_GETMINMAXINFO => {
            let limits = &mut *(l as *mut MINMAXINFO);
            limits.ptMinTrackSize.x = 765;
            limits.ptMinTrackSize.y = 470;
            0
        }
        WM_CREATE => {
            let window = create(hwnd);
            STATE.with(|state| *state.borrow_mut() = Some(window));
            SetTimer(hwnd, 1, 160, None);
            0
        }
        WM_SIZE | WM_TIMER | WM_COMMAND => {
            STATE.with(|state| {
                let state = state.borrow();
                let Some(window) = state.as_ref() else {
                    return;
                };
                match message {
                    WM_SIZE => {
                        resize(window, (l & 0xffff) as i32, ((l >> 16) & 0xffff) as i32);
                        InvalidateRect(hwnd, ptr::null(), 1);
                    }
                    WM_TIMER => {
                        let mut media = window.media.borrow_mut();
                        while let Some(action) = media.next() {
                            use media_controls::Action::*;
                            match action {
                                Play => window.model.audio.set_playing(true),
                                Pause => window.model.audio.set_playing(false),
                                Toggle => window.model.audio.toggle(),
                                Next => {
                                    PostMessageW(hwnd, WM_COMMAND, NEXT, 0);
                                }
                                Previous => {
                                    PostMessageW(hwnd, WM_COMMAND, PREVIOUS, 0);
                                }
                            }
                        }
                        if let Some((title, position, playing)) = window.model.now_playing() {
                            media.update(&title, playing, position);
                        } else {
                            media.stop();
                        }
                        drop(media);
                        if let Some((status, changed)) = window.model.poll_library() {
                            SetWindowTextW(window.status, wide(&status).as_ptr());
                            if changed {
                                refresh_chart(window);
                            }
                        }
                        if window.model.poll_chart() {
                            refresh_chart(window);
                            EnableWindow(window.refresh, 1);
                        }
                        while let Some(event) = window.model.next_status(|index| {
                            SendMessageW(window.chart, LB_SETCURSEL, index, 0);
                        }) {
                            SetWindowTextW(window.status, wide(&event).as_ptr());
                        }
                    }
                    WM_COMMAND => match w & 0xffff {
                        PLAY | MIX => {
                            let input = text_value(window.input, 2048);
                            if input.trim().is_empty() {
                                SetWindowTextW(
                                    window.status,
                                    wide(tr!("Enter a TikTok URL.", "Dán link TikTok.")).as_ptr(),
                                );
                            } else if w & 0xffff == MIX {
                                window.model.play_video(input);
                            } else {
                                window.model.play_link(input);
                            }
                        }
                        FAVORITES => {
                            window.model.toggle_library();
                            refresh_chart(window);
                        }
                        PLAYLIST => {
                            let name = text_value(window.playlist_input, 80);
                            if name.trim().is_empty() {
                                let lists = library::playlists();
                                let mut labels = vec![tr!("All favorites", "Tất cả bài yêu thích")];
                                labels.extend(lists.iter().map(String::as_str));
                                let mut frame = mem::zeroed();
                                GetWindowRect(window.playlist, &mut frame);
                                let selection = popup(hwnd, frame.left, frame.bottom, &labels);
                                if selection != 0 {
                                    let name = selection
                                        .checked_sub(2)
                                        .and_then(|i| lists.get(i))
                                        .map_or("", String::as_str);
                                    window.model.playlist(name);
                                }
                            } else {
                                window.model.playlist(&name);
                            }
                            refresh_chart(window);
                        }
                        FOLDER => {
                            if let Err(error) = library::open() {
                                SetWindowTextW(window.status, wide(&error).as_ptr());
                            }
                        }
                        SAVE => {
                            if let Some((mode, quality)) = save_choice(hwnd, window.save) {
                                let name = text_value(window.playlist_input, 80);
                                let status = window.model.save(
                                    &name,
                                    &text_value(window.input, 2048),
                                    mode,
                                    quality,
                                );
                                SetWindowTextW(window.status, wide(status).as_ptr());
                                refresh_chart(window);
                            }
                        }
                        TRAY => {
                            if notify_icon(hwnd, true) {
                                ShowWindow(hwnd, SW_HIDE);
                            }
                        }
                        TOGGLE => window.model.audio.toggle(),
                        RETRY => window.model.retry(),
                        LANGUAGE => {
                            if let Some(code) = choose_language(hwnd, window.language) {
                                if code != tr!("en", "vi") {
                                    if crate::language::restart(code).is_ok() {
                                        PostMessageW(hwnd, WM_CLOSE, 0, 0);
                                    } else {
                                        SetWindowTextW(
                                            window.status,
                                            wide(tr!(
                                                "Could not save the language.",
                                                "Không lưu được ngôn ngữ."
                                            ))
                                            .as_ptr(),
                                        );
                                    }
                                }
                            }
                        }
                        REFRESH => {
                            if window.model.refresh() {
                                EnableWindow(window.refresh, 0);
                                SetWindowTextW(
                                    window.heading,
                                    wide(&window.model.heading()).as_ptr(),
                                );
                            }
                        }
                        PREVIOUS | NEXT => {
                            let index = SendMessageW(window.chart, LB_GETCURSEL, 0, 0);
                            let offset = if w & 0xffff == PREVIOUS { -1 } else { 1 };
                            if let Some(next) =
                                window.model.step(usize::try_from(index).ok(), offset)
                            {
                                SendMessageW(window.chart, LB_SETCURSEL, next, 0);
                            }
                        }
                        PLAY_CHART | CHART
                            if w & 0xffff == PLAY_CHART || (w >> 16) == LBN_DBLCLK as usize =>
                        {
                            let index = SendMessageW(window.chart, LB_GETCURSEL, 0, 0);
                            if index >= 0 {
                                window.model.play_rank(index as usize);
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            });
            0
        }
        WM_DESTROY => {
            notify_icon(hwnd, false);
            STATE.with(|state| {
                if let Some(window) = state.borrow().as_ref() {
                    window.model.remember_position(true);
                }
            });
            KillTimer(hwnd, 1);
            STATE.with(|state| state.borrow_mut().take());
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, message, w, l),
    }
}
