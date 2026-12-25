use rand::Rng;
use serde::Deserialize;
use std::collections::HashSet;
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use crate::cdp::{BrowserSession, CdpClient};

pub const REWARDS_DASHBOARD_URL: &str = "https://rewards.bing.com/dashboard";
pub const REWARDS_EARN_URL: &str = "https://rewards.bing.com/earn";
const SAMPLE_IMAGE_PNG: &[u8] = include_bytes!("../assets/favicon.png");

#[derive(Deserialize)]
struct TaskItem {
    idx: usize,
    title: String,
}

#[derive(Deserialize)]
struct QuestItem {
    href: String,
    done: u32,
    total: u32,
}

pub fn is_login_page(url: &str) -> bool {
    let lower = url.to_lowercase();
    lower.contains("login.live.com") || lower.contains("login.microsoftonline.com")
}

pub fn extract_account_name(client: &mut CdpClient) -> String {
    for _ in 0..12 {
        let val = client.eval(
            r#"(() => {
                const btn = document.querySelector('button[aria-label*="View profile" i], button[aria-label*="points" i], button[aria-label*="điểm" i]');
                return btn ? (btn.getAttribute('aria-label') || '') : '';
            })()"#,
        );
        if let Ok(v) = val {
            if let Some(aria) = v.as_str() {
                if let Some((name, _)) = aria.split_once('.') {
                    let cleaned = name.trim();
                    if !cleaned.is_empty() {
                        return cleaned.to_string();
                    }
                }
            }
        }
        thread::sleep(Duration::from_millis(500));
    }
    String::new()
}

pub fn extract_points_from_rewards(client: &mut CdpClient) -> Option<String> {
    let val = client.eval(
        r#"(() => {
            const btn = document.querySelector('button[aria-label*="View profile" i], button[aria-label*="points" i], button[aria-label*="điểm" i]');
            if (!btn) return '';
            const aria = btn.getAttribute('aria-label') || '';
            const m = aria.match(/([\d,.]+)\s*(points|điểm)/i);
            return m ? m[1] : '';
        })()"#,
    );
    val.ok().and_then(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from))
}

pub fn extract_today_points_from_rewards(client: &mut CdpClient) -> Option<u64> {
    let val = client.eval(
        r#"(() => {
            const text = document.body ? (document.body.innerText || '') : '';
            const m = text.match(/(?:Điểm hôm nay|Today'?s points)[\s\r\n]+([\d,.]+)/i);
            if (m) {
                const n = parseInt(m[1].replace(/[,.]/g, ''), 10);
                if (!Number.isNaN(n)) return n;
            }
            return -1;
        })()"#,
    );
    val.ok()
        .and_then(|v| v.as_i64())
        .filter(|&n| n >= 0)
        .map(|n| n as u64)
}

pub fn extract_points_from_bing(client: &mut CdpClient) -> Option<String> {
    let val = client.eval(
        r#"(() => {
            const el = document.querySelector('#id_rc, #rh_meter, .points_text, #id_rh, .b_id_rc');
            if (!el) return '';
            const txt = (el.innerText || el.textContent || el.getAttribute('aria-label') || '').trim();
            const m = txt.match(/[\d,.]+/);
            return m ? m[0] : '';
        })()"#,
    );
    val.ok().and_then(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from))
}

pub fn ensure_logged_in(client: &mut CdpClient, stop: &AtomicBool, log: &dyn Fn(String)) -> bool {
    let _ = client.navigate(REWARDS_DASHBOARD_URL);
    thread::sleep(Duration::from_secs(2));
    if !is_login_page(&client.current_url()) {
        return true;
    }
    log("Chưa đăng nhập Microsoft Rewards. Hãy đăng nhập trên cửa sổ Edge vừa mở...".to_string());
    while !stop.load(Ordering::Relaxed) && is_login_page(&client.current_url()) {
        thread::sleep(Duration::from_millis(500));
    }
    if stop.load(Ordering::Relaxed) {
        return false;
    }
    thread::sleep(Duration::from_secs(2));
    true
}

