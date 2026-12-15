"""Bing Auto Search - Tự động mở trình duyệt thật và tìm kiếm ngẫu nhiên trên Bing."""

from __future__ import annotations

import argparse
import random
import sys
import threading
import time
from pathlib import Path
from typing import Callable

from playwright.sync_api import BrowserContext, Page, TimeoutError as PlaywrightTimeoutError, sync_playwright

from keywords import generate_random_query, load_custom_keywords
from rewards_tasks import run_rewards_tasks
from updater import check_and_prompt_update
from version import APP_VERSION

BING_URL = "https://www.bing.com"
SEARCH_BOX_SELECTOR = '#sb_form_q, textarea[name="q"], input[name="q"]'
APP_DIR = Path(sys.executable).resolve().parent if getattr(sys, "frozen", False) else Path(__file__).resolve().parent
DEFAULT_PROFILE_DIR = APP_DIR / "browser_profile"
MOBILE_USER_AGENT = (
    "Mozilla/5.0 (Linux; Android 14; Pixel 8) "
    "AppleWebKit/537.36 (KHTML, like Gecko) "
    "Chrome/131.0.0.0 Mobile Safari/537.36 EdgA/131.0.2903.86"
)


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Tự động mở trình duyệt thật để gõ và tìm kiếm ngẫu nhiên trên Bing."
    )
    parser.add_argument(
        "-n",
        "--count",
        type=int,
        default=None,
        help="Số lần tìm kiếm trong 1 lần chạy (nếu bỏ trống sẽ hỏi khi chạy).",
    )
    parser.add_argument(
        "--browser",
        choices=["msedge", "chrome"],
        default="msedge",
        help="Trình duyệt sử dụng (mặc định: msedge).",
    )
    parser.add_argument(
        "--device",
        choices=["pc", "mobile", "both"],
        default=None,
        help="Chế độ thiết bị: pc, mobile (giả lập điện thoại), hoặc both (chạy cả 2).",
    )
    parser.add_argument(
        "--mobile",
        action="store_true",
        help="Phím tắt tương đương --device mobile.",
    )
    parser.add_argument(
        "--min-delay",
        type=float,
        default=4.0,
        help="Thời gian nghỉ tối thiểu giữa các lần search (giây, mặc định: 4.0).",
    )
    parser.add_argument(
        "--max-delay",
        type=float,
        default=8.0,
        help="Thời gian nghỉ tối đa giữa các lần search (giây, mặc định: 8.0).",
    )
    parser.add_argument(
        "--profile-dir",
        type=Path,
        default=DEFAULT_PROFILE_DIR,
        help=f"Thư mục lưu profile trình duyệt để giữ đăng nhập (mặc định: {DEFAULT_PROFILE_DIR.name}).",
    )
    parser.add_argument(
        "--fresh",
        action="store_true",
        help="Mở trình duyệt trắng tạm thời, không lưu cookie/đăng nhập.",
    )
    parser.add_argument(
        "--login",
        action="store_true",
        help="Mở Bing và dừng lại để bạn đăng nhập tài khoản trước khi bắt đầu search.",
    )
    parser.add_argument(
        "--tasks",
        action="store_true",
        help="Tự kiểm tra và làm nhiệm vụ Daily Set / nhiệm vụ nhỏ trên rewards.bing.com.",
    )
    parser.add_argument(
        "--full",
        action="store_true",
        help="Chạy Full Task: Search PC (mặc định 33) + Mobile (mặc định 23) + Nhiệm vụ hàng ngày.",
    )
    parser.add_argument(
        "--keywords-file",
        type=Path,
        default=None,
        help="File .txt chứa danh sách từ khóa tùy chỉnh (mỗi dòng 1 từ khóa).",
    )
    parser.add_argument(
        "--headless",
        action="store_true",
        help="Chạy ẩn trình duyệt (mặc định sẽ mở trình duyệt thật).",
    )
    parser.add_argument(
        "--no-update",
        action="store_true",
        help="Bỏ qua kiểm tra cập nhật tự động từ GitHub.",
    )
    parser.add_argument(
        "--cli",
        action="store_true",
        help="Chạy giao diện dòng lệnh (CLI) thay vì mở giao diện UI.",
    )
    return parser.parse_args()


