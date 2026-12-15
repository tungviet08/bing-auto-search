"""Microsoft Rewards Daily Set & More Activities automation."""

from __future__ import annotations

import random
import re
import subprocess
import sys
import time
from pathlib import Path
from typing import Any
from urllib.parse import quote_plus

from playwright.sync_api import BrowserContext, Page, TimeoutError as PlaywrightTimeoutError

REWARDS_PAGES = [
    ("Daily Set (Dashboard)", "https://rewards.bing.com/dashboard"),
    ("Nhiệm vụ thêm (Earn)", "https://rewards.bing.com/earn"),
]
REWARDS_URL = "https://rewards.bing.com/dashboard"


def is_login_page(url: str) -> bool:
    """Return True if the URL is a Microsoft sign-in page."""
    lowered = url.lower()
    return any(host in lowered for host in ("login.live.com", "login.microsoftonline.com"))


def ensure_logged_in(page: Page) -> None:
    """Ensure the user is signed into rewards.bing.com, pausing for manual login if needed."""
    page.goto(REWARDS_URL, wait_until="domcontentloaded", timeout=30000)
    time.sleep(2.0)

    if is_login_page(page.url):
        if sys.stdin is not None and hasattr(sys.stdin, "isatty") and sys.stdin.isatty():
            input(
                "\nChưa đăng nhập Microsoft Rewards. "
                "Hãy đăng nhập trên cửa sổ Edge vừa mở, đợi trang Rewards hiện ra rồi nhấn Enter ở đây..."
            )
        else:
            # GUI / pythonw mode: wait until user completes login in the browser window
            while not page.is_closed() and is_login_page(page.url):
                time.sleep(0.5)
            time.sleep(2.0)
        if not page.is_closed() and is_login_page(page.url):
            page.goto(REWARDS_URL, wait_until="domcontentloaded", timeout=30000)
            time.sleep(2.0)


def collect_incomplete_tasks(page: Page) -> list[dict[str, Any]]:
    """Inspect modern Rewards dashboard/earn DOM to find incomplete task links."""
    tasks: list[dict[str, Any]] = page.evaluate(
        """() => {
            const results = [];
            const seen = new Set();

            // Modern Rewards UI: <a> cards with "+10", "+15", etc. in text
            for (const link of document.querySelectorAll('a[href]')) {
                const href = link.getAttribute('href') || '';
                const text = (link.innerText || '').trim().replace(/\\s+/g, ' ');
                if (!text || !href) continue;
                if (href.includes('/redeem') || href.includes('apps/wallpaper') || href.includes('autodownload=')) continue;
                if (/\\b(Completed|Đã hoàn thành)\\b/i.test(text)) continue;

                const hasPoints = /\\+\\d+\\b/.test(text);
                const hasAddIcon = Boolean(link.querySelector('.mee-icon-AddMedium'));
                if (!hasPoints && !hasAddIcon) continue;

                const key = href.split('?')[0] + '|' + text;
                if (seen.has(key)) continue;
                seen.add(key);

                const idx = results.length;
                link.setAttribute('data-auto-task-idx', String(idx));
                results.push({ idx, title: text, href });
            }
            return results;
        }"""
    )
    return tasks


def handle_poll(page: Page) -> bool:
    """Complete a Bing Daily Poll if present on the page."""
    for selector in ("#btoption0", "#btoption1", ".bt_poll .b_cards", "input[id^='btoption']"):
        try:
            opt = page.locator(selector).first
            if opt.is_visible(timeout=1500):
                opt.click(timeout=3000)
                time.sleep(random.uniform(2.0, 3.5))
                return True
        except Exception:
            continue
    return False


def handle_quiz(page: Page) -> bool:
    """Attempt to complete a Bing Rewards quiz if quiz controls are present."""
    started = False
    try:
        start_btn = page.locator("#rqStartQuiz, input[value='Start playing'], button:has-text('Start playing')").first
        if start_btn.is_visible(timeout=1500):
            start_btn.click(timeout=3000)
            started = True
            time.sleep(random.uniform(1.5, 2.5))
    except Exception:
        pass

    # Check if any quiz option exists
    option_selectors = (
        "#rqAnswerOption0",
        "div[id^='rqAnswerOption']",
        ".wk_OptionClickClass",
        ".btOptionCard",
    )
    has_quiz = started
    if not has_quiz:
        for sel in option_selectors:
            try:
                if page.locator(sel).first.is_visible(timeout=1200):
                    has_quiz = True
                    break
            except Exception:
                continue

    if not has_quiz:
        return False

    for _ in range(18):
        try:
            if page.locator("#quizCompleteContainer, .rqComplete").first.is_visible(timeout=600):
                break
        except Exception:
            pass

        clicked = False
        for sel in ("div[id^='rqAnswerOption']:not(.rqDisabled)", ".wk_OptionClickClass", ".btOptionCard"):
            try:
                options = page.locator(sel)
                count = options.count()
                if count > 0:
                    choice = options.nth(random.randint(0, count - 1))
                    if choice.is_visible(timeout=800):
                        choice.click(timeout=3000)
                        clicked = True
                        break
            except Exception:
                continue

        if not clicked:
            break
        time.sleep(random.uniform(1.8, 3.0))

    return True


