use rand::seq::SliceRandom;
use rand::Rng;
use std::collections::HashSet;
use std::fs;
use std::path::Path;

const BASE_TOPICS: &[&str] = &[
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
    "rust programming tutorial",
    "top sci fi movies on netflix",
    "healthy breakfast ideas",
    "space exploration news",
    "minimalist desk setup ideas",
    "learn japanese hiragana",
    "world cup history facts",
    "how to improve sleep quality",
];

const PREFIXES: &[&str] = &[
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
];

const SUBJECTS: &[&str] = &[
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
];

const SUFFIXES: &[&str] = &[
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
];

pub fn load_custom_keywords(path: &Path) -> Vec<String> {
    let Ok(content) = fs::read_to_string(path) else {
        return Vec::new();
    };
    content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(String::from)
        .collect()
}

pub fn generate_random_query(custom: &[String], used: &mut HashSet<String>) -> String {
    let mut rng = rand::thread_rng();
    for _ in 0..25 {
        let candidate = if !custom.is_empty() && rng.gen_bool(0.7) {
            custom.choose(&mut rng).cloned().unwrap_or_default()
        } else if rng.gen_bool(0.45) {
            BASE_TOPICS.choose(&mut rng).copied().unwrap_or("bing").to_string()
        } else {
            let p = PREFIXES.choose(&mut rng).copied().unwrap_or("");
            let s = SUBJECTS.choose(&mut rng).copied().unwrap_or("");
            let suf = SUFFIXES.choose(&mut rng).copied().unwrap_or("");
            [p, s, suf]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        };

        if !candidate.is_empty() && used.insert(candidate.clone()) {
            return candidate;
        }
    }

    let fallback = format!(
        "{} {}",
        SUBJECTS.choose(&mut rng).copied().unwrap_or("bing"),
        rng.gen_range(100..999)
    );
    used.insert(fallback.clone());
    fallback
}