fn collect_incomplete_tasks(client: &mut CdpClient) -> Vec<TaskItem> {
    let val = client.eval(
        r#"(() => {
            const results = [];
            const seen = new Set();
            for (const link of document.querySelectorAll('a[href]')) {
                const href = link.getAttribute('href') || '';
                const text = (link.innerText || '').trim().replace(/\s+/g, ' ');
                if (!text || !href) continue;
                if (href.includes('/redeem') || href.includes('apps/wallpaper') || href.includes('autodownload=')) continue;
                if (/\b(Completed|Đã hoàn thành)\b/i.test(text)) continue;
                const hasPoints = /\+\d+\b/.test(text);
                const hasAddIcon = Boolean(link.querySelector('.mee-icon-AddMedium'));
                if (!hasPoints && !hasAddIcon) continue;
                const key = href.split('?')[0] + '|' + text;
                if (seen.has(key)) continue;
                seen.add(key);
                const idx = results.length;
                link.setAttribute('data-auto-task-idx', String(idx));
                results.push({ idx, title: text });
            }
            return results;
        })()"#,
    );
    val.ok()
        .and_then(|v| serde_json::from_value::<Vec<TaskItem>>(v).ok())
        .unwrap_or_default()
}

fn is_visual_search_task(title: &str, url: &str) -> bool {
    let t = title.to_lowercase();
    let u = url.to_lowercase();
    u.contains("bing.com/visualsearch")
        || u.contains("bing.com/images")
        || u.contains("iss=sbi")
        || t.contains("visual search")
        || t.contains("search by image")
        || t.contains("tìm kiếm bằng hình ảnh")
        || t.contains("tìm bằng hình ảnh")
        || t.contains("bằng hình ảnh")
}

fn try_visual_search(tab: &mut CdpClient, log: &dyn Fn(String)) -> bool {
    let tmp_path = std::env::temp_dir().join("bing_visual_search_sample.png");
    if fs::write(&tmp_path, SAMPLE_IMAGE_PNG).is_err() {
        return false;
    }
    let path_str = tmp_path.to_string_lossy().to_string();

    // Bing renders #sb_fileinput immediately when the vsstreak page loads.
    let mut uploaded = tab
        .set_file_input("#sb_fileinput", &path_str)
        .unwrap_or(false);

    if !uploaded {
        for sel in ["#sb_sbi", ".sb_sbi", "[aria-label*='visual search' i]", "[aria-label*='search using an image' i]", "[aria-label*='hình ảnh' i]"] {
            if tab.click_selector(sel).unwrap_or(false) {
                thread::sleep(Duration::from_millis(1200));
                break;
            }
        }
        uploaded = tab
            .set_file_input("#sb_fileinput, input[type='file'][accept*='image'], input[type='file']", &path_str)
            .unwrap_or(false);
    }

    if uploaded {
        log("   [Visual Search] Đã tải ảnh mẫu lên để tìm kiếm.".to_string());
        thread::sleep(Duration::from_secs(6));
        tab.scroll_wheel(350.0);
    } else {
        log("   [Visual Search] Không tìm thấy ô tải ảnh lên (#sb_fileinput).".to_string());
    }
    let _ = fs::remove_file(&tmp_path);
    uploaded
}