def complete_opened_tab(tab: Page) -> None:
    """Handle the opened task tab (poll, quiz, or simple visit/explore)."""
    try:
        tab.wait_for_load_state("domcontentloaded", timeout=20000)
    except PlaywrightTimeoutError:
        pass

    time.sleep(random.uniform(2.0, 3.5))

    if handle_poll(tab):
        return
    if handle_quiz(tab):
        return

    # Simple visit / explore / search promo task
    try:
        tab.mouse.wheel(0, random.randint(200, 500))
    except Exception:
        pass
    time.sleep(random.uniform(3.5, 5.5))


def run_tasks_on_current_page(context: BrowserContext, page: Page, section_name: str) -> int:
    """Detect and run all incomplete tasks on the currently loaded Rewards page."""
    try:
        page.wait_for_selector("a[href]", timeout=15000)
    except PlaywrightTimeoutError:
        print(f"Không tải được nội dung ở mục {section_name}.")
        return 0

    time.sleep(3.0)
    tasks = collect_incomplete_tasks(page)
    if not tasks:
        print(f"[{section_name}] Không còn nhiệm vụ nào chưa làm.")
        return 0

    print(f"\n[{section_name}] Tìm thấy {len(tasks)} nhiệm vụ chưa làm:")
    for t in tasks:
        print(f"  - {t['title']}")

    completed_count = 0
    for item in tasks:
        idx = item["idx"]
        title = item["title"]
        print(f"\n-> Đang làm: {title}")

        click_target = page.locator(f"a[data-auto-task-idx='{idx}']").first

        try:
            click_target.scroll_into_view_if_needed(timeout=5000)
            with context.expect_page(timeout=8000) as new_page_info:
                click_target.click(timeout=5000)
            tab = new_page_info.value
            try:
                complete_opened_tab(tab)
            finally:
                if not tab.is_closed():
                    tab.close()
            completed_count += 1
            print(f"   [OK] Đã xử lý xong: {title}")
        except PlaywrightTimeoutError:
            # Some cards navigate in the same tab instead of opening a new tab
            time.sleep(random.uniform(3.5, 5.0))
            if "rewards.bing.com" not in page.url:
                complete_opened_tab(page)
                page.go_back(wait_until="domcontentloaded", timeout=30000)
                time.sleep(2.5)
                collect_incomplete_tasks(page)
            completed_count += 1
            print(f"   [OK] Đã xử lý xong: {title}")
        except Exception as exc:
            print(f"   [Bỏ qua] Không xử lý được '{title}': {exc}")

        time.sleep(random.uniform(2.0, 4.0))

    return completed_count


def needs_visual_search(page: Page) -> bool:
    """Return True if Visual Search Activity shows 0/1 on the current Rewards page."""
    return bool(
        page.evaluate(
            """() => {
                for (const el of document.querySelectorAll('button, a, div')) {
                    const txt = (el.innerText || '').trim().replace(/\\s+/g, ' ');
                    if (/visual search/i.test(txt) && /0\\/1\\b/.test(txt)) {
                        return true;
                    }
                }
                return false;
            }"""
        )
    )


def find_local_image() -> Path | None:
    """Find a real local image file on the user's PC for Visual Search upload."""
    candidates = [
        Path.home() / "Pictures",
        Path.home() / "Downloads",
        Path.home() / "Desktop",
        Path(r"C:\Windows\Web\Wallpaper\Windows"),
    ]
    for folder in candidates:
        if not folder.exists():
            continue
        for ext in ("*.jpg", "*.jpeg", "*.png"):
            found = next(folder.glob(ext), None)
            if found and found.stat().st_size > 10000:
                return found
    return None


def perform_visual_search(context: BrowserContext, page: Page | None = None) -> bool:
    """Attempt Bing Visual Search by clicking the camera icon and uploading a local image."""
    print("\n[Visual Search] Phát hiện nhiệm vụ Visual Search (0/1), đang thử tải ảnh lên...")
    img_path = find_local_image()
    if img_path is None:
        print("   [Bỏ qua] Không tìm thấy file ảnh phù hợp trên máy.")
        return False

    tab = context.new_page()
    kblob_failed = False

    def on_response(resp) -> None:
        nonlocal kblob_failed
        if "images/kblob" in resp.url and resp.status >= 400:
            kblob_failed = True

    tab.on("response", on_response)
    try:
        tab.goto(
            "https://www.bing.com/images?features=vsstreak,vstooltip&form=ML2XES",
            wait_until="load",
            timeout=30000,
        )
        tab.wait_for_timeout(2000)

        tab.locator("#sb_sbi").first.click(timeout=5000)
        tab.wait_for_timeout(1200)

        with tab.expect_file_chooser(timeout=5000) as fc_info:
            tab.locator("#sb_brtext").first.click(timeout=5000)
        fc_info.value.set_files(str(img_path))
        tab.wait_for_timeout(5000)

        if kblob_failed or "iss=sbi" not in tab.url:
            print(
                "   [Lưu ý] Bing trả về lỗi 400 khi upload ảnh từ trình duyệt tự động. "
                "Bạn tự bấm tải ảnh trên cửa sổ Edge thường cho mục Visual Search nhé."
            )
            return False

        print("   [OK] Đã thực hiện xong Visual Search!")
        return True
    except Exception as exc:
        print(f"   [Bỏ qua] Lỗi khi thực hiện Visual Search: {exc}")
        return False
    finally:
        if not tab.is_closed():
            tab.close()


