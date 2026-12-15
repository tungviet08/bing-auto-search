"""Minimalist local web UI server + Edge app-mode launcher for Bing Auto Search."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import threading
import time
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any

from playwright.sync_api import Page, sync_playwright

from keywords import load_custom_keywords
from rewards_tasks import REWARDS_URL, is_login_page, run_rewards_tasks
from telemetry import record_app_open_async
from updater import (
    apply_windows_exe_update,
    download_file,
    fetch_latest_release,
    find_exe_asset,
    parse_version,
)
from version import APP_VERSION, GITHUB_REPO


def get_resource_path(relative_path: str) -> Path:
    """Resolve resource path for both dev mode and PyInstaller bundle."""
    base = Path(getattr(sys, "_MEIPASS", Path(__file__).resolve().parent))
    return base / relative_path


def find_app_browser() -> str | None:
    """Find Edge or Chrome executable for launching the --app UI window."""
    candidates = [
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    ]
    for path in candidates:
        if os.path.exists(path):
            return path
    return None


class AppState:
    """Thread-safe shared state for the UI."""

    def __init__(self, *, browser_channel: str, profile_dir: Path | None, keywords_file: Path | None) -> None:
        self.lock = threading.Lock()
        self.browser_channel = browser_channel
        self.profile_dir = profile_dir
        self.keywords_file = keywords_file
        self.running = False
        self.phase = "Sẵn sàng"
        self.progress = 0.0
        self.logs: list[dict[str, Any]] = []
        self.log_seq = 0
        self.update_info: dict[str, str] | None = None
        self.account_name: str = self._load_cached_account_name()
        self.stop_event = threading.Event()
        self.worker: threading.Thread | None = None

    def _account_cache_path(self) -> Path | None:
        if self.profile_dir is None:
            return None
        return self.profile_dir / "account_name.txt"

    def _load_cached_account_name(self) -> str:
        path = self._account_cache_path()
        if path and path.exists():
            try:
                return path.read_text(encoding="utf-8").strip()
            except OSError:
                return ""
        return ""

    def set_account_name(self, name: str) -> None:
        cleaned = name.strip()
        if not cleaned:
            return
        with self.lock:
            self.account_name = cleaned
        path = self._account_cache_path()
        if path is not None:
            try:
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(cleaned, encoding="utf-8")
            except OSError:
                pass

    def log(self, message: str) -> None:
        with self.lock:
            self.log_seq += 1
            self.logs.append({"id": self.log_seq, "text": message})
            if len(self.logs) > 80:
                self.logs = self.logs[-80:]

    def clear_logs(self) -> None:
        with self.lock:
            self.log_seq += 1
            self.logs = []

    def set_status(self, *, phase: str | None = None, progress: float | None = None, running: bool | None = None) -> None:
        with self.lock:
            if phase is not None:
                self.phase = phase
            if progress is not None:
                self.progress = max(0.0, min(100.0, progress))
            if running is not None:
                self.running = running

    def snapshot(self) -> dict[str, Any]:
        with self.lock:
            return {
                "version": APP_VERSION,
                "running": self.running,
                "phase": self.phase,
                "progress": self.progress,
                "logs": list(self.logs),
                "log_seq": self.log_seq,
                "update": self.update_info,
                "account_name": self.account_name,
            }


def extract_account_name(page: Page) -> str:
    """Extract Microsoft account display name from rewards.bing.com profile button."""
    try:
        aria = page.evaluate(
            """() => {
                const btn = document.querySelector('button[aria-label*="View profile" i], button[aria-label*="points" i]');
                return btn ? (btn.getAttribute('aria-label') || '') : '';
            }"""
        )
        if aria and "." in aria:
            return aria.split(".", 1)[0].strip()
    except Exception:
        pass
    return ""


def check_update_background(state: AppState) -> None:
    """Non-blocking startup check for newer GitHub Releases."""
    repo = GITHUB_REPO.strip()
    if not repo:
        return
    release = fetch_latest_release(repo)
    if not release:
        return
    tag = str(release.get("tag_name") or "").strip()
    if not tag or parse_version(tag) <= parse_version(APP_VERSION):
        return
    asset = find_exe_asset(release)
    if not asset:
        return
    with state.lock:
        state.update_info = {"tag": tag, "name": asset[0], "url": asset[1]}


def run_worker(state: AppState, mode: str, pc_count: int, mobile_count: int) -> None:
    """Execute the selected Bing search / Rewards task workflow."""
    from bing_search import open_context, run_search_session

    state.stop_event.clear()
    custom_keywords = load_custom_keywords(state.keywords_file) if state.keywords_file else []
    used_queries: set[str] = set()

    total_steps = 0
    if mode in ("search", "full", "pc"):
        total_steps += max(0, pc_count)
    if mode in ("search", "full", "mobile"):
        total_steps += max(0, mobile_count)
    if mode in ("full", "tasks"):
        total_steps += 1
    completed_steps = 0

    if total_steps == 0:
        state.set_status(phase="Sẵn sàng", progress=0.0, running=False)
        state.log("Vui lòng nhập ít nhất 1 lượt Search PC hoặc Mobile.")
        return

    def advance(label: str, step_inc: int = 1) -> None:
        nonlocal completed_steps
        completed_steps += step_inc
        pct = (completed_steps / max(1, total_steps)) * 100.0
        state.set_status(phase=label, progress=pct)

    try:
        with sync_playwright() as p:
            if mode in ("search", "full", "pc") and pc_count > 0 and not state.stop_event.is_set():
                state.set_status(phase=f"Đang search PC (0/{pc_count})...")
                state.log(f"Bắt đầu Search PC ({pc_count} lượt)")
                run_search_session(
                    p,
                    browser_channel=state.browser_channel,
                    headless=False,
                    profile_dir=state.profile_dir,
                    mobile=False,
                    count=pc_count,
                    min_delay=4.0,
                    max_delay=8.0,
                    custom_keywords=custom_keywords,
                    used_queries=used_queries,
                    stop_event=state.stop_event,
                    on_step=lambda i, n, q: (
                        state.log(f"[PC {i}/{n}] {q}"),
                        advance(f"Search PC ({i}/{n})"),
                    ),
                )

            if mode in ("search", "full", "mobile") and mobile_count > 0 and not state.stop_event.is_set():
                state.set_status(phase=f"Đang search Mobile (0/{mobile_count})...")
                state.log(f"Bắt đầu Search Mobile ({mobile_count} lượt)")
                run_search_session(
                    p,
                    browser_channel=state.browser_channel,
                    headless=False,
                    profile_dir=state.profile_dir,
                    mobile=True,
                    count=mobile_count,
                    min_delay=4.0,
                    max_delay=8.0,
                    custom_keywords=custom_keywords,
                    used_queries=used_queries,
                    stop_event=state.stop_event,
                    on_step=lambda i, n, q: (
                        state.log(f"[Mobile {i}/{n}] {q}"),
                        advance(f"Search Mobile ({i}/{n})"),
                    ),
                )

            if mode in ("full", "tasks") and not state.stop_event.is_set():
                state.set_status(phase="Đang kiểm tra nhiệm vụ Rewards...")
                state.log("Mở Microsoft Rewards để kiểm tra Daily Set / Earn / Quests...")
                context, browser = open_context(
                    p,
                    browser_channel=state.browser_channel,
                    headless=False,
                    profile_dir=state.profile_dir,
                    mobile=False,
                )
                try:
                    page = context.pages[0] if context.pages else context.new_page()
                    done_count = run_rewards_tasks(context, page)
                    name = extract_account_name(page)
                    if name:
                        state.set_account_name(name)
                    state.log(f"Đã xử lý xong {done_count} nhiệm vụ Rewards.")
                finally:
                    context.close()
                    if browser is not None:
                        browser.close()
                advance("Hoàn tất nhiệm vụ Rewards")

        if state.stop_event.is_set():
            state.set_status(phase="Đã dừng", running=False)
            state.log("Đã dừng bởi người dùng.")
        else:
            state.set_status(phase="Hoàn thành!", progress=100.0, running=False)
            state.log("Hoàn thành tất cả tác vụ!")
    except Exception as exc:
        state.set_status(phase="Có lỗi xảy ra", running=False)
        state.log(f"Lỗi: {exc}")


def run_login_worker(state: AppState) -> None:
    """Open Edge to Rewards/Bing so user can sign into their Microsoft account."""
    from bing_search import open_context

    state.set_status(phase="Đang mở trình duyệt đăng nhập...", progress=0.0, running=True)
    state.log("Mở Edge để bạn đăng nhập Microsoft. Đóng cửa sổ Edge sau khi đăng nhập xong.")
    try:
        with sync_playwright() as p:
            context, browser = open_context(
                p,
                browser_channel=state.browser_channel,
                headless=False,
                profile_dir=state.profile_dir,
                mobile=False,
            )
            try:
                page = context.pages[0] if context.pages else context.new_page()
                page.goto(REWARDS_URL, wait_until="domcontentloaded", timeout=30000)
                time.sleep(2.0)

                if not is_login_page(page.url):
                    name = extract_account_name(page)
                    if name:
                        state.set_account_name(name)
                        state.log(f"Đã đăng nhập sẵn: {name}")
                    else:
                        state.log("Tài khoản Microsoft đã đăng nhập sẵn!")
                else:
                    state.set_status(phase="Chờ bạn đăng nhập Microsoft...")
                    while not page.is_closed() and not state.stop_event.is_set():
                        if not is_login_page(page.url) and "rewards.bing.com" in page.url.lower():
                            time.sleep(2.0)
                            name = extract_account_name(page)
                            if name:
                                state.set_account_name(name)
                                state.log(f"Đăng nhập thành công: {name}")
                            else:
                                state.log("Đăng nhập thành công! Đã lưu phiên tài khoản.")
                            break
                        time.sleep(0.5)
            finally:
                try:
                    context.close()
                except Exception:
                    pass
                if browser is not None:
                    try:
                        browser.close()
                    except Exception:
                        pass
        state.set_status(phase="Đã lưu tài khoản", progress=100.0, running=False)
        state.log("Đã lưu phiên đăng nhập vào browser_profile.")
    except Exception as exc:
        state.set_status(phase="Lỗi đăng nhập", running=False)
        state.log(f"Lỗi: {exc}")


def launch_ui(*, browser_channel: str, profile_dir: Path | None, keywords_file: Path | None) -> int:
    """Start local UI server and open Edge in --app mode."""
    browser_exe = find_app_browser()
    if browser_exe is None:
        print("Không tìm thấy Microsoft Edge hoặc Chrome để mở giao diện.")
        return 1

    html_path = get_resource_path("ui/index.html")
    html_bytes = html_path.read_bytes()
    state = AppState(browser_channel=browser_channel, profile_dir=profile_dir, keywords_file=keywords_file)
    threading.Thread(target=check_update_background, args=(state,), daemon=True).start()
    record_app_open_async(profile_dir)

    server_ref: list[ThreadingHTTPServer] = []

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, format: str, *args: object) -> None:
            return

        def _send_json(self, payload: dict[str, Any], status: int = 200) -> None:
            body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
            self.send_response(status)
            self.send_header("Content-Type", "application/json; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def _read_json(self) -> dict[str, Any]:
            length = int(self.headers.get("Content-Length") or 0)
            if length <= 0:
                return {}
            return json.loads(self.rfile.read(length).decode("utf-8"))

        def do_GET(self) -> None:
            if self.path == "/" or self.path.startswith("/?"):
                self.send_response(HTTPStatus.OK)
                self.send_header("Content-Type", "text/html; charset=utf-8")
                self.send_header("Content-Length", str(len(html_bytes)))
                self.end_headers()
                self.wfile.write(html_bytes)
                return
            if self.path == "/api/state":
                self._send_json(state.snapshot())
                return
            self.send_error(HTTPStatus.NOT_FOUND)

        def do_POST(self) -> None:
            if self.path == "/api/start":
                if state.running:
                    self._send_json({"ok": False})
                    return
                body = self._read_json()
                mode = str(body.get("mode") or "search")
                pc_count = max(0, int(body["pc_count"])) if "pc_count" in body else 33
                mobile_count = max(0, int(body["mobile_count"])) if "mobile_count" in body else 23
                state.set_status(phase="Đang khởi động...", progress=0.0, running=True)
                state.clear_logs()
                worker = threading.Thread(
                    target=run_worker,
                    args=(state, mode, pc_count, mobile_count),
                    daemon=True,
                )
                state.worker = worker
                worker.start()
                self._send_json({"ok": True})
                return

            if self.path == "/api/stop":
                state.stop_event.set()
                state.set_status(phase="Đang dừng...")
                self._send_json({"ok": True})
                return

            if self.path == "/api/login":
                if state.running:
                    self._send_json({"ok": False})
                    return
                state.stop_event.clear()
                worker = threading.Thread(target=run_login_worker, args=(state,), daemon=True)
                state.worker = worker
                worker.start()
                self._send_json({"ok": True})
                return

            if self.path == "/api/update":
                info = state.update_info
                if info and getattr(sys, "frozen", False):
                    current_exe = Path(sys.executable).resolve()
                    new_exe = current_exe.with_suffix(".exe.new")
                    try:
                        download_file(info["url"], new_exe)
                        apply_windows_exe_update(new_exe, current_exe)
                        self._send_json({"ok": True})
                        if server_ref:
                            threading.Thread(target=server_ref[0].shutdown, daemon=True).start()
                        return
                    except Exception as exc:
                        state.log(f"Lỗi tải cập nhật: {exc}")
                self._send_json({"ok": False})
                return

            self.send_error(HTTPStatus.NOT_FOUND)

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    server_ref.append(server)
    port = server.server_address[1]
    threading.Thread(target=server.serve_forever, daemon=True).start()

    ui_profile = (profile_dir.parent if profile_dir else Path.cwd()) / ".ui_profile"
    ui_profile.mkdir(parents=True, exist_ok=True)

    proc = subprocess.Popen(
        [
            browser_exe,
            f"--app=http://127.0.0.1:{port}",
            f"--user-data-dir={ui_profile}",
            "--window-size=510,660",
            "--no-first-run",
            "--disable-sync",
            "--disable-features=Translate",
        ]
    )
    try:
        proc.wait()
    finally:
        state.stop_event.set()
        server.shutdown()
        server.server_close()

    return 0
