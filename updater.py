"""Auto-updater using GitHub Releases for BingAutoSearch.exe."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import urllib.error
import urllib.request
from pathlib import Path

from version import APP_VERSION, GITHUB_REPO


def parse_version(version_str: str) -> tuple[int, ...]:
    """Convert a version string like 'v1.2.3' into a comparable tuple (1, 2, 3)."""
    cleaned = version_str.strip().lstrip("vV")
    parts: list[int] = []
    for token in cleaned.split("."):
        digits = "".join(ch for ch in token if ch.isdigit())
        parts.append(int(digits) if digits else 0)
    return tuple(parts)


def fetch_latest_release(repo: str) -> dict | None:
    """Fetch latest GitHub release metadata; return None on network/API errors."""
    url = f"https://api.github.com/repos/{repo}/releases/latest"
    req = urllib.request.Request(
        url,
        headers={
            "Accept": "application/vnd.github+json",
            "User-Agent": f"BingAutoSearch/{APP_VERSION}",
        },
    )
    try:
        with urllib.request.urlopen(req, timeout=5) as resp:
            return json.loads(resp.read().decode("utf-8"))
    except (urllib.error.URLError, TimeoutError, ValueError):
        return None


def find_exe_asset(release: dict) -> tuple[str, str] | None:
    """Return (asset_name, download_url) for the .exe asset in a GitHub release."""
    assets = release.get("assets") or []
    for asset in assets:
        name = str(asset.get("name") or "")
        url = str(asset.get("browser_download_url") or "")
        if name.lower().endswith(".exe") and url:
            return name, url
    return None


def download_file(url: str, dest: Path) -> None:
    """Download file from url to dest with simple progress indicator."""
    req = urllib.request.Request(url, headers={"User-Agent": f"BingAutoSearch/{APP_VERSION}"})
    with urllib.request.urlopen(req, timeout=60) as resp, dest.open("wb") as out:
        total = int(resp.headers.get("Content-Length") or 0)
        downloaded = 0
        chunk_size = 65536
        while True:
            chunk = resp.read(chunk_size)
            if not chunk:
                break
            out.write(chunk)
            downloaded += len(chunk)
            if total > 0:
                pct = int(downloaded * 100 / total)
                print(f"\rĐang tải bản cập nhật: {pct}% ({downloaded // 1024} KB)", end="", flush=True)
    print()


def apply_windows_exe_update(new_exe: Path, current_exe: Path) -> None:
    """Spawn a helper batch script to replace current_exe after exit and relaunch."""
    bat_path = Path(tempfile.gettempdir()) / "bing_auto_search_update.bat"
    script = (
        "@echo off\n"
        "timeout /t 2 /nobreak >nul\n"
        f'move /y "{new_exe}" "{current_exe}" >nul\n'
        f'start "" "{current_exe}"\n'
        'del "%~f0"\n'
    )
    bat_path.write_text(script, encoding="utf-8")
    subprocess.Popen(
        ["cmd.exe", "/c", str(bat_path)],
        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
    )


def check_and_prompt_update() -> bool:
    """Check GitHub Releases for a newer version. Return True if app should exit to update."""
    repo = GITHUB_REPO.strip()
    if not repo:
        return False

    release = fetch_latest_release(repo)
    if not release:
        return False

    tag = str(release.get("tag_name") or "").strip()
    if not tag:
        return False

    if parse_version(tag) <= parse_version(APP_VERSION):
        return False

    asset = find_exe_asset(release)
    if not asset:
        return False

    asset_name, download_url = asset
    print(f"\n[Cập nhật] Đã có phiên bản mới {tag} (hiện tại: v{APP_VERSION})!")
    notes = str(release.get("body") or "").strip()
    if notes:
        first_lines = "\n".join(notes.splitlines()[:4])
        print(f"Ghi chú:\n{first_lines}\n")

    choice = input("Bạn có muốn tải và tự động cập nhật ngay không? [Y/n]: ").strip().lower()
    if choice not in ("", "y", "yes", "c", "co"):
        return False

    is_frozen = getattr(sys, "frozen", False)
    target_exe = Path(sys.executable).resolve() if is_frozen else (Path(__file__).resolve().parent / "dist" / asset_name)
    target_exe.parent.mkdir(parents=True, exist_ok=True)
    new_exe = target_exe.with_suffix(".exe.new")

    try:
        download_file(download_url, new_exe)
    except Exception as exc:
        print(f"Tải bản cập nhật thất bại: {exc}")
        if new_exe.exists():
            try:
                os.remove(new_exe)
            except OSError:
                pass
        return False

    if is_frozen:
        print("Đang cài đặt bản mới và khởi động lại...")
        apply_windows_exe_update(new_exe, target_exe)
        return True

    print(f"Đã tải bản mới về: {new_exe}")
    return False
