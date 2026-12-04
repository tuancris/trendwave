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
const ACCENT: u32 = 0x005B78FF;
const SURFACE: u32 = 0x00231B1B;
const BACKGROUND: u32 = 0x00110E11;
const FOREGROUND: u32 = 0x00F9F3F6;

thread_local! {
    static BACKGROUND_BRUSH: HBRUSH = unsafe { CreateSolidBrush(BACKGROUND) };
    static SURFACE_BRUSH: HBRUSH = unsafe { CreateSolidBrush(SURFACE) };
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
            770,
            570,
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
    let placeholder = wide("Dán link video, bài ảnh hoặc sound TikTok");
    SendMessageW(input, 0x1501, 1, placeholder.as_ptr() as LPARAM);
    let chart_play = control(
        hwnd,
        "BUTTON",
        "Phát bài đã chọn",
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
            "Phát link",
            PLAY,
            WS_TABSTOP | BS_OWNERDRAW as u32,
        ),
        toggle: control(
            hwnd,
            "BUTTON",
            "Phát / Tạm dừng",
            TOGGLE,
            WS_TABSTOP | BS_OWNERDRAW as u32,
        ),
        input,
        input_label: control(hwnd, "STATIC", "Phát từ link bài đăng TikTok", 0, 0),
        chart,
        chart_play,
        refresh: button(hwnd, "Làm mới", REFRESH),
        previous: button(hwnd, "Bài trước", PREVIOUS),
        next: button(hwnd, "Bài sau", NEXT),
        retry: button(hwnd, "Thử lại", RETRY),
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
    let band = (height - 117).max(172);
    MoveWindow(window.hero, 24, 20, width - 48, 45, 1);
    MoveWindow(window.heading, 26, 72, width - 154, 25, 1);
    MoveWindow(window.refresh, width - 119, 62, 95, 29, 1);
    MoveWindow(window.chart, 24, 105, width - 48, (band - 115).max(45), 1);
    MoveWindow(window.chart_play, 24, band, 140, 30, 1);
    MoveWindow(window.toggle, 174, band, 127, 30, 1);
    MoveWindow(window.previous, 311, band, 76, 30, 1);
    MoveWindow(window.next, 397, band, 76, 30, 1);
    MoveWindow(window.retry, 483, band, 70, 30, 1);
    MoveWindow(window.status, 26, band + 34, width - 52, 24, 1);
    MoveWindow(window.input_label, 26, band + 61, width - 52, 17, 1);
    MoveWindow(window.input, 24, band + 81, width - 158, 25, 1);
    MoveWindow(window.play, width - 125, band + 79, 101, 30, 1);
}
unsafe extern "system" fn handle_message(
    hwnd: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
) -> LRESULT {
    match message {
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let dc = w as HDC;
            let surface = message != WM_CTLCOLORSTATIC;
            SetTextColor(dc, FOREGROUND);
            SetBkColor(dc, if surface { SURFACE } else { BACKGROUND });
            if surface {
                SURFACE_BRUSH.with(|brush| *brush as LRESULT)
            } else {
                BACKGROUND_BRUSH.with(|brush| *brush as LRESULT)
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
                    text.left += 16;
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
                    WM_SIZE => resize(window, (l & 0xffff) as i32, ((l >> 16) & 0xffff) as i32),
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
                                    wide("Dán link TikTok (tối đa 2048 ký tự).").as_ptr(),
                                );
                            }
                        }
                        TOGGLE => window.model.audio.toggle(),
                        RETRY => window.model.retry(),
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
