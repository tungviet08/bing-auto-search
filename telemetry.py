"""Anonymous usage counter (random local UUID per machine, zero personal data)."""

from __future__ import annotations

import threading
import urllib.error
import urllib.request
import uuid
from pathlib import Path

from version import APP_VERSION

COUNTER_NAMESPACE = "tungviet08-bing-auto-search"
COUNTER_BASE_URL = f"https://abacus.jasoncameron.dev/hit/{COUNTER_NAMESPACE}"


def _hit_counter(key: str) -> None:
    req = urllib.request.Request(
        f"{COUNTER_BASE_URL}/{key}",
        headers={"User-Agent": f"BingAutoSearch/{APP_VERSION}"},
    )
    try:
        with urllib.request.urlopen(req, timeout=4):
            pass
    except (urllib.error.URLError, TimeoutError, OSError):
        pass


def _get_or_create_device_id(state_dir: Path) -> tuple[str, bool]:
    """Return (device_id, is_new_device). Never stores any personal info."""
    id_file = state_dir / "device_id.txt"
    if id_file.exists():
        try:
            existing = id_file.read_text(encoding="utf-8").strip()
            if existing:
                return existing, False
        except OSError:
            pass

    new_id = uuid.uuid4().hex
    try:
        state_dir.mkdir(parents=True, exist_ok=True)
        id_file.write_text(new_id, encoding="utf-8")
    except OSError:
        return new_id, False
    return new_id, True


def _record_sync(state_dir: Path) -> None:
    _, is_new = _get_or_create_device_id(state_dir)
    if is_new:
        _hit_counter("unique-devices")
    _hit_counter("total-opens")


def record_app_open_async(state_dir: Path | None) -> None:
    """Increment anonymous open/device counters in a background daemon thread."""
    if state_dir is None:
        return
    threading.Thread(target=_record_sync, args=(state_dir,), daemon=True).start()
