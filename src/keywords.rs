use rand::seq::SliceRandom;
use rand::Rng;
use std::collections::{HashSet, VecDeque};
use std::fs;
use std::path::Path;
use std::time::Duration;

const PREFIXES: &[&str] = &[
    "tìm hiểu về",
    "hướng dẫn",
    "top 10",
    "đánh giá",
    "kinh nghiệm",
    "cách",
    "mẹo",
    "review",
    "so sánh",
    "giải thích",
    "tin tức",
    "lịch sử",
    "what is",
    "best",
    "how to",
    "guide to",
    "why does",
    "top rated",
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
    "cà phê pha máy",
    "đồng hồ thông minh",
    "xe máy điện",
    "phim khoa học viễn tưởng",
    "bóng đá ngoại hạng anh",
    "sách kỹ năng sống",
    "âm nhạc thư giãn",
    "thời tiết hà nội",
    "du lịch phú quốc",
    "món ngon cuối tuần",
    "productivity apps",
    "cloud computing",
    "home workout",
    "street food",
    "indie games",
    "digital photography",
    "mechanical keyboards",
    "space exploration",
    "sleep quality",
    "rust programming",
    "minimalist desk setup",
    "japanese hiragana",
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
    "đáng chú ý",
    "cần biết",
    "for beginners",
    "tips",
    "overview",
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

pub fn load_used_keywords(path: &Path) -> HashSet<String> {
    let Ok(content) = fs::read_to_string(path) else {
        return HashSet::new();
    };
    content
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect()
}

pub fn save_used_keywords(path: &Path, used: &HashSet<String>) {
    let mut items: VecDeque<&str> = used.iter().map(String::as_str).collect();
    while items.len() > 500 {
        items.pop_front();
    }
    let body = items.into_iter().collect::<Vec<_>>().join("\n");
    let _ = fs::write(path, body);
}

fn extract_rss_titles(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xml;
    let mut skipped_channel_title = false;
    while let Some(start) = rest.find("<title>") {
        let after = &rest[start + 7..];
        let Some(end) = after.find("</title>") else {
            break;
        };
        let raw = after[..end]
            .trim()
            .trim_start_matches("<![CDATA[")
            .trim_end_matches("]]>")
            .trim();
        if !skipped_channel_title {
            skipped_channel_title = true;
        } else if !raw.is_empty() && raw.len() <= 80 {
            out.push(raw.to_string());
        }
        rest = &after[end + 8..];
    }
    out
}

fn fetch_bing_suggestions(seed: &str) -> Vec<String> {
    let encoded: String = seed
        .bytes()
        .flat_map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => {
                vec![b as char]
            }
            b' ' => vec!['+'],
            _ => format!("%{:02X}", b).chars().collect(),
        })
        .collect();
    let url = format!("https://api.bing.com/osjson.aspx?query={encoded}");
    let Ok(resp) = ureq::get(&url)
        .set("User-Agent", "Mozilla/5.0")
        .timeout(Duration::from_secs(3))
        .call()
    else {
        return Vec::new();
    };
    let Ok(val) = resp.into_json::<serde_json::Value>() else {
        return Vec::new();
    };
    val.get(1)
        .and_then(|arr| arr.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

/// Fetches real daily trending search topics (VN + US RSS) and expands a few via Bing Suggest.
pub fn fetch_daily_trending_keywords() -> Vec<String> {
    let mut pool = Vec::new();
    for geo in ["VN", "US"] {
        let url = format!("https://trends.google.com/trending/rss?geo={geo}");
        if let Ok(resp) = ureq::get(&url)
            .set("User-Agent", "Mozilla/5.0")
            .timeout(Duration::from_secs(4))
            .call()
        {
            if let Ok(xml) = resp.into_string() {
                pool.extend(extract_rss_titles(&xml));
            }
        }
    }

    let mut rng = rand::thread_rng();
    let seeds: Vec<String> = if pool.is_empty() {
        SUBJECTS
            .choose_multiple(&mut rng, 4)
            .map(|s| (*s).to_string())
            .collect()
    } else {
        pool.choose_multiple(&mut rng, pool.len().min(4))
            .cloned()
            .collect()
    };

    for seed in seeds {
        pool.extend(fetch_bing_suggestions(&seed));
    }

    let mut seen = HashSet::new();
    pool.retain(|q| seen.insert(q.to_lowercase()));
    pool
}

pub fn generate_random_query(
    custom: &[String],
    trending: &[String],
    used: &mut HashSet<String>,
) -> String {
    let mut rng = rand::thread_rng();
    for _ in 0..40 {
        let candidate = if !custom.is_empty() && rng.gen_bool(0.65) {
            custom.choose(&mut rng).cloned().unwrap_or_default()
        } else if !trending.is_empty() && rng.gen_bool(0.65) {
            trending.choose(&mut rng).cloned().unwrap_or_default()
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
        rng.gen_range(100..9999)
    );
    used.insert(fallback.clone());
    fallback
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_rss_titles_skips_channel_and_strips_cdata() {
        let xml = "<rss><channel><title>Daily Trends</title><item><title><![CDATA[Rust 2026]]></title></item><item><title>Bing Rewards</title></item></channel></rss>";
        assert_eq!(extract_rss_titles(xml), vec!["Rust 2026", "Bing Rewards"]);
    }
}