def prompt_search_count(prompt_text: str = "Nhập số lần muốn search", default: int = 10) -> int:
    """Prompt the user for how many searches to perform."""
    while True:
        raw = input(f"{prompt_text} (nhấn Enter để chọn mặc định {default}): ").strip()
        if not raw:
            return default
        try:
            value = int(raw)
            if value > 0:
                return value
            print("Vui lòng nhập số nguyên lớn hơn 0.")
        except ValueError:
            print("Giá trị không hợp lệ, vui lòng nhập một số nguyên (ví dụ: 10).")


def prompt_device_mode() -> str:
    """Prompt the user to choose PC, Mobile, Both, Login, Rewards Tasks, or Full Task."""
    print("Chọn chế độ:")
    print("  1. Search PC (mặc định: 33 lượt)")
    print("  2. Search Mobile / PE (giả lập điện thoại, mặc định: 23 lượt)")
    print("  3. Search cả hai (PC: 33, Mobile: 23)")
    print("  4. Đăng nhập / Kiểm tra tài khoản Microsoft")
    print("  5. Tự làm nhiệm vụ hàng ngày (Daily Set & nhiệm vụ nhỏ)")
    print("  6. Làm Full Task (Search PC + Mobile + Nhiệm vụ hàng ngày)")
    while True:
        raw = input("Nhập lựa chọn [1/2/3/4/5/6] (Enter = 1): ").strip()
        if not raw or raw == "1":
            return "pc"
        if raw == "2":
            return "mobile"
        if raw == "3":
            return "both"
        if raw == "4":
            return "login"
        if raw == "5":
            return "tasks"
        if raw == "6":
            return "full"
        print("Lựa chọn không hợp lệ, vui lòng nhập từ 1 đến 6.")


def dismiss_popups(page: Page) -> None:
    """Best-effort dismissal of Bing cookie/consent banners if present."""
    for selector in ('#bnp_btn_accept', 'button:has-text("Accept")', 'button:has-text("Chấp nhận")'):
        try:
            btn = page.locator(selector).first
            if btn.is_visible(timeout=800):
                btn.click(timeout=1500)
                return
        except Exception:
            continue


def perform_search(page: Page, query: str) -> None:
    """Focus Bing search box, type query like a human, and press Enter."""
    try:
        page.evaluate("window.scrollTo(0, 0)")
    except Exception:
        pass
    search_box = page.locator(SEARCH_BOX_SELECTOR).first
    search_box.wait_for(state="visible", timeout=15000)
    search_box.click()

    # Clear existing text if searching from a results page
    page.keyboard.press("Control+A")
    page.keyboard.press("Backspace")

    # Type character by character with human-like delay
    for ch in query:
        page.keyboard.type(ch, delay=random.randint(35, 95))

    time.sleep(random.uniform(0.2, 0.5))
    try:
        with page.expect_navigation(wait_until="domcontentloaded", timeout=15000):
            page.keyboard.press("Enter")
    except PlaywrightTimeoutError:
        pass

    try:
        page.locator("#b_results").first.wait_for(state="visible", timeout=10000)
    except PlaywrightTimeoutError:
        # Continue even if results container selector differs or loads slowly
        pass

    # Slight natural scroll on results page
    try:
        time.sleep(random.uniform(0.8, 1.5))
        page.mouse.wheel(0, random.randint(250, 600))
    except Exception:
        pass


def open_context(
    playwright, browser_channel: str, headless: bool, profile_dir: Path | None, mobile: bool = False
) -> tuple[BrowserContext, object | None]:
    """Open either a persistent browser context or a fresh browser context."""
    launch_args = [] if mobile else ["--start-maximized"]
    context_kwargs: dict = (
        {
            "viewport": {"width": 412, "height": 915},
            "device_scale_factor": 2.625,
            "is_mobile": True,
            "has_touch": True,
            "user_agent": MOBILE_USER_AGENT,
        }
        if mobile
        else {"no_viewport": True}
    )

    if profile_dir is not None:
        profile_dir.mkdir(parents=True, exist_ok=True)
        context = playwright.chromium.launch_persistent_context(
            user_data_dir=str(profile_dir),
            channel=browser_channel,
            headless=headless,
            args=launch_args,
            **context_kwargs,
        )
        return context, None

    browser = playwright.chromium.launch(
        channel=browser_channel,
        headless=headless,
        args=launch_args,
    )
    context = browser.new_context(**context_kwargs)
    return context, browser


