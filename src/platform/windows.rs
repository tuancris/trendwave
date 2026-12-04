use crate::language::tr;

#[path = "windows_art.rs"]
mod art;

use std::{cell::RefCell, collections::BTreeMap, ffi::c_void, mem, ptr};

use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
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
        HiDpi::{GetDpiForSystem, GetDpiForWindow},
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
const TRENDING: usize = 16;
const MORE: usize = 17;
const UPDATE: usize = 18;
const TRAY_MESSAGE: u32 = WM_APP + 1;
const TOOLBAR: u32 = 0x001B1C1B;
const ACCENT: u32 = 0x008FE7C2;
const SURFACE: u32 = 0x00242523;
const BACKGROUND: u32 = 0x00121312;
const FOREGROUND: u32 = 0x00F1F3F2;
const MUTED: u32 = 0x00A5AEA8;
const INK: u32 = 0x00141C16;

thread_local! {
    static BACKGROUND_BRUSH: HBRUSH = unsafe { CreateSolidBrush(BACKGROUND) };
    static SURFACE_BRUSH: HBRUSH = unsafe { CreateSolidBrush(SURFACE) };
    static TOOLBAR_BRUSH: HBRUSH = unsafe { CreateSolidBrush(TOOLBAR) };
    static FONTS: RefCell<BTreeMap<u32, Fonts>> = const { RefCell::new(BTreeMap::new()) };
}

#[derive(Clone, Copy)]
struct Dpi(u32);

impl Dpi {
    unsafe fn for_window(window: HWND) -> Self {
        let dpi = GetDpiForWindow(window);
        Self(if dpi == 0 { 96 } else { dpi })
    }

    fn px(self, value: i32) -> i32 {
        ((i64::from(value) * i64::from(self.0) + 48) / 96) as i32
    }

    fn dip(self, value: i32) -> i32 {
        ((i64::from(value) * 96 + i64::from(self.0) / 2) / i64::from(self.0)) as i32
    }
}

struct Fonts([HFONT; 4]);

impl Drop for Fonts {
    fn drop(&mut self) {
        for handle in self.0 {
            if !handle.is_null() {
                unsafe {
                    DeleteObject(handle);
                }
            }
        }
    }
}

const LABEL_FONT: usize = 0;
const HERO_FONT: usize = 1;
const SECTION_FONT: usize = 2;
const CARD_FONT: usize = 3;

unsafe fn fonts(dpi: Dpi) -> [HFONT; 4] {
    FONTS.with(|cache| {
        let mut cache = cache.borrow_mut();
        let handles = cache.entry(dpi.0).or_insert_with(|| {
            Fonts(
                [(15, 400), (23, 700), (28, 700), (22, 700)].map(|(size, weight)| {
                    let height = dpi.px(size);
                    // Grayscale smoothing avoids color fringes against the dark surfaces.
                    CreateFontW(
                        -height,
                        0,
                        0,
                        0,
                        weight,
                        0,
                        0,
                        0,
                        1,
                        0,
                        0,
                        ANTIALIASED_QUALITY as u32,
                        0,
                        wide("Segoe UI").as_ptr(),
                    )
                }),
            )
        });
        handles.0.map(|handle| {
            if handle.is_null() {
                GetStockObject(DEFAULT_GUI_FONT)
            } else {
                handle
            }
        })
    })
}

unsafe extern "system" fn set_child_font(child: HWND, font: LPARAM) -> i32 {
    SendMessageW(child, WM_SETFONT, font as usize, 0);
    1
}

unsafe fn apply_fonts(hwnd: HWND, window: &Window, dpi: Dpi) {
    let handles = fonts(dpi);
    EnumChildWindows(hwnd, Some(set_child_font), handles[LABEL_FONT] as LPARAM);
    SendMessageW(window.hero, WM_SETFONT, handles[HERO_FONT] as WPARAM, 0);
    SendMessageW(
        window.section,
        WM_SETFONT,
        handles[SECTION_FONT] as WPARAM,
        0,
    );
    SendMessageW(window.chart, LB_SETITEMHEIGHT, 0, dpi.px(39) as LPARAM);
}