def launch_rewards_windows_app() -> bool:
    """Launch the installed Microsoft Rewards Windows app if available."""
    app_id = "Microsoft.24183918CCDA_8wekyb3d8bbwe!MicrosoftRewards"
    try:
        subprocess.Popen(["explorer.exe", f"shell:AppsFolder\\{app_id}"])
        return True
    except Exception:
        return False


def collect_incomplete_quests(page: Page) -> list[dict[str, Any]]:
    """Find incomplete Quests (e.g. '2/8 tasks') on rewards.bing.com/earn."""
    quests: list[dict[str, Any]] = page.evaluate(
        """() => {
            const results = [];
            const seen = new Set();
            for (const link of document.querySelectorAll('a[href*="/earn/quest/"]')) {
                const href = link.getAttribute('href') || '';
                const text = (link.innerText || '').trim().replace(/\\s+/g, ' ');
                const match = text.match(/(\\d+)\\s*\\/\\s*(\\d+)\\s*tasks/i);
                if (!match) continue;
                const done = parseInt(match[1], 10);
                const total = parseInt(match[2], 10);
                if (done >= total) continue;
                if (seen.has(href)) continue;
                seen.add(href);
                results.push({ title: text, href, done, total });
            }
            return results;
        }"""
    )
    return quests


def run_quests_section(context: BrowserContext, page: Page) -> int:
    """Check incomplete Quests on /earn and run any clickable web sub-tasks inside them."""
    quests = collect_incomplete_quests(page)
    if not quests:
        print("[Quests] Tất cả Quests đều đã hoàn thành.")
        return 0

    print(f"\n[Quests] Tìm thấy {len(quests)} Quest chưa xong:")
    for q in quests:
        print(f"  - {q['title']}")

    completed_subtasks = 0
    for q in quests:
        quest_url = q["href"] if q["href"].startswith("http") else f"https://rewards.bing.com{q['href']}"
        print(f"\n-> Kiểm tra Quest: {q['title']}")
        page.goto(quest_url, wait_until="domcontentloaded", timeout=30000)
        time.sleep(2.5)
        done_here = run_tasks_on_current_page(context, page, f"Quest ({q['done']}/{q['total']})")
        if done_here == 0:
            if "rewards app" in q["title"].lower() and launch_rewards_windows_app():
                print(
                    f"   [App] Đã mở sẵn app Microsoft Rewards trên Windows cho Quest ({q['done']}/{q['total']} tasks). "
                    "Bạn click nhận/check-in trực tiếp trên app nhé!"
                )
            else:
                print(
                    f"   [Lưu ý] Quest này ({q['done']}/{q['total']} tasks) không có thẻ web để click tự động "
                    "(thường yêu cầu mở app Microsoft Rewards / chờ qua ngày mới)."
                )
        completed_subtasks += done_here

    return completed_subtasks


def run_rewards_tasks(context: BrowserContext, page: Page) -> int:
    """Check and run incomplete Microsoft Rewards tasks on Dashboard, Visual Search, and Earn/Quests."""
    ensure_logged_in(page)

    total_completed = 0
    visual_search_needed = False

    for idx, (section_name, url) in enumerate(REWARDS_PAGES):
        if idx > 0 or page.url.rstrip("/") != url.rstrip("/"):
            page.goto(url, wait_until="domcontentloaded", timeout=30000)
            time.sleep(2.5)
        if needs_visual_search(page):
            visual_search_needed = True
        total_completed += run_tasks_on_current_page(context, page, section_name)
        if url.endswith("/earn"):
            total_completed += run_quests_section(context, page)

    if visual_search_needed:
        page.goto("https://rewards.bing.com/earn", wait_until="domcontentloaded", timeout=30000)
        time.sleep(2.0)
        if perform_visual_search(context, page):
            total_completed += 1

    if total_completed == 0:
        print("\nTất cả nhiệm vụ Daily Set / nhiệm vụ nhỏ trên Rewards đều đã hoàn thành!")
    else:
        print(f"\nTổng cộng đã xử lý xong {total_completed} nhiệm vụ!")
    return total_completed
