use std::{mem, sync::LazyLock};

use windows_sys::Win32::{Foundation::RECT, Graphics::Gdi::*};

const COVER: i32 = 360;
const WIDTH: i32 = COVER * 3;
const ART: &[u8] = include_bytes!("../../assets/collection-art.jpg");

static PIXELS: LazyLock<Option<Vec<u8>>> = LazyLock::new(|| {
    let image = image::load_from_memory_with_format(ART, image::ImageFormat::Jpeg)
        .ok()?
        .into_rgb8();
    if image.dimensions() != (WIDTH as u32, COVER as u32) {
        return None;
    }
    let mut buffer = Vec::with_capacity((WIDTH * COVER * 4) as usize);
    for (_, y, pixel) in image.enumerate_pixels() {
        let brightness = if y <= 175 {
            0.94
        } else {
            (0.94 - (y - 175) as f32 / 255.0).max(0.35)
        };
        buffer.extend([
            (pixel[2] as f32 * brightness) as u8,
            (pixel[1] as f32 * brightness) as u8,
            (pixel[0] as f32 * brightness) as u8,
            0,
        ]);
    }
    Some(buffer)
});

pub unsafe fn draw(dc: HDC, frame: RECT, index: i32, pressed: bool, dpi: super::Dpi) {
    let width = frame.right - frame.left;
    let height = frame.bottom - frame.top;
    if width <= 0 || height <= 0 {
        return;
    }
    let Some(pixels) = PIXELS.as_ref() else {
        super::round_panel(
            dc,
            frame.left,
            frame.top,
            frame.right,
            frame.bottom,
            super::SURFACE,
            dpi.px(17),
        );
        return;
    };
    let saved = SaveDC(dc);
    if saved == 0 {
        return;
    }
    let region = CreateRoundRectRgn(
        frame.left,
        frame.top,
        frame.right + 1,
        frame.bottom + 1,
        dpi.px(18),
        dpi.px(18),
    );
    if !region.is_null() {
        ExtSelectClipRgn(dc, region, RGN_AND);
        DeleteObject(region);
    }
    let mut info: BITMAPINFO = mem::zeroed();
    info.bmiHeader.biSize = mem::size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = WIDTH;
    info.bmiHeader.biHeight = -COVER;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    let crop = (COVER * height / width).clamp(1, COVER);
    SetStretchBltMode(dc, HALFTONE);
    StretchDIBits(
        dc,
        frame.left,
        frame.top,
        width,
        height,
        index * COVER,
        (COVER - crop) / 2 + 6.min(COVER - crop),
        COVER,
        crop,
        pixels.as_ptr().cast(),
        &info,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
    if pressed {
        let brush = CreateSolidBrush(super::ACCENT);
        let outline = RECT {
            left: frame.left,
            top: frame.bottom - dpi.px(3),
            right: frame.right,
            bottom: frame.bottom,
        };
        FillRect(dc, &outline, brush);
        DeleteObject(brush);
    }
    RestoreDC(dc, saved);
}