struct Window {
    model: Model,
    hero: HWND,
    heading: HWND,
    section: HWND,
    input: HWND,
    input_label: HWND,
    status: HWND,
    chart: HWND,
    play: HWND,
    toggle: HWND,
    chart_play: HWND,
    refresh: HWND,
    update_button: HWND,
    updates: crate::updates::Checker,
    previous: HWND,
    next: HWND,
    language: HWND,
    favorites: HWND,
    trending: HWND,
    more: HWND,
    save: HWND,
    playlist_input: HWND,
    playlist_label: HWND,
    playlist: HWND,
    mix: HWND,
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
        let dpi = Dpi(GetDpiForSystem().max(96));
        let mut work_area = RECT::default();
        let has_work_area =
            SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work_area as *mut RECT).cast(), 0) != 0;
        let width = if has_work_area {
            dpi.px(1008).min(work_area.right - work_area.left)
        } else {
            dpi.px(1008)
        };
        let height = if has_work_area {
            dpi.px(752).min(work_area.bottom - work_area.top)
        } else {
            dpi.px(752)
        };
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            wide("Trend Wave").as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            width,
            height,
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
    CreateWindowExW(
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
    )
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
        WS_VSCROLL
            | WS_TABSTOP
            | (LBS_NOTIFY | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS | LBS_NOINTEGRALHEIGHT) as u32,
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

    let window = Window {
        hero,
        heading: control(hwnd, "STATIC", &model.heading(), 0, 0),
        section: control(hwnd, "STATIC", model.view_title(), 0, 0),
        status: control(
            hwnd,
            "STATIC",
            tr!("Ready to listen", "Sẵn sàng phát"),
            0,
            0,
        ),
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
            tr!("Play", "Phát"),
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
        update_button: button(hwnd, crate::updates::button_label(), UPDATE),
        updates: crate::updates::Checker::new(),
        previous: button(hwnd, tr!("Previous", "Bài trước"), PREVIOUS),
        next: button(hwnd, tr!("Next", "Bài sau"), NEXT),
        language: button(hwnd, tr!("Language", "Ngôn ngữ"), LANGUAGE),
        favorites: button(hwnd, tr!("Favorites", "Yêu thích"), FAVORITES),
        trending: button(hwnd, tr!("Trending sounds", "Sound thịnh hành"), TRENDING),
        more: button(hwnd, tr!("More", "Thêm"), MORE),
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
        mix: button(hwnd, tr!("Play edit", "Phát bản edit"), MIX),
        media: RefCell::new(Controls::new(Some(hwnd))),
        model,
    };
    let name = wide(tr!("Playlist name (optional)", "Tên playlist (tùy chọn)"));
    SendMessageW(window.playlist_input, 0x1501, 1, name.as_ptr() as LPARAM);
    SendMessageW(window.playlist_input, EM_LIMITTEXT, 80, 0);
    apply_fonts(hwnd, &window, Dpi::for_window(hwnd));
    refresh_chart(&window);
    window
}

