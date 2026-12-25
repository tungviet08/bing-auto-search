<p align="center">
  <img src="assets/icon.png" alt="Bing Auto Search Logo" width="112" />
</p>

<h1 align="center">Bing Auto Search</h1>

<p align="center">
  Công cụ tự động tìm kiếm &amp; theo dõi điểm Microsoft Rewards gọn nhẹ, giao diện Liquid Glass hiện đại.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Platform-Windows-0ea5e9?style=flat-square" alt="Windows" />
  <img src="https://img.shields.io/badge/Built%20with-Rust-10b981?style=flat-square" alt="Rust" />
  <img src="https://img.shields.io/badge/Size-~2%20MB-6366f1?style=flat-square" alt="Size" />
  <img src="https://img.shields.io/badge/UI-Liquid%20Glass-06b6d4?style=flat-square" alt="Liquid Glass UI" />
</p>

---

## Tính năng nổi bật

- **Tìm kiếm tự động PC &amp; Mobile:** Điều khiển trình duyệt Microsoft Edge thật qua CDP, gõ phím tự nhiên, bật/tắt riêng từng chế độ và hỗ trợ nhấn giữ nút `−` / `+` để chỉnh nhanh số lượt.
- **Full Task Microsoft Rewards:** Tự động kiểm tra và xử lý Daily Set, Earn, Quests và **Visual Search Streak** (tự tải ảnh mẫu lên Bing Visual Search).
- **Từ khóa xu hướng theo ngày:** Tự động lấy chủ đề mới từ Google Trends (`VN` + `US`) và Bing Autosuggest, lưu lịch sử `used_keywords.txt` để tránh lặp lại giữa các ngày. Hỗ trợ danh sách từ khóa riêng (`keywords.txt`).
- **Thống kê &amp; biểu đồ 7 ngày:** Ghi nhận số xu kiếm được mỗi ngày, điểm trung bình, tự đồng bộ sau mỗi pha chạy / khi bấm dừng.
- **Cài đặt, Hẹn giờ &amp; Hướng dẫn:** Tùy chỉnh tốc độ (`Nhanh` / `Chuẩn` / `An toàn`), hẹn giờ chạy nền hằng ngày (kèm nhập giờ tùy chỉnh), khởi động cùng Windows, thông báo khi hoàn tất, mục **Hướng dẫn** ngay trong ứng dụng và tự động lưu toàn bộ cấu hình vào `settings.json`.
- **Giao diện Liquid Glass Light/Dark:** Tích hợp bộ chọn **Notch**, chuyển tab mượt, chấm trạng thái 3 màu (Xanh lá / Vàng nhấp nháy / Đỏ), ước tính thời gian còn lại (ETA) và tối ưu nhẹ GPU khi ẩn cửa sổ.
- **Tự động cập nhật:** Kiểm tra và cập nhật phiên bản mới trực tiếp từ GitHub Releases.

## Cách sử dụng

1. Tải file `BingAutoSearch.exe` mới nhất ở mục [**Releases**](https://github.com/tungviet08/bing-auto-search/releases/latest).
2. Mở file `BingAutoSearch.exe` (không cần cài Python hay thư viện phụ thuộc).
3. Bấm nút **Tài khoản** ở góc trên để đăng nhập Microsoft một lần.
4. Chọn chế độ **Search** hoặc **Full Task** rồi bấm **Start**.

> Dữ liệu đăng nhập (`browser_profile/`), cài đặt (`settings.json`) và lịch sử điểm (`points_history.json`) đều được lưu cục bộ ngay cạnh file `.exe`.

## Tự build từ mã nguồn

Yêu cầu: **Rust** (MSVC toolchain) trên Windows.

```powershell
# Cách nhanh: chạy file batch
.\build_exe.bat

# Hoặc build thủ công bằng Cargo
cargo build --release
```

File thực thi sau khi build nằm tại `target\release\BingAutoSearch.exe` (và tự copy sang `dist\BingAutoSearch.exe` nếu chạy `build_exe.bat`).

---

<p align="center">
  Made by <a href="https://github.com/tungviet08">tungviet08</a>
</p>