def apply_mobile_cdp_emulation(context: BrowserContext, page: Page) -> None:
    """Override User-Agent Client Hints (Sec-CH-UA-Mobile/Platform) via CDP so Bing recognizes Android mobile."""
    try:
        cdp = context.new_cdp_session(page)
        cdp.send(
            "Emulation.setUserAgentOverride",
            {
                "userAgent": MOBILE_USER_AGENT,
                "platform": "Linux armv8l",
                "userAgentMetadata": {
                    "brands": [
                        {"brand": "Not_A Brand", "version": "8"},
                        {"brand": "Chromium", "version": "131"},
                        {"brand": "Microsoft Edge", "version": "131"},
                    ],
                    "fullVersionList": [
                        {"brand": "Not_A Brand", "version": "8.0.0.0"},
                        {"brand": "Chromium", "version": "131.0.6778.108"},
                        {"brand": "Microsoft Edge", "version": "131.0.2903.86"},
                    ],
                    "platform": "Android",
                    "platformVersion": "14.0.0",
                    "architecture": "",
                    "model": "Pixel 8",
                    "mobile": True,
                    "bitness": "",
                    "wow64": False,
                },
            },
        )
    except Exception:
        pass


def run_search_session(
    playwright,
    *,
    browser_channel: str,
    headless: bool,
    profile_dir: Path | None,
    mobile: bool,
    count: int,
    min_delay: float,
    max_delay: float,
    custom_keywords: list[str],
    used_queries: set[str],
    wait_for_login: bool = False,
    stop_event: threading.Event | None = None,
    on_step: Callable[[int, int, str], None] | None = None,
) -> None:
    """Run one Bing search session in either PC or Mobile mode."""
    mode_label = "Mobile (giả lập điện thoại)" if mobile else "PC"
    if count > 0:
        print(f"\nBắt đầu tìm kiếm {count} lần trên Bing [{mode_label}] bằng {browser_channel}...")

    context, browser = open_context(
        playwright,
        browser_channel=browser_channel,
        headless=headless,
        profile_dir=profile_dir,
        mobile=mobile,
    )
    try:
        page = context.pages[0] if context.pages else context.new_page()
        if mobile:
            apply_mobile_cdp_emulation(context, page)
        page.goto(BING_URL, wait_until="domcontentloaded", timeout=30000)
        dismiss_popups(page)

        if wait_for_login:
            input("\nHãy đăng nhập tài khoản Microsoft trên cửa sổ trình duyệt vừa mở, rồi nhấn Enter ở đây để tiếp tục...")

        for idx in range(1, count + 1):
            if stop_event is not None and stop_event.is_set():
                break
            query = generate_random_query(custom_keywords=custom_keywords, used=used_queries)
            print(f"[{mode_label} {idx}/{count}] Đang tìm kiếm: {query}")
            try:
                perform_search(page, query)
            except Exception as exc:
                print(f"  -> Lỗi ở lượt {idx} ({exc}), thử tải lại trang Bing...")
                page.goto(BING_URL, wait_until="domcontentloaded", timeout=30000)
                perform_search(page, query)

            if on_step is not None:
                on_step(idx, count, query)

            if idx < count:
                delay = random.uniform(min_delay, max_delay)
                print(f"  -> Nghỉ {delay:.1f}s trước lượt tiếp theo...")
                if stop_event is not None:
                    stop_event.wait(delay)
                else:
                    time.sleep(delay)

        if count > 0:
            print(f"\nHoàn thành {count}/{count} lượt tìm kiếm [{mode_label}] trên Bing!")
        else:
            print("\nĐã lưu phiên đăng nhập vào profile!")
    finally:
        context.close()
        if browser is not None:
            browser.close()


def run_tasks_session(playwright, *, browser_channel: str, headless: bool, profile_dir: Path | None) -> None:
    """Open Edge and run Daily Set / Rewards tasks."""
    context, browser = open_context(
        playwright,
        browser_channel=browser_channel,
        headless=headless,
        profile_dir=profile_dir,
        mobile=False,
    )
    try:
        page = context.pages[0] if context.pages else context.new_page()
        run_rewards_tasks(context, page)
    finally:
        context.close()
        if browser is not None:
            browser.close()