unsafe fn refresh_chart(window: &Window) {
    SetWindowTextW(window.section, wide(window.model.view_title()).as_ptr());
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

unsafe fn resize(window: &Window, width: i32, height: i32, dpi: Dpi) {
    let width = dpi.dip(width);
    let height = dpi.dip(height);
    let place = |handle, x, y, w, h, repaint| {
        MoveWindow(
            handle,
            dpi.px(x),
            dpi.px(y),
            dpi.px(x + w) - dpi.px(x),
            dpi.px(y + h) - dpi.px(y),
            repaint,
        );
    };
    let width = width.max(735);
    let band = (height - 128).max(418);
    let margin = 26;
    let card_width = (width - 2 * margin - 28) / 3;
    place(window.hero, margin, 16, 240, 36, 1);
    place(window.language, width - 120, 18, 94, 32, 1);
    place(window.refresh, width - 224, 18, 94, 32, 1);
    place(window.update_button, width - 328, 18, 94, 32, 1);
    place(window.trending, margin, 67, card_width, 142, 1);
    place(
        window.favorites,
        margin + card_width + 14,
        67,
        card_width,
        142,
        1,
    );
    place(
        window.playlist,
        margin + (card_width + 14) * 2,
        67,
        card_width,
        142,
        1,
    );
    place(window.section, margin, 231, width - 355, 40, 1);
    place(window.heading, margin, 270, width - 300, 24, 1);
    place(window.playlist_label, width - 281, 241, 103, 23, 1);
    place(window.playlist_input, width - 174, 232, 148, 34, 1);
    place(
        window.chart,
        margin,
        306,
        width - 2 * margin,
        (band - 319).max(75),
        1,
    );
    let middle = width / 2;
    place(
        window.status,
        margin + 13,
        band + 19,
        (middle - 204).max(140),
        32,
        1,
    );
    place(window.previous, middle - 145, band + 12, 71, 36, 1);
    place(window.toggle, middle - 64, band + 12, 128, 36, 1);
    place(window.next, middle + 74, band + 12, 71, 36, 1);
    place(window.save, width - 226, band + 12, 118, 36, 1);
    place(window.more, width - 99, band + 12, 60, 36, 1);
    place(window.input_label, margin + 13, band + 62, 164, 24, 1);
    place(window.input, margin + 178, band + 58, width - 452, 34, 1);
    place(window.play, width - 238, band + 57, 95, 36, 1);
    place(window.mix, width - 133, band + 57, 94, 36, 1);
    place(window.chart_play, width - 168, 270, 142, 29, 1);
}

unsafe fn round_panel(
    dc: HDC,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    color: u32,
    radius: i32,
) {
    let brush = CreateSolidBrush(color);
    let before_brush = SelectObject(dc, brush);
    let before_pen = SelectObject(dc, GetStockObject(NULL_PEN));
    RoundRect(dc, left, top, right, bottom, radius, radius);
    SelectObject(dc, before_pen);
    SelectObject(dc, before_brush);
    DeleteObject(brush);
}

fn label_rect(
    mut frame: windows_sys::Win32::Foundation::RECT,
    left: i32,
    right: i32,
) -> windows_sys::Win32::Foundation::RECT {
    frame.left += left;
    frame.right -= right;
    frame
}

unsafe fn draw_label(
    dc: HDC,
    text: &str,
    mut frame: windows_sys::Win32::Foundation::RECT,
    color: u32,
    centered: bool,
) {
    let text = wide(text);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, color);
    let flags = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX;
    DrawTextW(
        dc,
        text.as_ptr(),
        text.len() as i32 - 1,
        &mut frame,
        if centered { flags | DT_CENTER } else { flags },
    );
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
    let dpi = Dpi::for_window(hwnd);
    match message {
        WM_ERASEBKGND => {
            let dc = w as HDC;
            let mut frame = mem::zeroed();
            GetClientRect(hwnd, &mut frame);
            BACKGROUND_BRUSH.with(|brush| FillRect(dc, &frame, *brush));
            let band = dpi.px((dpi.dip(frame.bottom) - 128).max(418));
            round_panel(
                dc,
                dpi.px(26),
                band,
                frame.right - dpi.px(26),
                frame.bottom - dpi.px(14),
                TOOLBAR,
                dpi.px(17),
            );
            1
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let dc = w as HDC;
            let state = STATE.with(|state| {
                state.try_borrow().ok().and_then(|state| {
                    state.as_ref().map(|window| {
                        (
                            window.status,
                            window.input_label,
                            window.heading,
                            window.playlist_label,
                        )
                    })
                })
            });
            let (player, secondary) =
                state.map_or((false, false), |(status, input, heading, playlist)| {
                    let handle = l as HWND;
                    (
                        handle == status || handle == input,
                        handle == heading || handle == playlist || handle == input,
                    )
                });
            SetTextColor(dc, if secondary { MUTED } else { FOREGROUND });
            if message != WM_CTLCOLORSTATIC {
                SetBkColor(dc, SURFACE);
                SURFACE_BRUSH.with(|brush| *brush as LRESULT)
            } else if player {
                SetBkColor(dc, TOOLBAR);
                TOOLBAR_BRUSH.with(|brush| *brush as LRESULT)
            } else {
                SetBkColor(dc, BACKGROUND);
                BACKGROUND_BRUSH.with(|brush| *brush as LRESULT)
            }
        }
        WM_MEASUREITEM if w == CHART => {
            let item = &mut *(l as *mut MEASUREITEMSTRUCT);
            item.itemHeight = dpi.px(39) as u32;
            1
        }
        WM_DRAWITEM if w == CHART => {
            let item = &*(l as *const DRAWITEMSTRUCT);
            let old_font = SelectObject(item.hDC, fonts(dpi)[LABEL_FONT]);
            let selected = item.itemState & ODS_SELECTED != 0;
            let frame = item.rcItem;
            let brush = CreateSolidBrush(if selected { 0x002F3C32 } else { 0x00181918 });
            FillRect(item.hDC, &frame, brush);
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
                    let label = String::from_utf16_lossy(&label[..length as usize]);
                    let (rank, label) = label.split_once("    ").unwrap_or(("", &label));
                    let (title, artist) = label.split_once("  ·  ").unwrap_or((label, ""));
                    draw_label(
                        item.hDC,
                        rank,
                        label_rect(frame, dpi.px(14), frame.right - frame.left - dpi.px(49)),
                        if selected { ACCENT } else { MUTED },
                        false,
                    );
                    let split = (frame.right - frame.left) * 63 / 100;
                    let title_right = if artist.is_empty() {
                        dpi.px(12)
                    } else {
                        frame.right - frame.left - split + dpi.px(8)
                    };
                    draw_label(
                        item.hDC,
                        title,
                        label_rect(frame, dpi.px(53), title_right),
                        FOREGROUND,
                        false,
                    );
                    if !artist.is_empty() {
                        draw_label(
                            item.hDC,
                            artist,
                            label_rect(frame, split, dpi.px(15)),
                            MUTED,
                            false,
                        );
                    }
                }
            }
            if item.itemState & ODS_FOCUS != 0 {
                DrawFocusRect(item.hDC, &frame);
            }
            SelectObject(item.hDC, old_font);
            1
        }
        WM_DRAWITEM => {
            let item = &*(l as *const DRAWITEMSTRUCT);
            let frame = item.rcItem;
            let pressed = item.itemState & ODS_SELECTED != 0;
            let disabled = item.itemState & ODS_DISABLED != 0;
            let card = matches!(w, TRENDING | FAVORITES | PLAYLIST);
            let old_font = SelectObject(
                item.hDC,
                fonts(dpi)[if card { CARD_FONT } else { LABEL_FONT }],
            );
            if card {
                let art_index = if w == TRENDING {
                    0
                } else if w == FAVORITES {
                    1
                } else {
                    2
                };
                BACKGROUND_BRUSH.with(|brush| FillRect(item.hDC, &frame, *brush));
                art::draw(item.hDC, frame, art_index, pressed, dpi);
                let mut title = label_rect(frame, dpi.px(16), dpi.px(12));
                title.top = frame.bottom - dpi.px(46);
                let label = text_value(item.hwndItem, 100);
                draw_label(item.hDC, &label, title, 0x00FFFFFF, false);
            } else {
                let primary =
                    w == TOGGLE || (w == UPDATE && text_value(item.hwndItem, 100).starts_with('↓'));
                let in_player = matches!(w, PLAY | MIX | TOGGLE | PREVIOUS | NEXT | SAVE | MORE);
                if in_player {
                    TOOLBAR_BRUSH.with(|brush| FillRect(item.hDC, &frame, *brush));
                } else {
                    BACKGROUND_BRUSH.with(|brush| FillRect(item.hDC, &frame, *brush));
                }
                let fill = if disabled {
                    TOOLBAR
                } else if primary && pressed {
                    0x0077C8A5
                } else if primary {
                    ACCENT
                } else if pressed {
                    0x003A413B
                } else {
                    SURFACE
                };
                round_panel(
                    item.hDC,
                    frame.left,
                    frame.top,
                    frame.right,
                    frame.bottom,
                    fill,
                    dpi.px(17),
                );
                let label = text_value(item.hwndItem, 100);
                draw_label(
                    item.hDC,
                    &label,
                    label_rect(frame, dpi.px(4), dpi.px(4)),
                    if disabled {
                        MUTED
                    } else if primary {
                        INK
                    } else {
                        FOREGROUND
                    },
                    true,
                );
            }
            if item.itemState & ODS_FOCUS != 0 {
                DrawFocusRect(item.hDC, &frame);
            }
            SelectObject(item.hDC, old_font);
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
            limits.ptMinTrackSize.x = dpi.px(765);
            limits.ptMinTrackSize.y = dpi.px(595);
            0
        }
        WM_DPICHANGED => {
            let new_dpi = Dpi((w as u32 & 0xffff).max(96));
            STATE.with(|state| {
                if let Some(window) = state.borrow().as_ref() {
                    apply_fonts(hwnd, window, new_dpi);
                }
            });
            let suggested = &*(l as *const RECT);
            SetWindowPos(
                hwnd,
                ptr::null_mut(),
                suggested.left,
                suggested.top,
                suggested.right - suggested.left,
                suggested.bottom - suggested.top,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            let mut client = RECT::default();
            GetClientRect(hwnd, &mut client);
            STATE.with(|state| {
                if let Some(window) = state.borrow().as_ref() {
                    resize(window, client.right, client.bottom, new_dpi);
                }
            });
            RedrawWindow(
                hwnd,
                ptr::null(),
                ptr::null_mut(),
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
            );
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
                    WM_SIZE if w as u32 != SIZE_MINIMIZED => {
                        resize(
                            window,
                            (l & 0xffff) as i32,
                            ((l >> 16) & 0xffff) as i32,
                            dpi,
                        );
                        InvalidateRect(hwnd, ptr::null(), 1);
                    }
                    WM_TIMER => {
                        if let Some(notice) = window.updates.poll() {
                            SetWindowTextW(window.update_button, wide(&notice.label).as_ptr());
                            InvalidateRect(window.update_button, ptr::null(), 0);
                            if let Some(status) = notice.status {
                                SetWindowTextW(window.status, wide(&status).as_ptr());
                            }
                        }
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
                            let label = if playing {
                                tr!("Pause", "Tạm dừng")
                            } else {
                                tr!("Resume", "Phát tiếp")
                            };
                            if text_value(window.toggle, 64) != label {
                                SetWindowTextW(window.toggle, wide(label).as_ptr());
                            }
                        } else {
                            media.stop();
                            let label = tr!("Play", "Phát");
                            if text_value(window.toggle, 64) != label {
                                SetWindowTextW(window.toggle, wide(label).as_ptr());
                            }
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
                        TRENDING => {
                            window.model.show_trending();
                            refresh_chart(window);
                        }
                        UPDATE => {
                            SetWindowTextW(window.status, wide(window.updates.click()).as_ptr());
                        }
                        MORE => {
                            let mut frame = mem::zeroed();
                            GetWindowRect(window.more, &mut frame);
                            let action = match popup(
                                hwnd,
                                frame.left,
                                frame.bottom,
                                &[
                                    tr!("Retry audio", "Thử lại"),
                                    tr!("Open saved files", "Mở thư mục lưu"),
                                    tr!("Send to tray", "Thu vào khay"),
                                ],
                            ) {
                                1 => RETRY,
                                2 => FOLDER,
                                3 => TRAY,
                                _ => 0,
                            };
                            if action != 0 {
                                PostMessageW(hwnd, WM_COMMAND, action, 0);
                            }
                        }
                        FAVORITES => {
                            window.model.show_favorites();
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
                        TOGGLE => {
                            if window.model.now_playing().is_some() {
                                window.model.audio.toggle();
                            } else {
                                let index = SendMessageW(window.chart, LB_GETCURSEL, 0, 0);
                                if let Ok(index) = usize::try_from(index) {
                                    window.model.play_rank(index);
                                }
                            }
                        }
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

#[cfg(test)]
mod dpi_tests {
    use super::Dpi;

    #[test]
    fn layout_and_font_sizes_follow_monitor_scale() {
        for (dpi, expected) in [(96, 100), (120, 125), (144, 150), (192, 200)] {
            let dpi = Dpi(dpi);
            assert_eq!(dpi.px(100), expected);
            assert_eq!(dpi.dip(expected), 100);
        }
        assert_eq!(Dpi(120).px(15), 19);
    }
}
