"""Random search query generator for Bing Auto Search."""

from __future__ import annotations

import random
from pathlib import Path

BASE_TOPICS = [
    "thời tiết hôm nay",
    "giá vàng hôm nay",
    "tin tức công nghệ mới nhất",
    "cách làm bánh mì tại nhà",
    "phim hay nên xem 2026",
    "lịch thi đấu bóng đá hôm nay",
    "học python cơ bản",
    "du lịch đà lạt tự túc",
    "cà phê ngon ở sài gòn",
    "mẹo tiết kiệm pin laptop",
    "sách hay nên đọc",
    "cách nấu phở bò",
    "bài tập giảm mỡ bụng tại nhà",
    "laptop văn phòng đáng mua",
    "từ vựng tiếng anh giao tiếp",
    "best mechanical keyboards 2026",
    "how to make cold brew coffee",
    "python playwright tutorial",
    "top sci fi movies on netflix",
    "healthy breakfast ideas",
    "space exploration news",
    "minimalist desk setup ideas",
    "learn japanese hiragana",
    "world cup history facts",
    "how to improve sleep quality",
]

PREFIXES = [
    "tìm hiểu về",
    "hướng dẫn",
    "top 10",
    "đánh giá",
    "kinh nghiệm",
    "cách",
    "mẹo",
    "review",
    "what is",
    "best",
    "how to",
    "guide to",
]

SUBJECTS = [
    "lập trình web",
    "trí tuệ nhân tạo",
    "chụp ảnh điện thoại",
    "nấu ăn đơn giản",
    "chăm sóc cây cảnh",
    "đầu tư tài chính cá nhân",
    "du lịch nhật bản",
    "tai nghe bluetooth",
    "bàn phím cơ",
    "màn hình máy tính",
    "productivity apps",
    "cloud computing",
    "home workout",
    "street food",
    "indie games",
    "digital photography",
]

SUFFIXES = [
    "",
    "mới nhất",
    "cho người mới",
    "hiệu quả",
    "2026",
    "chi tiết",
    "đơn giản",
    "tại nhà",
    "for beginners",
    "tips",
]


def load_custom_keywords(file_path: Path) -> list[str]:
    """Load non-empty keyword lines from a text file."""
    if not file_path.exists():
        return []
    lines = file_path.read_text(encoding="utf-8").splitlines()
    return [line.strip() for line in lines if line.strip() and not line.strip().startswith("#")]


def generate_random_query(custom_keywords: list[str] | None = None, used: set[str] | None = None) -> str:
    """Return a random search query, avoiding duplicates in the current run when possible."""
    used = used if used is not None else set()

    for _ in range(25):
        if custom_keywords and random.random() < 0.7:
            candidate = random.choice(custom_keywords)
        elif random.random() < 0.45:
            candidate = random.choice(BASE_TOPICS)
        else:
            prefix = random.choice(PREFIXES)
            subject = random.choice(SUBJECTS)
            suffix = random.choice(SUFFIXES)
            parts = [prefix, subject, suffix]
            candidate = " ".join(p for p in parts if p).strip()

        if candidate not in used:
            used.add(candidate)
            return candidate

    # Fallback with random number if pool is exhausted
    fallback = f"{random.choice(SUBJECTS)} {random.randint(100, 999)}"
    used.add(fallback)
    return fallback
