#![windows_subsystem = "windows"]

mod cdp;
mod history;
mod keywords;
mod rewards;
mod telemetry;
mod updater;

use rand::Rng;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashSet;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tiny_http::{Header, Method, Response, Server, StatusCode};

use cdp::{find_browser_exe, BrowserSession, CdpClient};
use history::{
    load_history, local_date_string, local_hhmm_string, parse_points_u64, record_points_with_today,
    write_atomic, DailyPointsEntry,
};
use keywords::{
    fetch_daily_trending_keywords, generate_random_query, load_custom_keywords,
    load_used_keywords, save_used_keywords,
};
use rewards::{
    extract_account_name, extract_points_from_bing, extract_points_from_rewards,
    extract_today_points_from_rewards, is_login_page, run_rewards_tasks, REWARDS_DASHBOARD_URL,
    REWARDS_EARN_URL,
};
use telemetry::{record_app_open_async, APP_VERSION};
use updater::{apply_update_script, download_update, fetch_latest_update, UpdateInfo};

const UI_HTML: &str = include_str!("../ui/index.html");
const ARC_CHART_JS: &str = include_str!("../ui/arc/arc-chart.js");
const ARC_CHART_CSS: &str = include_str!("../ui/arc/arc-chart.css");
const FAVICON_PNG: &[u8] = include_bytes!("../assets/favicon.png");
const BING_URL: &str = "https://www.bing.com";
const BING_SIGNIN_URL: &str = "https://www.bing.com/fd/auth/signin?action=interactive&provider=windows_live_id&return_url=https%3a%2f%2fwww.bing.com%2f";

#[derive(Clone, Serialize)]
struct LogEntry {
    id: u64,
    text: String,
}

#[derive(Clone, Serialize)]
struct UpdateDto {
    tag: String,
    name: String,
}

#[derive(Serialize)]
struct StateSnapshot {
    version: &'static str,
    running: bool,
    phase: String,
    progress: f64,
    eta_secs: Option<u64>,
    logs: Vec<LogEntry>,
    log_seq: u64,
    update: Option<UpdateDto>,
    account_name: String,
    points: String,
    history: Vec<DailyPointsEntry>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct AppSettings {
    theme: String,
    last_mode: String,
    pc_enabled: bool,
    mobile_enabled: bool,
    pc_count: usize,
    mobile_count: usize,
    speed: String,
    notify: bool,
    background_mode: bool,
    schedule_enabled: bool,
    schedule_time: String,
    schedule_mode: String,
    schedule_last_date: String,
    goal_custom: u64,
    last_seen_version: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: "dark".to_string(),
            last_mode: "search".to_string(),
            pc_enabled: true,
            mobile_enabled: true,
            pc_count: 33,
            mobile_count: 23,
            speed: "normal".to_string(),
            notify: true,
            background_mode: false,
            schedule_enabled: false,
            schedule_time: "08:00".to_string(),
            schedule_mode: "full".to_string(),
            schedule_last_date: String::new(),
            goal_custom: 0,
            last_seen_version: String::new(),
        }
    }
}

fn normalize_hhmm(raw: &str) -> String {
    let mut parts = raw.trim().split(':');
    let (Some(h), Some(m), None) = (parts.next(), parts.next(), parts.next()) else {
        return "08:00".to_string();
    };
    match (h.parse::<u32>(), m.parse::<u32>()) {
        (Ok(hh), Ok(mm)) if hh < 24 && mm < 60 => format!("{hh:02}:{mm:02}"),
        _ => "08:00".to_string(),
    }
}

fn load_settings(path: &Path) -> AppSettings {
    let mut settings: AppSettings = fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    settings.schedule_time = normalize_hhmm(&settings.schedule_time);
    settings
}

fn save_settings(path: &Path, settings: &AppSettings) {
    if let Ok(json) = serde_json::to_string_pretty(settings) {
        let _ = write_atomic(path, &json);
    }
}

struct SharedState {
    running: bool,
    phase: String,
    progress: f64,
    eta_secs: Option<u64>,
    logs: Vec<LogEntry>,
    log_seq: u64,
    update: Option<UpdateInfo>,
    account_name: String,
    points: String,
    history: Vec<DailyPointsEntry>,
    settings: AppSettings,
}

struct AppContext {
    app_dir: PathBuf,
    profile_dir: PathBuf,
    mobile_profile_dir: PathBuf,
    keywords_file: PathBuf,
    history_file: PathBuf,
    settings_file: PathBuf,
    state: Mutex<SharedState>,
    stop_flag: AtomicBool,
    should_exit: AtomicBool,
    updating: AtomicBool,
}

impl AppContext {
    fn new(app_dir: PathBuf) -> Arc<Self> {
        let profile_dir = app_dir.join("browser_profile");
        let mobile_profile_dir = app_dir.join("mobile_profile");
        let keywords_file = app_dir.join("keywords.txt");
        let history_file = app_dir.join("points_history.json");
        let settings_file = app_dir.join("settings.json");
        let cached_name = fs::read_to_string(profile_dir.join("account_name.txt"))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let cached_points = fs::read_to_string(profile_dir.join("points.txt"))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let cached_history = load_history(&history_file);
        let cached_settings = load_settings(&settings_file);

        Arc::new(Self {
            app_dir,
            profile_dir,
            mobile_profile_dir,
            keywords_file,
            history_file,
            settings_file,
            state: Mutex::new(SharedState {
                running: false,
                phase: "Sẵn sàng".to_string(),
                progress: 0.0,
                eta_secs: None,
                logs: Vec::new(),
                log_seq: 0,
                update: None,
                account_name: cached_name,
                points: cached_points,
                history: cached_history,
                settings: cached_settings,
            }),
            stop_flag: AtomicBool::new(false),
            should_exit: AtomicBool::new(false),
            updating: AtomicBool::new(false),
        })
    }

