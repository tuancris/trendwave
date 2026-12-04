<p align="center"><img src="packaging/icons/trend-wave.png" alt="Trend Wave" width="104"></p>

# Trend Wave

Trình nghe sound TikTok cho Windows và macOS.

## Cài đặt và chọn ngôn ngữ

Trên Windows, mở **bộ cài setup EXE**. Hộp thoại đầu tiên hỏi bằng tiếng Anh và có hai lựa chọn **English** và **Tiếng Việt**. Bộ cài và app dùng ngôn ngữ đã chọn. Có thể đổi lại qua nút **Ngôn ngữ / Language** trong app, kể cả bản portable và macOS.

## Dùng như thế nào?

1. Mở app. Danh sách **Trend Wave** tự tải từ [TokConnect Hot Sounds](https://tokconnect.com/trends/songs/). Dòng dưới tiêu đề ghi số bài, phạm vi và ngày của bảng.
2. Chọn một sound, rồi bấm **Phát bài đã chọn**. Trên Windows có thể bấm đúp vào dòng. App tìm nguồn audio lúc bạn chọn bài, giữ audio trong RAM và phát bằng trình âm thanh native.
3. Muốn nghe từ một video hoặc bài ảnh cụ thể, dán link vào ô dưới cùng rồi bấm **Phát link**. Khi danh sách đang phát, app chuyển sang mục kế tiếp nếu sound hiện tại phát hết.

Trang [Trending TikTok Music trên Discover](https://www.tiktok.com/discover/trending-tiktok-music) hiện không trả bảng sound có thứ hạng trong HTML công khai. App dùng nguồn công khai thay thế, xếp theo tổng số video dùng sound. Nguồn này hiện trả 50 mục và không có bảng riêng cho Việt Nam.

**Làm mới** cập nhật bảng ngay trong app. Nếu mạng lỗi, app vẫn giữ danh sách đã tải. Thanh điều khiển có **Bài trước**, **Bài sau**, **Thử lại** và dòng trạng thái kèm tên bài.

## Khi sound không có audio trên trang công khai

Nếu TikTok không trả audio cho trang sound, app có thể gọi [TokConnect API](https://tokconnect.com/docs/api/sounds-hashtags-places/) để tìm một video dùng đúng sound. Tích hợp này cần API key riêng của bạn và có thể dùng credit mỗi lần tra cứu. Cài đặt trong biến môi trường `TOKCONNECT_API_KEY` trước khi mở app. Chỉ ID sound được gửi cho dịch vụ đó. Ô dán link bài đăng vẫn hoạt động độc lập.

PowerShell, khi đã có bản Windows trong thư mục `dist`:

```powershell
$env:TOKCONNECT_API_KEY = Read-Host "TokConnect API key" -MaskInput
.\dist\trend-wave-windows-x64.exe
```

## Mã nguồn

- **Windows** dùng Win32 và GDI, **macOS** dùng AppKit.
- Giao diện tối, có vùng danh sách, điều khiển phát và ô link riêng. Âm thanh phát qua Rodio/CPAL.
- Cần Rust stable và bộ công cụ MSVC/Windows SDK, hoặc Xcode command-line tools trên macOS.

```sh
cargo test --locked
cargo run --locked
```

[English](README.md) · [Ghi chú nguồn](docs/sources.md) · [Đóng gói và phát hành](docs/RELEASING.md) · [Changelog](CHANGELOG.md)
