use std::fs;
use std::path::Path;
use std::thread;
use uuid::Uuid;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const COUNTER_BASE_URL: &str = "https://abacus.jasoncameron.dev/hit/tungviet08-bing-auto-search";

fn hit_counter(key: &str) {
    let url = format!("{COUNTER_BASE_URL}/{key}");
    let _ = ureq::get(&url)
        .set("User-Agent", &format!("BingAutoSearch/{APP_VERSION}"))
        .timeout(std::time::Duration::from_secs(4))
        .call();
}

fn get_or_create_device_id(state_dir: &Path) -> (String, bool) {
    let id_file = state_dir.join("device_id.txt");
    if let Ok(existing) = fs::read_to_string(&id_file) {
        let trimmed = existing.trim();
        if !trimmed.is_empty() {
            return (trimmed.to_string(), false);
        }
    }
    let new_id = Uuid::new_v4().simple().to_string();
    if fs::create_dir_all(state_dir).is_ok() && fs::write(&id_file, &new_id).is_ok() {
        return (new_id, true);
    }
    (new_id, false)
}

pub fn record_app_open_async(state_dir: &Path) {
    let dir = state_dir.to_path_buf();
    thread::spawn(move || {
        let (_, is_new) = get_or_create_device_id(&dir);
        if is_new {
            hit_counter("unique-devices");
        }
        hit_counter("total-opens");
    });
}