    fn log(&self, msg: impl Into<String>) {
        let mut s = self.state.lock().unwrap();
        s.log_seq += 1;
        let id = s.log_seq;
        s.logs.push(LogEntry { id, text: msg.into() });
        if s.logs.len() > 80 {
            let drain = s.logs.len() - 80;
            s.logs.drain(..drain);
        }
    }

    fn set_status(&self, phase: Option<String>, progress: Option<f64>, running: Option<bool>) {
        let mut s = self.state.lock().unwrap();
        if let Some(p) = phase {
            s.phase = p;
        }
        if let Some(pct) = progress {
            s.progress = pct.clamp(0.0, 100.0);
        }
        if let Some(r) = running {
            s.running = r;
            if !r {
                s.eta_secs = None;
            }
        }
    }

    fn set_eta(&self, secs: Option<u64>) {
        self.state.lock().unwrap().eta_secs = secs;
    }

    fn set_account_name(&self, name: &str) {
        let cleaned = name.trim();
        if cleaned.is_empty() {
            return;
        }
        {
            let mut s = self.state.lock().unwrap();
            s.account_name = cleaned.to_string();
        }
        let _ = fs::create_dir_all(&self.profile_dir);
        let _ = fs::write(self.profile_dir.join("account_name.txt"), cleaned);
    }

    fn set_points(&self, pts: &str) {
        self.set_points_with_today(pts, None);
    }

    fn set_points_with_today(&self, pts: &str, today_earned: Option<u64>) {
        let cleaned = pts.trim();
        if cleaned.is_empty() {
            return;
        }
        let today = local_date_string();
        let parsed = parse_points_u64(cleaned);
        {
            let s = self.state.lock().unwrap();
            let has_today = s.history.first().map(|h| h.date == today).unwrap_or(false);
            if s.points == cleaned && has_today && today_earned.is_none() {
                return;
            }
        }
        let updated_history =
            parsed.map(|val| record_points_with_today(&self.history_file, val, today_earned));
        {
            let mut s = self.state.lock().unwrap();
            s.points = cleaned.to_string();
            if let Some(h) = updated_history {
                s.history = h;
            }
        }
        let _ = fs::create_dir_all(&self.profile_dir);
        let _ = fs::write(self.profile_dir.join("points.txt"), cleaned);
    }

    fn snapshot(&self) -> StateSnapshot {
        let s = self.state.lock().unwrap();
        StateSnapshot {
            version: APP_VERSION,
            running: s.running,
            phase: s.phase.clone(),
            progress: s.progress,
            eta_secs: s.eta_secs,
            logs: s.logs.clone(),
            log_seq: s.log_seq,
            update: s.update.as_ref().map(|u| UpdateDto {
                tag: u.tag.clone(),
                name: u.name.clone(),
            }),
            account_name: s.account_name.clone(),
            points: s.points.clone(),
            history: s.history.clone(),
        }
    }

    fn get_settings(&self) -> AppSettings {
        self.state.lock().unwrap().settings.clone()
    }

    fn update_settings(&self, mut next: AppSettings) {
        next.schedule_time = normalize_hhmm(&next.schedule_time);
        let to_save = {
            let mut s = self.state.lock().unwrap();
            if next.schedule_last_date.is_empty() && next.schedule_time == s.settings.schedule_time {
                next.schedule_last_date = s.settings.schedule_last_date.clone();
            }
            s.settings = next.clone();
            next
        };
        save_settings(&self.settings_file, &to_save);
    }
}

#[derive(Deserialize)]
struct StartPayload {
    mode: Option<String>,
    pc_count: Option<usize>,
    mobile_count: Option<usize>,
    speed: Option<String>,
    notify: Option<bool>,
    background_mode: Option<bool>,
}

#[derive(Deserialize)]
struct KeywordsPayload {
    keywords: String,
}

#[derive(Deserialize)]
struct AutostartPayload {
    enabled: bool,
}

fn speed_wait_range(speed: &str) -> (u64, u64) {
    match speed {
        "fast" => (2500, 4500),
        "safe" => (7000, 12000),
        _ => (4000, 8000),
    }
}

fn send_windows_notification(title: &str, body: &str) {
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let t = title.replace('\'', "''");
    let b = body.replace('\'', "''");
    let ps = format!(
        "Add-Type -AssemblyName System.Windows.Forms; Add-Type -AssemblyName System.Drawing; \
         $n = New-Object System.Windows.Forms.NotifyIcon; \
         $n.Icon = [System.Drawing.SystemIcons]::Information; \
         $n.BalloonTipTitle = '{t}'; \
         $n.BalloonTipText = '{b}'; \
         $n.Visible = $true; \
         $n.ShowBalloonTip(6000); \
         Start-Sleep -Milliseconds 6500; \
         $n.Dispose()"
    );
    thread::spawn(move || {
        let _ = Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    });
}

