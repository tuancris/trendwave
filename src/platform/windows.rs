use crate::language::tr;

use std::{cell::RefCell, ffi::c_void, mem, ptr};

use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    Graphics::{Dwm::DwmSetWindowAttribute, Gdi::*},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED},
        Input::KeyboardAndMouse::EnableWindow,
        WindowsAndMessaging::*,
    },
};

use crate::model::Model;

const PLAY: usize = 1;
const TOGGLE: usize = 2;
const CHART: usize = 3;
const PLAY_CHART: usize = 4;
const REFRESH: usize = 5;
const PREVIOUS: usize = 6;
const NEXT: usize = 7;
const RETRY: usize = 8;
const LANGUAGE: usize = 9;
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

        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            wide("Trend Wave").as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            880,
            650,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }
        let dark = 1i32;
        DwmSetWindowAttribute(hwnd, 20, (&dark as *const i32).cast(), 4);
        let mut message: MSG = mem::zeroed();
        while GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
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
        model,
    };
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
    let width = width.max(570);
    let band = (height - 141).max(172);
    MoveWindow(window.hero, 42, 22, width - 170, 45, 1);
    MoveWindow(window.heading, 44, 73, width - 180, 25, 1);
    MoveWindow(window.refresh, width - 134, 67, 96, 30, 1);
    MoveWindow(window.language, width - 134, 27, 96, 30, 1);
    MoveWindow(window.chart, 24, 120, width - 48, (band - 136).max(38), 1);
    MoveWindow(window.chart_play, 39, band + 4, 140, 30, 1);
    MoveWindow(window.toggle, 189, band + 4, 127, 30, 1);
    MoveWindow(window.previous, 326, band + 4, 76, 30, 1);
    MoveWindow(window.next, 412, band + 4, 76, 30, 1);
    MoveWindow(window.retry, 498, band + 4, 70, 30, 1);
    MoveWindow(window.status, 41, band + 42, width - 82, 24, 1);
    MoveWindow(window.input_label, 41, band + 70, width - 82, 17, 1);
    MoveWindow(window.input, 39, band + 91, width - 188, 25, 1);
    MoveWindow(window.play, width - 140, band + 88, 101, 30, 1);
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
            let band = (frame.bottom - 141).max(172);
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
                TOOLBAR_BRUSH.with(|brush| *brush as LRESULT)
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
        WM_GETMINMAXINFO => {
            let limits = &mut *(l as *mut MINMAXINFO);
            limits.ptMinTrackSize.x = 600;
            limits.ptMinTrackSize.y = 310;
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
                        PLAY => {
                            let size = GetWindowTextLengthW(window.input);
                            if (1..=2048).contains(&size) {
                                let mut input = vec![0; size as usize + 1];
                                let written =
                                    GetWindowTextW(window.input, input.as_mut_ptr(), size + 1);
                                window.model.play_link(String::from_utf16_lossy(
                                    &input[..written as usize],
                                ));
                            } else {
                                SetWindowTextW(
                                    window.status,
                                    wide(tr!(
                                        "Enter a TikTok URL (up to 2,048 characters).",
                                        "Dán link TikTok (tối đa 2048 ký tự)."
                                    ))
                                    .as_ptr(),
                                );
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
            KillTimer(hwnd, 1);
            STATE.with(|state| state.borrow_mut().take());
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, message, w, l),
    }
}