fn run_visual_search_streak(client: &mut CdpClient, stop: &AtomicBool, log: &dyn Fn(String)) -> usize {
    if stop.load(Ordering::Relaxed) {
        return 0;
    }
    let val = client.eval(
        r#"(() => {
            const btn = [...document.querySelectorAll('button')].find(b =>
                /visual search|tìm kiếm trực quan|tìm kiếm bằng hình ảnh/i.test(b.innerText || '')
            );
            if (!btn) return { status: 'missing' };
            const txt = (btn.innerText || '').replace(/\s+/g, ' ').trim();
            if (/1\/1|completed|đã hoàn thành/i.test(txt) && !/0\/1/.test(txt)) {
                return { status: 'done', txt };
            }
            btn.scrollIntoView({ block: 'center' });
            btn.click();
            return { status: 'opened', txt };
        })()"#,
    );

    let status = val
        .as_ref()
        .ok()
        .and_then(|v| v.get("status"))
        .and_then(|s| s.as_str())
        .unwrap_or("missing");

    match status {
        "done" => {
            log("[Visual Search] Đã hoàn thành hôm nay (1/1).".to_string());
            return 0;
        }
        "opened" => {}
        _ => return 0,
    }

    thread::sleep(Duration::from_millis(1500));
    let href = client
        .eval(
            r#"(() => {
                const a = document.querySelector('[role="dialog"] a[href*="vsstreak"], [role="dialog"] a[href*="bing.com"]');
                return a ? (a.getAttribute('href') || '') : '';
            })()"#,
        )
        .ok()
        .and_then(|v| v.as_str().map(String::from))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "https://www.bing.com/?features=vsstreak,vstooltip&form=ML2XES".to_string());

    log("-> Đang làm: Visual Search Streak (0/1)".to_string());
    let _ = client.navigate(&href);
    thread::sleep(Duration::from_secs(3));
    let ok = try_visual_search(client, log);
    let _ = client.navigate(REWARDS_EARN_URL);
    if ok {
        log("   [OK] Xong: Visual Search Streak".to_string());
        1
    } else {
        0
    }
}

fn handle_opened_tab(tab: &mut CdpClient, title: &str, log: &dyn Fn(String)) {
    tab.wait_ready(Duration::from_secs(15));
    thread::sleep(Duration::from_secs(2));

    let cur_url = tab.current_url();
    if is_visual_search_task(title, &cur_url) && try_visual_search(tab, log) {
        return;
    }

    // Poll
    for sel in ["#btoption0", "#btoption1", ".bt_poll .b_cards", "input[id^='btoption']"] {
        if tab.click_selector(sel).unwrap_or(false) {
            thread::sleep(Duration::from_secs(3));
            return;
        }
    }

    // Quiz
    let mut has_quiz = tab
        .click_selector("#rqStartQuiz, input[value='Start playing']")
        .unwrap_or(false);
    if has_quiz {
        thread::sleep(Duration::from_secs(2));
    } else {
        for sel in ["#rqAnswerOption0", "div[id^='rqAnswerOption']", ".wk_OptionClickClass", ".btOptionCard"] {
            if tab
                .eval(&format!("Boolean(document.querySelector({:?}))", sel))
                .ok()
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                has_quiz = true;
                break;
            }
        }
    }

    if has_quiz {
        let mut rng = rand::thread_rng();
        for _ in 0..16 {
            let done = tab
                .eval("Boolean(document.querySelector('#quizCompleteContainer, .rqComplete'))")
                .ok()
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if done {
                break;
            }
            let clicked = tab
                .click_selector(&format!("div[id='rqAnswerOption{}']", rng.gen_range(0..4)))
                .unwrap_or(false)
                || tab.click_selector(".wk_OptionClickClass").unwrap_or(false)
                || tab.click_selector(".btOptionCard").unwrap_or(false);
            if !clicked {
                break;
            }
            thread::sleep(Duration::from_millis(rng.gen_range(1800..3000)));
        }
        return;
    }

    // Simple explore / visit
    tab.scroll_wheel(350.0);
    thread::sleep(Duration::from_secs(4));
}