fn is_autostart_enabled() -> bool {
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    Command::new("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
            "/v",
            "BingAutoSearch",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn set_autostart_enabled(enabled: bool) -> Result<(), String> {
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    if enabled {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let val = format!("\"{}\"", exe.display());
        let out = Command::new("reg")
            .args([
                "add",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "BingAutoSearch",
                "/t",
                "REG_SZ",
                "/d",
                &val,
                "/f",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err("Không thể ghi Registry khởi động cùng Windows.".to_string());
        }
    } else {
        let _ = Command::new("reg")
            .args([
                "delete",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "BingAutoSearch",
                "/f",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    }
    Ok(())
}

fn perform_bing_search(client: &mut CdpClient, query: &str, stop: &AtomicBool) -> Result<(), String> {
    let _ = client.eval("window.scrollTo(0, 0)");
    let clicked = client.click_selector("#sb_form_q, textarea[name='q'], input[name='q']")?;
    if !clicked {
        return Err("Không tìm thấy ô tìm kiếm Bing.".to_string());
    }
    thread::sleep(Duration::from_millis(120));
    client.clear_and_type(query, stop)?;
    if stop.load(Ordering::Relaxed) {
        return Ok(());
    }

    let before_url = client.current_url();
    thread::sleep(Duration::from_millis(250));
    client.press_enter()?;

    let deadline = Instant::now() + Duration::from_secs(12);
    let fallback_at = Instant::now() + Duration::from_millis(2200);
    let mut fallback_tried = false;
    while Instant::now() < deadline {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        if client.current_url() != before_url {
            break;
        }
        if !fallback_tried && Instant::now() >= fallback_at {
            fallback_tried = true;
            if !client
                .click_selector("#sb_form_go, button[type='submit'], #sb_search")
                .unwrap_or(false)
            {
                let _ = client.eval(
                    "(() => { const f = document.querySelector('#sb_form, form[action*=\"/search\"]'); if (f) { if (f.requestSubmit) f.requestSubmit(); else f.submit(); } })()",
                );
            }
        }
        thread::sleep(Duration::from_millis(200));
    }
    client.wait_ready(Duration::from_secs(10));
    thread::sleep(Duration::from_millis(1000));
    client.scroll_wheel(rand::thread_rng().gen_range(240.0..560.0));
    Ok(())
}

fn harvest_pc_cookies(ctx: &Arc<AppContext>) -> Vec<serde_json::Value> {
    if !ctx.profile_dir.exists() {
        return Vec::new();
    }
    let Ok(session) = BrowserSession::launch(&ctx.profile_dir, false, true) else {
        return Vec::new();
    };
    let Ok((_id, mut client)) = session.connect_first_page() else {
        return Vec::new();
    };
    client.export_microsoft_cookies()
}

fn run_search_phase(
    ctx: &Arc<AppContext>,
    mobile: bool,
    background: bool,
    count: usize,
    custom_keywords: &[String],
    trending_keywords: &[String],
    used_queries: &mut HashSet<String>,
    completed_steps: &mut usize,
    total_steps: usize,
    wait_range_ms: (u64, u64),
) -> Result<(), String> {
    let label = if mobile { "Mobile" } else { "PC" };
    ctx.set_status(Some(format!("Đang search {label} (0/{count})...")), None, None);
    ctx.log(format!("Bắt đầu Search {label} ({count} lượt)"));

    let target_profile = if mobile && cdp::find_chrome_exe().is_some() {
        &ctx.mobile_profile_dir
    } else {
        &ctx.profile_dir
    };

    let mut session = BrowserSession::launch(target_profile, mobile, background)?;
    let (_id, mut client) = session.connect_first_page()?;
    if mobile {
        client.apply_mobile_emulation(session.is_chrome)?;
        if session.is_chrome && !client.has_bing_auth_cookie() {
            ctx.log("Đang đồng bộ đăng nhập Microsoft sang Bing Mobile...");
            let cookies = harvest_pc_cookies(ctx);
            if !cookies.is_empty() {
                client.import_cookies(&cookies);
            }
            let _ = client.navigate(BING_SIGNIN_URL);
            thread::sleep(Duration::from_secs(3));

            if is_login_page(&client.current_url()) || !client.has_bing_auth_cookie() {
                if background {
                    drop(client);
                    drop(session);
                    session = BrowserSession::launch(target_profile, true, false)?;
                    let (_id2, mut c2) = session.connect_first_page()?;
                    c2.apply_mobile_emulation(session.is_chrome)?;
                    if !cookies.is_empty() {
                        c2.import_cookies(&cookies);
                    }
                    let _ = c2.navigate(BING_SIGNIN_URL);
                    client = c2;
                }
                ctx.set_status(Some("Chờ đăng nhập Bing Mobile (1 lần)...".to_string()), None, None);
                ctx.log("Hãy đăng nhập Microsoft trên cửa sổ Chrome vừa mở (chỉ cần 1 lần để gắn phiên Bing)...");
                while session.is_alive() && !ctx.stop_flag.load(Ordering::Relaxed) {
                    let u = client.current_url();
                    if !is_login_page(&u) && u.to_lowercase().contains("bing.com") && client.has_bing_auth_cookie() {
                        thread::sleep(Duration::from_millis(1500));
                        break;
                    }
                    thread::sleep(Duration::from_millis(500));
                }
                if ctx.stop_flag.load(Ordering::Relaxed) {
                    return Ok(());
                }
                if !session.is_alive() || !client.has_bing_auth_cookie() {
                    return Err("Đã đóng trình duyệt trước khi đăng nhập Bing Mobile xong.".to_string());
                }
            }
        }
    }
    client.navigate(BING_URL)?;
    thread::sleep(Duration::from_millis(1500));
    if mobile {
        let is_mobile_ctx = client
            .eval("navigator.maxTouchPoints > 0 && /Android|Mobile/i.test(navigator.userAgent)")
            .ok()
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !is_mobile_ctx {
            let _ = client.apply_mobile_emulation(session.is_chrome);
            let _ = client.navigate(BING_URL);
            thread::sleep(Duration::from_millis(1500));
        }
    }
    let _ = client.click_selector("#bnp_btn_accept");

    let mut rng = rand::thread_rng();
    for idx in 1..=count {
        if ctx.stop_flag.load(Ordering::Relaxed) {
            break;
        }
        let query = generate_random_query(custom_keywords, trending_keywords, used_queries);
        if let Err(err) = perform_bing_search(&mut client, &query, &ctx.stop_flag) {
            ctx.log(format!("Lỗi ở lượt {idx} ({err}), tải lại Bing..."));
            let _ = client.navigate(BING_URL);
            let _ = perform_bing_search(&mut client, &query, &ctx.stop_flag);
        }

        if ctx.stop_flag.load(Ordering::Relaxed) {
            break;
        }

        if let Some(pts) = extract_points_from_bing(&mut client) {
            ctx.set_points(&pts);
        }

        *completed_steps += 1;
        let pct = (*completed_steps as f64 / total_steps.max(1) as f64) * 100.0;
        let rem = total_steps.saturating_sub(*completed_steps);
        let avg_step_ms = (wait_range_ms.0 + wait_range_ms.1) / 2 + 2800;
        ctx.set_eta(if rem > 0 {
            Some(((rem as u64) * avg_step_ms) / 1000)
        } else {
            None
        });
        ctx.log(format!("[{label} {idx}/{count}] {query}"));
        ctx.set_status(Some(format!("Search {label} ({idx}/{count})")), Some(pct), None);

        if idx < count {
            let wait_ms = rng.gen_range(wait_range_ms.0..wait_range_ms.1);
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(wait_ms) {
                if ctx.stop_flag.load(Ordering::Relaxed) {
                    break;
                }
                thread::sleep(Duration::from_millis(200));
            }
        }
    }
    Ok(())
}

fn run_worker(
    ctx: Arc<AppContext>,
    mode: String,
    pc_count: usize,
    mobile_count: usize,
    speed: String,
    notify: bool,
    background: bool,
) {
    let wait_range_ms = speed_wait_range(&speed);
    ctx.stop_flag.store(false, Ordering::Relaxed);
    let custom_keywords = load_custom_keywords(&ctx.keywords_file);
    let used_file = ctx.app_dir.join("used_keywords.txt");
    let mut used_queries = load_used_keywords(&used_file);
    let trending_keywords = if (mode == "search" || mode == "full") && (pc_count + mobile_count) > 0 {
        ctx.log("Đang tải từ khóa xu hướng hôm nay...");
        let t = fetch_daily_trending_keywords();
        if !t.is_empty() {
            ctx.log(format!("Đã tải {} từ khóa mới theo xu hướng hôm nay.", t.len()));
        }
        t
    } else {
        Vec::new()
    };

    let mut total_steps = 0usize;
    if mode == "search" || mode == "full" {
        total_steps += pc_count + mobile_count;
    }
    if mode == "full" {
        total_steps += 1;
    }

    if total_steps == 0 {
        ctx.set_status(Some("Sẵn sàng".to_string()), Some(0.0), Some(false));
        ctx.log("Vui lòng nhập ít nhất 1 lượt Search PC hoặc Mobile.");
        return;
    }

    let mut completed_steps = 0usize;
    let avg_step_ms = (wait_range_ms.0 + wait_range_ms.1) / 2 + 2800;
    ctx.set_eta(Some(((total_steps as u64) * avg_step_ms) / 1000));
    let res: Result<Option<(String, Option<u64>)>, String> = (|| {
        if (mode == "search" || mode == "full") && pc_count > 0 && !ctx.stop_flag.load(Ordering::Relaxed) {
            run_search_phase(
                &ctx,
                false,
                background,
                pc_count,
                &custom_keywords,
                &trending_keywords,
                &mut used_queries,
                &mut completed_steps,
                total_steps,
                wait_range_ms,
            )?;
        }

        if (mode == "search" || mode == "full") && mobile_count > 0 && !ctx.stop_flag.load(Ordering::Relaxed) {
            run_search_phase(
                &ctx,
                true,
                background,
                mobile_count,
                &custom_keywords,
                &trending_keywords,
                &mut used_queries,
                &mut completed_steps,
                total_steps,
                wait_range_ms,
            )?;
        }

        if mode == "full" && !ctx.stop_flag.load(Ordering::Relaxed) {
            ctx.set_eta(None);
            ctx.set_status(Some("Đang kiểm tra nhiệm vụ Rewards...".to_string()), None, None);
            ctx.log("Mở Microsoft Rewards để kiểm tra Daily Set / Earn / Quests...");
            let session = BrowserSession::launch(&ctx.profile_dir, false, background)?;
            let (main_id, mut client) = session.connect_first_page()?;
            let (done_count, name) = run_rewards_tasks(&session, &main_id, &mut client, &ctx.stop_flag, &|m| {
                ctx.log(m);
            });
            if !name.is_empty() {
                ctx.set_account_name(&name);
            }
            if let Some(pts) = extract_points_from_rewards(&mut client) {
                ctx.set_points(&pts);
            }
            ctx.log(format!("Đã xử lý xong {done_count} nhiệm vụ Rewards."));
        }
        ctx.set_eta(None);
        if ctx.stop_flag.load(Ordering::Relaxed) {
            ctx.set_status(Some("Đang dừng & cập nhật xu...".to_string()), None, None);
        } else {
            ctx.set_status(Some("Đang cập nhật thống kê xu...".to_string()), None, None);
        }
        let mut synced_summary: Option<(String, Option<u64>)> = None;
        if let Ok((pts, today_pts)) = sync_earn_points(&ctx) {
            if let Some(t) = today_pts {
                ctx.log(format!("Thống kê: {pts} pts (Hôm nay +{t} xu)"));
            } else {
                ctx.log(format!("Thống kê: {pts} pts"));
            }
            synced_summary = Some((pts, today_pts));
        }
        Ok(synced_summary)
    })();

    save_used_keywords(&used_file, &used_queries);

    match res {
        Err(err) => {
            ctx.set_status(Some("Có lỗi xảy ra".to_string()), None, Some(false));
            ctx.log(format!("Lỗi: {err}"));
        }
        Ok(_) if ctx.stop_flag.load(Ordering::Relaxed) => {
            ctx.set_status(Some("Đã dừng".to_string()), None, Some(false));
            ctx.log("Đã dừng bởi người dùng.");
        }
        Ok(summary) => {
            ctx.set_status(Some("Hoàn thành!".to_string()), Some(100.0), Some(false));
            ctx.log("Hoàn thành tất cả tác vụ!");
            if notify {
                let msg = match summary {
                    Some((pts, Some(t))) => format!("Hoàn thành! Hôm nay +{t} xu • Tổng: {pts} pts"),
                    Some((pts, None)) => format!("Hoàn thành! Tổng: {pts} pts"),
                    None => "Hoàn thành tất cả tác vụ!".to_string(),
                };
                send_windows_notification("Bing Auto Search", &msg);
            }
        }
    }
}

fn run_login_worker(ctx: Arc<AppContext>) {
    ctx.stop_flag.store(false, Ordering::Relaxed);
    ctx.set_status(Some("Đang mở trình duyệt đăng nhập...".to_string()), Some(0.0), Some(true));
    ctx.log("Mở Edge để kiểm tra / đăng nhập tài khoản Microsoft...");

    let res: Result<bool, String> = (|| {
        let mut session = BrowserSession::launch(&ctx.profile_dir, false, false)?;
        let (_id, mut client) = session.connect_first_page()?;
        client.navigate(REWARDS_DASHBOARD_URL)?;
        thread::sleep(Duration::from_secs(2));

        if !is_login_page(&client.current_url()) {
            let name = extract_account_name(&mut client);
            if !name.is_empty() {
                ctx.set_account_name(&name);
                ctx.log(format!("Đã đăng nhập sẵn: {name}"));
            } else {
                ctx.log("Tài khoản Microsoft đã đăng nhập sẵn!");
            }
            if let Some(pts) = extract_points_from_rewards(&mut client) {
                ctx.set_points(&pts);
            }
            return Ok(true);
        } else {
            ctx.set_status(Some("Chờ bạn đăng nhập Microsoft...".to_string()), None, None);
            let mut logged_in = false;
            while session.is_alive() && !ctx.stop_flag.load(Ordering::Relaxed) {
                let url = client.current_url();
                if !is_login_page(&url) && url.to_lowercase().contains("rewards.bing.com") {
                    thread::sleep(Duration::from_secs(2));
                    let name = extract_account_name(&mut client);
                    if !name.is_empty() {
                        ctx.set_account_name(&name);
                        ctx.log(format!("Đăng nhập thành công: {name}"));
                    } else {
                        ctx.log("Đăng nhập thành công! Đã lưu phiên tài khoản.");
                    }
                    if let Some(pts) = extract_points_from_rewards(&mut client) {
                        ctx.set_points(&pts);
                    }
                    logged_in = true;
                    break;
                }
                thread::sleep(Duration::from_millis(500));
            }
            return Ok(logged_in);
        }
    })();

    match res {
        Err(err) => {
            ctx.set_status(Some("Lỗi đăng nhập".to_string()), None, Some(false));
            ctx.log(format!("Lỗi: {err}"));
        }
        Ok(false) => {
            ctx.set_status(Some("Chưa đăng nhập".to_string()), Some(0.0), Some(false));
            ctx.log("Đã đóng trình duyệt trước khi đăng nhập xong.");
        }
        Ok(true) => {
            ctx.set_status(Some("Đã lưu tài khoản".to_string()), Some(100.0), Some(false));
        }
    }
}

fn sync_earn_points(ctx: &Arc<AppContext>) -> Result<(String, Option<u64>), String> {
    let background = ctx.get_settings().background_mode;
    let session = BrowserSession::launch(&ctx.profile_dir, false, background)?;
    let (_id, mut client) = session.connect_first_page()?;
    let _ = client.navigate(REWARDS_EARN_URL);
    thread::sleep(Duration::from_secs(3));
    let url = client.current_url();
    if is_login_page(&url) {
        return Err("Chưa đăng nhập tài khoản Microsoft.".to_string());
    }
    let name = extract_account_name(&mut client);
    if !name.is_empty() {
        ctx.set_account_name(&name);
    }
    let today_pts = extract_today_points_from_rewards(&mut client);
    if let Some(pts) = extract_points_from_rewards(&mut client) {
        ctx.set_points_with_today(&pts, today_pts);
        Ok((pts, today_pts))
    } else {
        Err("Không đọc được số xu từ Microsoft Rewards.".to_string())
    }
}

fn run_sync_points_worker(ctx: Arc<AppContext>) {
    ctx.stop_flag.store(false, Ordering::Relaxed);
    ctx.set_status(Some("Đang đồng bộ số xu...".to_string()), Some(30.0), Some(true));

    match sync_earn_points(&ctx) {
        Ok((pts, today_pts)) => {
            if let Some(t) = today_pts {
                ctx.log(format!("Đã đồng bộ xu: {pts} pts (Hôm nay +{t} xu)"));
            } else {
                ctx.log(format!("Đã đồng bộ xu hôm nay: {pts} pts"));
            }
            ctx.set_status(Some("Đã đồng bộ số xu".to_string()), Some(100.0), Some(false));
        }
        Err(err) => {
            ctx.set_status(Some("Chưa đồng bộ được xu".to_string()), Some(0.0), Some(false));
            ctx.log(format!("Đồng bộ xu: {err}"));
        }
    }
}

fn resolve_app_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn json_response(val: serde_json::Value, status: u16) -> Response<std::io::Cursor<Vec<u8>>> {
    let bytes = val.to_string().into_bytes();
    Response::from_data(bytes)
        .with_status_code(StatusCode(status))
        .with_header(Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap())
}

fn main() {
    let Some(browser_exe) = find_browser_exe() else {
        return;
    };

    let app_dir = resolve_app_dir();
    let ctx = AppContext::new(app_dir.clone());
    record_app_open_async(&ctx.profile_dir);

    {
        let ctx_upd = Arc::clone(&ctx);
        thread::spawn(move || {
            if let Some(info) = fetch_latest_update() {
                ctx_upd.state.lock().unwrap().update = Some(info.clone());
                let is_running = ctx_upd.state.lock().unwrap().running;
                if !is_running
                    && ctx_upd
                        .updating
                        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                        .is_ok()
                {
                    if let Ok(exe) = std::env::current_exe() {
                        ctx_upd.set_status(Some(format!("Đang tự cập nhật {}...", info.tag)), None, None);
                        ctx_upd.log(format!("Phát hiện bản mới {}, đang tự động cập nhật...", info.tag));
                        if let Ok(new_exe) = download_update(&info, &exe) {
                            let still_idle = {
                                let s = ctx_upd.state.lock().unwrap();
                                !s.running
                            };
                            if still_idle {
                                if apply_update_script(&new_exe, &exe).is_ok() {
                                    ctx_upd.set_status(Some("Đang khởi động lại bản mới...".to_string()), Some(100.0), None);
                                    ctx_upd.should_exit.store(true, Ordering::Relaxed);
                                    thread::sleep(Duration::from_millis(900));
                                    std::process::exit(0);
                                }
                                let _ = fs::remove_file(&new_exe);
                            } else {
                                let _ = fs::remove_file(&new_exe);
                            }
                        } else {
                            let mut s = ctx_upd.state.lock().unwrap();
                            if !s.running {
                                s.phase = "Sẵn sàng".to_string();
                            }
                        }
                    }
                    ctx_upd.updating.store(false, Ordering::SeqCst);
                }
            }
        });
    }

    {
        let ctx_sched = Arc::clone(&ctx);
        thread::spawn(move || loop {
            thread::sleep(Duration::from_secs(15));
            if ctx_sched.should_exit.load(Ordering::Relaxed) {
                break;
            }
            let trigger_settings = {
                let mut s = ctx_sched.state.lock().unwrap();
                if s.settings.schedule_enabled && !s.running && !s.settings.schedule_time.is_empty() {
                    let today = local_date_string();
                    let now_hhmm = local_hhmm_string();
                    if now_hhmm >= s.settings.schedule_time && s.settings.schedule_last_date != today {
                        s.running = true;
                        s.phase = "Hẹn giờ: Đang khởi động...".to_string();
                        s.progress = 0.0;
                        s.logs.clear();
                        s.settings.schedule_last_date = today;
                        let cloned = s.settings.clone();
                        save_settings(&ctx_sched.settings_file, &cloned);
                        Some(cloned)
                    } else {
                        None
                    }
                } else {
                    None
                }
            };
            if let Some(settings) = trigger_settings {
                ctx_sched.log(format!("Tự động chạy theo lịch hẹn ({})...", settings.schedule_time));
                let pc = if settings.pc_enabled { settings.pc_count } else { 0 };
                let mob = if settings.mobile_enabled { settings.mobile_count } else { 0 };
                run_worker(
                    Arc::clone(&ctx_sched),
                    settings.schedule_mode,
                    pc,
                    mob,
                    settings.speed,
                    settings.notify,
                    settings.background_mode,
                );
            }
        });
    }

    let server = Server::http("127.0.0.1:0").expect("Failed to bind local UI port");
    let port = server.server_addr().to_ip().map(|a| a.port()).unwrap_or(0);

    let ctx_srv = Arc::clone(&ctx);
    thread::spawn(move || {
        for mut req in server.incoming_requests() {
            let url = req.url().to_string();
            match (req.method(), url.as_str()) {
                (&Method::Get, "/") => {
                    let resp = Response::from_data(UI_HTML.as_bytes().to_vec())
                        .with_header(Header::from_bytes("Content-Type", "text/html; charset=utf-8").unwrap());
                    let _ = req.respond(resp);
                }
                (&Method::Get, "/arc-chart.js") => {
                    let resp = Response::from_data(ARC_CHART_JS.as_bytes().to_vec())
                        .with_header(Header::from_bytes("Content-Type", "application/javascript; charset=utf-8").unwrap());
                    let _ = req.respond(resp);
                }
                (&Method::Get, "/arc-chart.css") => {
                    let resp = Response::from_data(ARC_CHART_CSS.as_bytes().to_vec())
                        .with_header(Header::from_bytes("Content-Type", "text/css; charset=utf-8").unwrap());
                    let _ = req.respond(resp);
                }
                (&Method::Get, "/favicon.ico") | (&Method::Get, "/favicon.png") => {
                    let resp = Response::from_data(FAVICON_PNG.to_vec())
                        .with_header(Header::from_bytes("Content-Type", "image/png").unwrap())
                        .with_header(
                            Header::from_bytes("Cache-Control", "public, max-age=86400").unwrap(),
                        );
                    let _ = req.respond(resp);
                }
                (&Method::Get, "/api/state") => {
                    let snap = serde_json::to_value(ctx_srv.snapshot()).unwrap_or(json!({}));
                    let _ = req.respond(json_response(snap, 200));
                }
                (&Method::Post, "/api/start") => {
                    let mut body = String::new();
                    let _ = req.as_reader().read_to_string(&mut body);
                    {
                        let mut s = ctx_srv.state.lock().unwrap();
                        if s.running {
                            drop(s);
                            let _ = req.respond(json_response(json!({"ok": false}), 200));
                            continue;
                        }
                        s.running = true;
                        s.phase = "Đang khởi động...".to_string();
                        s.progress = 0.0;
                        s.logs.clear();
                    }
                    let payload: StartPayload = serde_json::from_str(&body).unwrap_or(StartPayload {
                        mode: Some("search".to_string()),
                        pc_count: Some(33),
                        mobile_count: Some(23),
                        speed: Some("normal".to_string()),
                        notify: Some(true),
                        background_mode: None,
                    });
                    let mode = payload.mode.unwrap_or_else(|| "search".to_string());
                    let pc = payload.pc_count.unwrap_or(33);
                    let mob = payload.mobile_count.unwrap_or(23);
                    let speed = payload.speed.unwrap_or_else(|| "normal".to_string());
                    let notify = payload.notify.unwrap_or(true);
                    let background = payload
                        .background_mode
                        .unwrap_or_else(|| ctx_srv.get_settings().background_mode);

                    let ctx_w = Arc::clone(&ctx_srv);
                    thread::spawn(move || run_worker(ctx_w, mode, pc, mob, speed, notify, background));
                    let _ = req.respond(json_response(json!({"ok": true}), 200));
                }
                (&Method::Get, "/api/settings") => {
                    let val = serde_json::to_value(ctx_srv.get_settings()).unwrap_or(json!({}));
                    let _ = req.respond(json_response(val, 200));
                }
                (&Method::Post, "/api/settings") => {
                    let mut body = String::new();
                    let _ = req.as_reader().read_to_string(&mut body);
                    if let Ok(payload) = serde_json::from_str::<AppSettings>(&body) {
                        ctx_srv.update_settings(payload);
                        let _ = req.respond(json_response(json!({"ok": true}), 200));
                    } else {
                        let _ = req.respond(json_response(json!({"ok": false}), 400));
                    }
                }
                (&Method::Get, "/api/keywords") => {
                    let content = fs::read_to_string(&ctx_srv.keywords_file).unwrap_or_default();
                    let _ = req.respond(json_response(json!({"keywords": content}), 200));
                }
                (&Method::Post, "/api/keywords") => {
                    let mut body = String::new();
                    let _ = req.as_reader().read_to_string(&mut body);
                    if let Ok(payload) = serde_json::from_str::<KeywordsPayload>(&body) {
                        let cleaned = payload.keywords.replace("\r\n", "\n");
                        let count = cleaned
                            .lines()
                            .map(str::trim)
                            .filter(|l| !l.is_empty() && !l.starts_with('#'))
                            .count();
                        if cleaned.trim().is_empty() {
                            let _ = fs::remove_file(&ctx_srv.keywords_file);
                        } else {
                            let _ = fs::write(&ctx_srv.keywords_file, cleaned);
                        }
                        let _ = req.respond(json_response(json!({"ok": true, "count": count}), 200));
                    } else {
                        let _ = req.respond(json_response(json!({"ok": false}), 400));
                    }
                }
                (&Method::Get, "/api/autostart") => {
                    let _ = req.respond(json_response(json!({"enabled": is_autostart_enabled()}), 200));
                }
                (&Method::Post, "/api/autostart") => {
                    let mut body = String::new();
                    let _ = req.as_reader().read_to_string(&mut body);
                    if let Ok(payload) = serde_json::from_str::<AutostartPayload>(&body) {
                        match set_autostart_enabled(payload.enabled) {
                            Ok(()) => {
                                let _ = req.respond(json_response(json!({"ok": true, "enabled": payload.enabled}), 200));
                            }
                            Err(err) => {
                                let _ = req.respond(json_response(json!({"ok": false, "error": err}), 500));
                            }
                        }
                    } else {
                        let _ = req.respond(json_response(json!({"ok": false}), 400));
                    }
                }
                (&Method::Post, "/api/stop") => {
                    ctx_srv.stop_flag.store(true, Ordering::Relaxed);
                    ctx_srv.set_status(Some("Đang dừng...".to_string()), None, None);
                    let _ = req.respond(json_response(json!({"ok": true}), 200));
                }
                (&Method::Post, "/api/login") => {
                    {
                        let mut s = ctx_srv.state.lock().unwrap();
                        if s.running {
                            drop(s);
                            let _ = req.respond(json_response(json!({"ok": false}), 200));
                            continue;
                        }
                        s.running = true;
                    }
                    let ctx_w = Arc::clone(&ctx_srv);
                    thread::spawn(move || run_login_worker(ctx_w));
                    let _ = req.respond(json_response(json!({"ok": true}), 200));
                }
                (&Method::Post, "/api/sync-points") => {
                    {
                        let mut s = ctx_srv.state.lock().unwrap();
                        if s.running {
                            drop(s);
                            let _ = req.respond(json_response(json!({"ok": false}), 200));
                            continue;
                        }
                        s.running = true;
                    }
                    let ctx_w = Arc::clone(&ctx_srv);
                    thread::spawn(move || run_sync_points_worker(ctx_w));
                    let _ = req.respond(json_response(json!({"ok": true}), 200));
                }
                (&Method::Post, "/api/update") => {
                    let info = ctx_srv.state.lock().unwrap().update.clone();
                    if let (Some(u), Ok(exe)) = (info, std::env::current_exe()) {
                        if ctx_srv
                            .updating
                            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                            .is_ok()
                        {
                            if let Ok(new_exe) = download_update(&u, &exe) {
                                if apply_update_script(&new_exe, &exe).is_ok() {
                                    ctx_srv.stop_flag.store(true, Ordering::Relaxed);
                                    let _ = req.respond(json_response(json!({"ok": true}), 200));
                                    ctx_srv.should_exit.store(true, Ordering::Relaxed);
                                    thread::sleep(Duration::from_millis(300));
                                    std::process::exit(0);
                                }
                                let _ = fs::remove_file(&new_exe);
                            }
                            ctx_srv.updating.store(false, Ordering::SeqCst);
                        }
                    }
                    let _ = req.respond(json_response(json!({"ok": false}), 200));
                }
                (&Method::Post, "/api/uninstall") => {
                    ctx_srv.stop_flag.store(true, Ordering::Relaxed);
                    if let Ok(exe) = std::env::current_exe() {
                        schedule_self_uninstall(&ctx_srv.app_dir, &exe);
                        let _ = req.respond(json_response(json!({"ok": true}), 200));
                        ctx_srv.should_exit.store(true, Ordering::Relaxed);
                        thread::sleep(Duration::from_millis(300));
                        std::process::exit(0);
                    }
                    let _ = req.respond(json_response(json!({"ok": false}), 200));
                }
                _ => {
                    let _ = req.respond(Response::empty(StatusCode(404)));
                }
            }
        }
    });

    // Clean up any stale UI profile folders from previous runs
    let _ = fs::remove_dir_all(app_dir.join(".ui_profile"));
    let _ = fs::remove_dir_all(std::env::temp_dir().join("bing_auto_search_ui_profile"));
    if let Ok(entries) = fs::read_dir(std::env::temp_dir()) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name.to_string_lossy().starts_with("bing_ui_") {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }

    // Unique per-process UI profile prevents Edge from handing off to a stale background process
    // and exiting child.wait() early before the window closes.
    let ui_profile = std::env::temp_dir().join(format!("bing_ui_{}", std::process::id()));
    let _ = fs::create_dir_all(&ui_profile);

    if let Ok(mut child) = Command::new(&browser_exe)
        .arg(format!("--app=http://127.0.0.1:{port}"))
        .arg(format!("--user-data-dir={}", ui_profile.display()))
        .arg("--disk-cache-size=1048576")
        .arg("--window-size=510,660")
        .arg("--no-first-run")
        .arg("--disable-sync")
        .arg("--disable-background-mode")
        .arg("--disable-features=Translate")
        .arg("--disable-extensions")
        .arg("--disable-component-update")
        .arg("--disable-default-apps")
        .spawn()
    {
        let _ = child.wait();
    }

    ctx.stop_flag.store(true, Ordering::Relaxed);
    let _ = fs::remove_dir_all(&ui_profile);
}

fn schedule_self_uninstall(app_dir: &Path, exe: &Path) {
    let _ = set_autostart_enabled(false);
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let dir_s = app_dir.to_string_lossy().replace('\'', "''");
    let exe_s = exe.to_string_lossy().replace('\'', "''");
    let script = format!(
        "Start-Sleep -Seconds 2; \
         Remove-Item -LiteralPath '{exe}' -Force -ErrorAction SilentlyContinue; \
         Remove-Item -LiteralPath '{dir}\\BingAutoSearch.exe.old' -Force -ErrorAction SilentlyContinue; \
         Remove-Item -LiteralPath '{dir}\\browser_profile' -Recurse -Force -ErrorAction SilentlyContinue; \
         Remove-Item -LiteralPath '{dir}\\mobile_profile' -Recurse -Force -ErrorAction SilentlyContinue; \
         Remove-Item -LiteralPath '{dir}\\.ui_profile' -Recurse -Force -ErrorAction SilentlyContinue; \
         Remove-Item -LiteralPath '{dir}\\keywords.txt' -Force -ErrorAction SilentlyContinue; \
         Remove-Item -LiteralPath '{dir}\\used_keywords.txt' -Force -ErrorAction SilentlyContinue; \
         Remove-Item -LiteralPath '{dir}\\points_history.json' -Force -ErrorAction SilentlyContinue; \
         Remove-Item -LiteralPath '{dir}\\settings.json' -Force -ErrorAction SilentlyContinue; \
         Remove-Item -Path \"$env:TEMP\\bing_ui_*\" -Recurse -Force -ErrorAction SilentlyContinue; \
         Remove-Item -Path \"$env:TEMP\\bing_auto_search_ui_profile\" -Recurse -Force -ErrorAction SilentlyContinue; \
         Remove-Item -LiteralPath ([Environment]::GetFolderPath('Desktop') + '\\Bing Auto Search.lnk') -Force -ErrorAction SilentlyContinue; \
         Remove-Item -LiteralPath ([Environment]::GetFolderPath('Programs') + '\\Bing Auto Search.lnk') -Force -ErrorAction SilentlyContinue",
        exe = exe_s,
        dir = dir_s
    );
    let _ = Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_hhmm_pads_and_falls_back() {
        assert_eq!(normalize_hhmm("8:5"), "08:05");
        assert_eq!(normalize_hhmm("23:59"), "23:59");
        assert_eq!(normalize_hhmm("bad"), "08:00");
        assert_eq!(normalize_hhmm("25:00"), "08:00");
    }
}