def main() -> int:
    if sys.stdout is not None and sys.stdout.encoding and sys.stdout.encoding.lower() != "utf-8":
        try:
            sys.stdout.reconfigure(encoding="utf-8")
        except Exception:
            pass

    args = parse_args()
    profile_dir = None if args.fresh else args.profile_dir

    has_cli_action = any([args.cli, args.full, args.tasks, args.mobile, args.device is not None, args.login, args.count is not None])
    if not has_cli_action:
        from ui_app import launch_ui

        return launch_ui(
            browser_channel=args.browser,
            profile_dir=profile_dir,
            keywords_file=args.keywords_file,
        )

    print(f"=== Bing Auto Search v{APP_VERSION} ===")

    if not args.no_update and check_and_prompt_update():
        return 0

    if args.full:
        device_mode = "full"
    elif args.tasks:
        device_mode = "tasks"
    elif args.mobile:
        device_mode = "mobile"
    elif args.device is not None:
        device_mode = args.device
    elif args.login or args.count is not None:
        device_mode = "pc"
    else:
        device_mode = prompt_device_mode()

    login_only = (args.login and args.count is None) or device_mode == "login"
    tasks_only = device_mode == "tasks"
    run_tasks_after = device_mode == "full"

    if login_only or tasks_only:
        pc_count = 0
        mobile_count = 0
    elif device_mode in ("both", "full"):
        if args.count is not None:
            pc_count = args.count
            mobile_count = args.count
        elif args.full:
            pc_count = 33
            mobile_count = 23
        else:
            pc_count = prompt_search_count("Nhập số lần search PC", default=33)
            mobile_count = prompt_search_count("Nhập số lần search Mobile (PE)", default=23)
    else:
        default_count = 23 if device_mode == "mobile" else 33
        count = args.count if args.count is not None else prompt_search_count(default=default_count)
        if count <= 0:
            print("Số lần search phải lớn hơn 0.")
            return 1
        pc_count = count if device_mode == "pc" else 0
        mobile_count = count if device_mode == "mobile" else 0

    min_delay = max(0.5, min(args.min_delay, args.max_delay))
    max_delay = max(min_delay, args.max_delay)

    custom_keywords = load_custom_keywords(args.keywords_file) if args.keywords_file else []
    if args.keywords_file and not custom_keywords:
        print(f"Cảnh báo: Không tìm thấy từ khóa trong {args.keywords_file}, sẽ dùng từ khóa ngẫu nhiên mặc định.")

    used_queries: set[str] = set()

    with sync_playwright() as p:
        if tasks_only:
            run_tasks_session(
                p,
                browser_channel=args.browser,
                headless=args.headless,
                profile_dir=profile_dir,
            )
            if getattr(sys, "frozen", False) and args.count is None:
                input("\nNhấn Enter để thoát...")
            return 0

        if login_only:
            run_search_session(
                p,
                browser_channel=args.browser,
                headless=args.headless,
                profile_dir=profile_dir,
                mobile=False,
                count=0,
                min_delay=min_delay,
                max_delay=max_delay,
                custom_keywords=custom_keywords,
                used_queries=used_queries,
                wait_for_login=True,
            )
            return 0

        if pc_count > 0:
            run_search_session(
                p,
                browser_channel=args.browser,
                headless=args.headless,
                profile_dir=profile_dir,
                mobile=False,
                count=pc_count,
                min_delay=min_delay,
                max_delay=max_delay,
                custom_keywords=custom_keywords,
                used_queries=used_queries,
                wait_for_login=args.login,
            )

        if mobile_count > 0:
            run_search_session(
                p,
                browser_channel=args.browser,
                headless=args.headless,
                profile_dir=profile_dir,
                mobile=True,
                count=mobile_count,
                min_delay=min_delay,
                max_delay=max_delay,
                custom_keywords=custom_keywords,
                used_queries=used_queries,
                wait_for_login=(args.login and pc_count == 0),
            )

        if run_tasks_after:
            print("\n=== Chuyển sang bước làm nhiệm vụ hàng ngày (Daily Set / Earn / Quests) ===")
            run_tasks_session(
                p,
                browser_channel=args.browser,
                headless=args.headless,
                profile_dir=profile_dir,
            )

    if getattr(sys, "frozen", False) and args.count is None:
        input("\nNhấn Enter để thoát...")

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
