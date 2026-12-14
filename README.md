# Bing Auto Search

Tool Python dùng **Playwright** để mở trình duyệt thật (Microsoft Edge hoặc Google Chrome), tự động gõ từng ký tự và tìm kiếm các từ khóa ngẫu nhiên trên Bing.

## Tính năng
- Mở trình duyệt thật (`msedge` hoặc `chrome`), gõ phím tự nhiên và nhấn Enter.
- Tùy chọn số lần tìm kiếm mỗi lượt chạy (nhập trực tiếp khi chạy hoặc truyền qua `--count`).
- Tự động sinh từ khóa ngẫu nhiên (hỗ trợ tiếng Việt + tiếng Anh) và tránh trùng lặp trong cùng 1 lần chạy.
- Hỗ trợ file từ khóa riêng (`--keywords-file`) và lưu profile đăng nhập (`--profile-dir`).

## Cách sử dụng

### Cách 1: Chạy nhanh bằng `run.bat`
Nhấn đúp vào `run.bat` (hoặc chạy trong terminal), sau đó nhập số lần muốn search rồi nhấn Enter.

### Cách 2: Chạy qua dòng lệnh (CLI)
```powershell
# Search 15 lần bằng Microsoft Edge (mặc định)
.\.venv\Scripts\python.exe bing_search.py --count 15

# Search 10 lần bằng Google Chrome, nghỉ 4-8 giây giữa mỗi lần
.\.venv\Scripts\python.exe bing_search.py -n 10 --browser chrome --min-delay 4 --max-delay 8

# Search 10 lần giả lập điện thoại (Mobile Edge Android)
.\.venv\Scripts\python.exe bing_search.py --device mobile -n 10

# Chạy cả PC lẫn Mobile trong một lần
.\.venv\Scripts\python.exe bing_search.py --device both -n 20

# Giữ đăng nhập Microsoft/cookie bằng profile riêng
.\.venv\Scripts\python.exe bing_search.py -n 10 --profile-dir .\browser_profile
```