fn run_tasks_on_current_page(
    session: &BrowserSession,
    main_id: &str,
    client: &mut CdpClient,
    section_name: &str,
    stop: &AtomicBool,
    log: &dyn Fn(String),
) -> usize {
    thread::sleep(Duration::from_secs(3));
    let tasks = collect_incomplete_tasks(client);
    if tasks.is_empty() {
        log(format!("[{section_name}] Không còn nhiệm vụ chưa làm."));
        return 0;
    }

    log(format!("[{section_name}] Tìm thấy {} nhiệm vụ chưa làm.", tasks.len()));
    let mut completed = 0;

    for item in tasks {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        log(format!("-> Đang làm: {}", item.title));
        let before_ids: HashSet<String> = session.list_targets().into_iter().map(|t| t.id).collect();
        let origin_url = client.current_url();
        let selector = format!("a[data-auto-task-idx='{}']", item.idx);
        if !client.click_selector(&selector).unwrap_or(false) {
            log(format!("   [Bỏ qua] Không bấm được: {}", item.title));
            continue;
        }

        // Wait briefly for a new tab
        let mut new_tab: Option<(String, String)> = None;
        for _ in 0..14 {
            for t in session.list_targets() {
                if t.kind == "page" && t.id != main_id && !before_ids.contains(&t.id) {
                    if let Some(ws) = t.ws_url {
                        new_tab = Some((t.id, ws));
                        break;
                    }
                }
            }
            if new_tab.is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(400));
        }

        if let Some((tab_id, ws_url)) = new_tab {
            if let Ok(mut tab_client) = CdpClient::connect_ws(&ws_url) {
                handle_opened_tab(&mut tab_client, &item.title, log);
            }
            session.close_target(&tab_id);
            completed += 1;
            log(format!("   [OK] Xong: {}", item.title));
        } else {
            // Same-tab navigation fallback
            thread::sleep(Duration::from_secs(3));
            if !client.current_url().contains("rewards.bing.com") {
                handle_opened_tab(client, &item.title, log);
                let back = if origin_url.is_empty() {
                    REWARDS_DASHBOARD_URL
                } else {
                    origin_url.as_str()
                };
                let _ = client.navigate(back);
            }
            completed += 1;
            log(format!("   [OK] Xong: {}", item.title));
        }
        thread::sleep(Duration::from_secs(2));
    }

    completed
}

fn collect_incomplete_quests(client: &mut CdpClient) -> Vec<QuestItem> {
    let val = client.eval(
        r#"(() => {
            const results = [];
            const seen = new Set();
            for (const link of document.querySelectorAll('a[href*="/earn/quest/"]')) {
                const href = link.getAttribute('href') || '';
                const text = (link.innerText || '').trim().replace(/\s+/g, ' ');
                const m = text.match(/(\d+)\s*\/\s*(\d+)\s*tasks/i);
                if (!m) continue;
                const done = parseInt(m[1], 10);
                const total = parseInt(m[2], 10);
                if (done >= total || seen.has(href)) continue;
                seen.add(href);
                results.push({ href, done, total });
            }
            return results;
        })()"#,
    );
    val.ok()
        .and_then(|v| serde_json::from_value::<Vec<QuestItem>>(v).ok())
        .unwrap_or_default()
}

pub fn run_rewards_tasks(
    session: &BrowserSession,
    main_id: &str,
    client: &mut CdpClient,
    stop: &AtomicBool,
    log: &dyn Fn(String),
) -> (usize, String) {
    if !ensure_logged_in(client, stop, log) {
        return (0, String::new());
    }
    let account_name = extract_account_name(client);
    let mut total_done = 0;

    total_done += run_tasks_on_current_page(session, main_id, client, "Daily Set", stop, log);
    if stop.load(Ordering::Relaxed) {
        return (total_done, account_name);
    }

    let _ = client.navigate(REWARDS_EARN_URL);
    total_done += run_tasks_on_current_page(session, main_id, client, "Earn", stop, log);
    if stop.load(Ordering::Relaxed) {
        return (total_done, account_name);
    }

    total_done += run_visual_search_streak(client, stop, log);
    if stop.load(Ordering::Relaxed) {
        return (total_done, account_name);
    }

    let quests = collect_incomplete_quests(client);
    for q in quests {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let url = if q.href.starts_with("http") {
            q.href.clone()
        } else {
            format!("https://rewards.bing.com{}", q.href)
        };
        let _ = client.navigate(&url);
        let done_here = run_tasks_on_current_page(
            session,
            main_id,
            client,
            &format!("Quest {}/{}", q.done, q.total),
            stop,
            log,
        );
        total_done += done_here;
    }

    (total_done, account_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_visual_search_tasks() {
        assert!(is_visual_search_task("Tìm kiếm bằng hình ảnh trên Bing", "https://www.bing.com/"));
        assert!(is_visual_search_task("Explore", "https://www.bing.com/visualsearch"));
        assert!(!is_visual_search_task("Daily poll", "https://www.bing.com/search?q=weather"));
    }
}
