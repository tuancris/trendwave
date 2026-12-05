# Trend Wave

Trình nghe âm thanh TikTok viết bằng Rust cho macOS và Windows. Dán link bài đăng công khai, nghe thử và gom các bài muốn giữ vào album để nghe ngoại tuyến.

[Tải bản mới nhất](https://github.com/tuancris/trendwave/releases/latest) · [English](README.md) · [Nhật ký thay đổi](CHANGELOG.md)

## Cài đặt

| Nền tảng | Tệp tải |
| --- | --- |
| macOS · Apple Silicon và Intel | `trend-wave-macos-universal.dmg` |
| Windows 11 · bộ cài x64 | `trend-wave-windows-x64-setup.exe` |
| Windows 11 · bản portable x64 | `trend-wave-windows-x64.exe` |

Trên macOS, mở DMG rồi kéo **Trend Wave** vào **Ứng dụng**. Bản phát hành được ký ad-hoc. Trên Windows, chọn ngôn ngữ trong bộ cài hoặc mở EXE portable. Có thể đổi lại bằng nút **Ngôn ngữ**.

Nút **Cập nhật** kiểm tra các bản đã phát hành trên GitHub. Bản build local còn có thể báo cập nhật trực tiếp trên máy phát triển macOS.

## Nghe và lưu nhạc

1. **Thêm link TikTok** để phát sound, nghe bản edit trong video hoặc thêm vào hàng đợi. Bài ảnh sử dụng soundtrack đính kèm nếu có.
2. **Thịnh hành** cho chọn Việt Nam hoặc Toàn cầu. Việt Nam dùng bảng Chartex bảy ngày và Toàn cầu dùng mẫu video công khai của vidIQ. Nếu Chartex ghép được tên bài, app hiện tên và nghệ sĩ cạnh thông tin sound. Audio phát vẫn là sound TikTok.
3. **Nhập album** nhận tối đa 25 link. App kiểm tra nguồn phát, cho đổi tên hoặc bỏ bài trước khi lưu. Bài đã lưu có thể phát ngoại tuyến.

Trình phát có âm lượng riêng, tắt tiếng, tua khi nguồn có thời lượng, hàng đợi, hẹn giờ và tùy chọn tạm dừng khi thu nhỏ. [FFmpeg](https://ffmpeg.org/download.html) dùng cho chuyển mã MP3 hoặc tách M4A. Có thể đặt trên PATH hoặc trỏ biến `TREND_WAVE_FFMPEG` tới tệp thực thi.

## Đo RAM và mã nguồn

| Ứng dụng | RAM vật lý trung vị |
| --- | ---: |
| Trend Wave 0.2.11 | 30,2 MiB |
| Google Chrome 158, một tab phát và các tiến trình con | 260,8 MiB |

Hai ứng dụng phát cùng một tệp AAC trên macOS 15.8.3. Xem [số liệu đầy đủ và cách đo](docs/memory.md). Giao diện dùng AppKit hoặc Win32/GDI. Audio tải qua mạng được ghi vào tệp tạm có giới hạn rồi đọc từ đĩa. Xem [nguồn dữ liệu](docs/sources.md) và [cách đóng gói](docs/RELEASING.md).

```sh
cargo test --locked
cargo run --locked
```
