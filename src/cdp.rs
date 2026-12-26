use rand::Rng;
use serde::Deserialize;
use serde_json::{json, Value};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{connect, Message, WebSocket};

const MOBILE_CHROME_UA: &str = "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/135.0.0.0 Mobile Safari/537.36";
const MOBILE_EDGE_UA: &str = "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/135.0.0.0 Mobile Safari/537.36 EdgA/135.0.3179.98";

pub fn find_chrome_exe() -> Option<String> {
    let mut candidates = vec![
        r"C:\Program Files\Google\Chrome\Application\chrome.exe".to_string(),
        r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe".to_string(),
    ];
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        candidates.push(format!(r"{local}\Google\Chrome\Application\chrome.exe"));
    }
    candidates.into_iter().find(|p| Path::new(p).exists())
}

pub fn find_browser_exe() -> Option<String> {
    let candidates = [
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    ];
    candidates
        .into_iter()
        .find(|p| Path::new(p).exists())
        .map(String::from)
}

fn free_port() -> Result<u16, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    Ok(listener.local_addr().map_err(|e| e.to_string())?.port())
}

#[derive(Deserialize, Clone)]
pub struct CdpTarget {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(rename = "webSocketDebuggerUrl")]
    pub ws_url: Option<String>,
}

pub struct CdpClient {
    ws: WebSocket<MaybeTlsStream<TcpStream>>,
    next_id: u64,
}

impl CdpClient {
    pub fn connect_ws(ws_url: &str) -> Result<Self, String> {
        let (mut ws, _) = connect(ws_url).map_err(|e| format!("CDP connect error: {e}"))?;
        if let MaybeTlsStream::Plain(stream) = ws.get_mut() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
        }
        Ok(Self { ws, next_id: 1 })
    }

    pub fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let payload = json!({
            "id": id,
            "method": method,
            "params": params,
        });
        self.ws
            .send(Message::Text(payload.to_string()))
            .map_err(|e| format!("CDP send error: {e}"))?;

        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            let msg = self
                .ws
                .read()
                .map_err(|e| format!("CDP read error: {e}"))?;
            if let Message::Text(txt) = msg {
                if let Ok(val) = serde_json::from_str::<Value>(&txt) {
                    if val.get("id").and_then(|v| v.as_u64()) == Some(id) {
                        if let Some(err) = val.get("error") {
                            return Err(format!("CDP {method} error: {err}"));
                        }
                        return Ok(val.get("result").cloned().unwrap_or(Value::Null));
                    }
                }
            }
        }
        Err(format!("CDP timeout waiting for {method}"))
    }

    pub fn navigate(&mut self, url: &str) -> Result<(), String> {
        let _ = self.call("Page.enable", json!({}));
        self.call("Page.navigate", json!({ "url": url }))?;
        self.wait_ready(Duration::from_secs(15));
        Ok(())
    }

    pub fn wait_ready(&mut self, timeout: Duration) {
        let start = Instant::now();
        while start.elapsed() < timeout {
            if let Ok(v) = self.eval("document.readyState") {
                if let Some(s) = v.as_str() {
                    if s == "interactive" || s == "complete" {
                        return;
                    }
                }
            }
            thread::sleep(Duration::from_millis(200));
        }
    }

    pub fn eval(&mut self, expression: &str) -> Result<Value, String> {
        let res = self.call(
            "Runtime.evaluate",
            json!({
                "expression": expression,
                "returnByValue": true,
                "awaitPromise": true,
            }),
        )?;
        Ok(res
            .get("result")
            .and_then(|r| r.get("value"))
            .cloned()
            .unwrap_or(Value::Null))
    }

    pub fn current_url(&mut self) -> String {
        self.eval("window.location.href")
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_default()
    }

    pub fn apply_mobile_emulation(&mut self, is_chrome: bool) -> Result<(), String> {
        self.call(
            "Emulation.setDeviceMetricsOverride",
            json!({
                "width": 412,
                "height": 915,
                "deviceScaleFactor": 2.625,
                "mobile": true,
            }),
        )?;
        let _ = self.call(
            "Emulation.setTouchEmulationEnabled",
            json!({ "enabled": true, "maxTouchPoints": 5 }),
        );
        let ua = if is_chrome { MOBILE_CHROME_UA } else { MOBILE_EDGE_UA };
        let (brands, full_list) = if is_chrome {
            (
                json!([
                    {"brand": "Google Chrome", "version": "135"},
                    {"brand": "Chromium", "version": "135"},
                    {"brand": "Not-A.Brand", "version": "8"}
                ]),
                json!([
                    {"brand": "Google Chrome", "version": "135.0.7049.111"},
                    {"brand": "Chromium", "version": "135.0.7049.111"},
                    {"brand": "Not-A.Brand", "version": "8.0.0.0"}
                ]),
            )
        } else {
            (
                json!([
                    {"brand": "Not_A Brand", "version": "8"},
                    {"brand": "Chromium", "version": "135"},
                    {"brand": "Microsoft Edge", "version": "135"}
                ]),
                json!([
                    {"brand": "Not_A Brand", "version": "8.0.0.0"},
                    {"brand": "Chromium", "version": "135.0.7049.111"},
                    {"brand": "Microsoft Edge", "version": "135.0.3179.98"}
                ]),
            )
        };
        let ua_params = json!({
            "userAgent": ua,
            "platform": "Linux armv8l",
            "userAgentMetadata": {
                "brands": brands,
                "fullVersionList": full_list,
                "platform": "Android",
                "platformVersion": "14.0.0",
                "architecture": "",
                "model": "Pixel 8",
                "mobile": true,
                "bitness": "",
                "wow64": false
            }
        });
        let _ = self.call("Network.enable", json!({}));
        let _ = self.call("Network.setUserAgentOverride", ua_params.clone());
        self.call("Emulation.setUserAgentOverride", ua_params)?;
        Ok(())
    }

    pub fn export_microsoft_cookies(&mut self) -> Vec<Value> {
        let Ok(res) = self.call("Storage.getCookies", json!({})) else {
            return Vec::new();
        };
        let Some(arr) = res.get("cookies").and_then(|v| v.as_array()) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for c in arr {
            let domain = c.get("domain").and_then(|v| v.as_str()).unwrap_or("");
            let dl = domain.to_lowercase();
            if !(dl.ends_with("bing.com")
                || dl.ends_with("live.com")
                || dl.ends_with("microsoft.com")
                || dl.ends_with("msn.com"))
            {
                continue;
            }
            let (Some(name), Some(value)) = (
                c.get("name").and_then(|v| v.as_str()),
                c.get("value").and_then(|v| v.as_str()),
            ) else {
                continue;
            };
            let mut param = if name.starts_with("__Host-") {
                let host = domain.trim_start_matches('.');
                json!({
                    "name": name,
                    "value": value,
                    "url": format!("https://{host}/"),
                    "path": "/",
                    "secure": true,
                    "httpOnly": c.get("httpOnly").and_then(|v| v.as_bool()).unwrap_or(true),
                })
            } else {
                json!({
                    "name": name,
                    "value": value,
                    "domain": domain,
                    "path": c.get("path").and_then(|v| v.as_str()).unwrap_or("/"),
                    "secure": c.get("secure").and_then(|v| v.as_bool()).unwrap_or(true),
                    "httpOnly": c.get("httpOnly").and_then(|v| v.as_bool()).unwrap_or(false),
                })
            };
            if let Some(exp) = c.get("expires").and_then(|v| v.as_f64()).filter(|&e| e > 0.0) {
                param["expires"] = json!(exp);
            }
            if let Some(ss) = c
                .get("sameSite")
                .and_then(|v| v.as_str())
                .filter(|s| matches!(*s, "Strict" | "Lax" | "None"))
            {
                param["sameSite"] = json!(ss);
            }
            out.push(param);
        }
        out
    }

    pub fn import_cookies(&mut self, cookies: &[Value]) {
        for cookie in cookies {
            let _ = self.call("Storage.setCookies", json!({ "cookies": [cookie] }));
        }
    }

    pub fn has_bing_auth_cookie(&mut self) -> bool {
        let Ok(res) = self.call("Storage.getCookies", json!({})) else {
            return false;
        };
        res.get("cookies")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter().any(|c| {
                    c.get("name").and_then(|v| v.as_str()) == Some("_U")
                        && c.get("domain")
                            .and_then(|v| v.as_str())
                            .map(|d| d.to_lowercase().ends_with("bing.com"))
                            .unwrap_or(false)
                        && !c
                            .get("value")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .is_empty()
                })
            })
            .unwrap_or(false)
    }

    pub fn click_selector(&mut self, selector: &str) -> Result<bool, String> {
        let sel_json = serde_json::to_string(selector).unwrap_or_default();
        let js = format!(
            r#"(() => {{
                const el = document.querySelector({sel_json});
                if (!el) return null;
                el.scrollIntoView({{ block: 'center' }});
                if (typeof el.focus === 'function') el.focus();
                const r = el.getBoundingClientRect();
                if (r.width === 0 || r.height === 0) {{
                    if (typeof el.click === 'function') {{
                        el.click();
                        return {{ direct: true }};
                    }}
                    return null;
                }}
                return {{ x: r.left + r.width / 2, y: r.top + r.height / 2 }};
            }})()"#
        );
        let pos = self.eval(&js)?;
        if pos.get("direct").and_then(|v| v.as_bool()) == Some(true) {
            return Ok(true);
        }
        let (Some(x), Some(y)) = (
            pos.get("x").and_then(|v| v.as_f64()),
            pos.get("y").and_then(|v| v.as_f64()),
        ) else {
            return Ok(false);
        };
        self.call(
            "Input.dispatchMouseEvent",
            json!({ "type": "mousePressed", "x": x, "y": y, "button": "left", "clickCount": 1 }),
        )?;
        thread::sleep(Duration::from_millis(40));
        self.call(
            "Input.dispatchMouseEvent",
            json!({ "type": "mouseReleased", "x": x, "y": y, "button": "left", "clickCount": 1 }),
        )?;
        Ok(true)
    }

    pub fn clear_and_type(&mut self, text: &str, stop: &AtomicBool) -> Result<(), String> {
        // Ensure search input is focused & cleared even when window is minimized/backgrounded
        let _ = self.eval(
            r##"(() => {
                let el = document.activeElement;
                if (!el || !('value' in el)) {
                    el = document.querySelector("#sb_form_q, textarea[name='q'], input[name='q']");
                    if (el && typeof el.focus === 'function') el.focus();
                }
                if (el && 'value' in el) {
                    el.value = '';
                    el.dispatchEvent(new Event('input', { bubbles: true }));
                }
            })()"##,
        );
        let mut rng = rand::thread_rng();
        for ch in text.chars() {
            if stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            let s = ch.to_string();
            self.call(
                "Input.dispatchKeyEvent",
                json!({ "type": "char", "text": s }),
            )?;
            thread::sleep(Duration::from_millis(rng.gen_range(35..95)));
        }
        Ok(())
    }

    pub fn press_enter(&mut self) -> Result<(), String> {
        self.call(
            "Input.dispatchKeyEvent",
            json!({ "type": "keyDown", "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13 }),
        )?;
        self.call(
            "Input.dispatchKeyEvent",
            json!({ "type": "keyUp", "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13 }),
        )?;
        Ok(())
    }

    pub fn scroll_wheel(&mut self, delta_y: f64) {
        let _ = self.call(
            "Input.dispatchMouseEvent",
            json!({ "type": "mouseWheel", "x": 200, "y": 300, "deltaX": 0, "deltaY": delta_y }),
        );
    }

    pub fn set_file_input(&mut self, selector: &str, file_path: &str) -> Result<bool, String> {
        let _ = self.call("DOM.enable", json!({}));
        let doc = self.call("DOM.getDocument", json!({ "depth": 1, "pierce": true }))?;
        let Some(root_id) = doc
            .get("root")
            .and_then(|r| r.get("nodeId"))
            .and_then(|v| v.as_i64())
        else {
            return Ok(false);
        };
        let q = self.call(
            "DOM.querySelector",
            json!({ "nodeId": root_id, "selector": selector }),
        )?;
        let Some(node_id) = q.get("nodeId").and_then(|v| v.as_i64()).filter(|&id| id > 0) else {
            return Ok(false);
        };
        self.call(
            "DOM.setFileInputFiles",
            json!({ "files": [file_path], "nodeId": node_id }),
        )?;
        Ok(true)
    }
}

pub struct BrowserSession {
    pub port: u16,
    pub is_chrome: bool,
    profile_dir: std::path::PathBuf,
    child: Child,
}

impl BrowserSession {
    pub fn launch(profile_dir: &Path, mobile: bool, background: bool) -> Result<Self, String> {
        // Prefer Google Chrome for Mobile Search because Microsoft Edge Desktop unconditionally
        // injects `x-client-data: {"9":"desktop"}` at the C++ URLLoader layer on *.bing.com,
        // causing Microsoft Rewards to ignore mobile searches.
        let (exe, is_chrome) = if mobile {
            if let Some(ch) = find_chrome_exe() {
                (ch, true)
            } else {
                (
                    find_browser_exe().ok_or("Không tìm thấy Microsoft Edge hoặc Chrome trên máy.")?,
                    false,
                )
            }
        } else {
            (
                find_browser_exe().ok_or("Không tìm thấy Microsoft Edge hoặc Chrome trên máy.")?,
                false,
            )
        };
        let port = free_port()?;
        let _ = std::fs::create_dir_all(profile_dir);

        let mut cmd = Command::new(&exe);
        cmd.arg(format!("--remote-debugging-port={port}"))
            .arg(format!("--user-data-dir={}", profile_dir.display()))
            .arg("--disk-cache-size=1048576")
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg("--disable-sync")
            .arg("--disable-background-timer-throttling")
            .arg("--disable-backgrounding-occluded-windows")
            .arg("--disable-renderer-backgrounding")
            .arg("--disable-features=Translate,CalculateNativeWinOcclusion");

        if background {
            cmd.arg("--window-position=-2400,-2400");
        }
        if mobile {
            let ua = if is_chrome { MOBILE_CHROME_UA } else { MOBILE_EDGE_UA };
            cmd.arg("--window-size=430,932")
                .arg(format!("--user-agent={ua}"));
        } else if background {
            cmd.arg("--window-size=1280,860");
        } else {
            cmd.arg("--start-maximized");
        }
        cmd.arg("about:blank");

        let child = cmd.spawn().map_err(|e| format!("Không mở được trình duyệt: {e}"))?;
        Ok(Self {
            port,
            is_chrome,
            profile_dir: profile_dir.to_path_buf(),
            child,
        })
    }

    pub fn list_targets(&self) -> Vec<CdpTarget> {
        let url = format!("http://127.0.0.1:{}/json/list", self.port);
        ureq::get(&url)
            .timeout(Duration::from_secs(3))
            .call()
            .ok()
            .and_then(|r| r.into_json::<Vec<CdpTarget>>().ok())
            .unwrap_or_default()
    }

    pub fn connect_first_page(&self) -> Result<(String, CdpClient), String> {
        let deadline = Instant::now() + Duration::from_secs(15);
        while Instant::now() < deadline {
            for t in self.list_targets() {
                if t.kind == "page" {
                    if let Some(ws_url) = t.ws_url {
                        if let Ok(client) = CdpClient::connect_ws(&ws_url) {
                            return Ok((t.id, client));
                        }
                    }
                }
            }
            thread::sleep(Duration::from_millis(250));
        }
        Err("Không thể kết nối tới Edge CDP (hãy đóng cửa sổ Edge profile này nếu đang mở).".to_string())
    }

    pub fn close_target(&self, target_id: &str) {
        let url = format!("http://127.0.0.1:{}/json/close/{target_id}", self.port);
        let _ = ureq::get(&url).timeout(Duration::from_secs(2)).call();
    }

    pub fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

pub fn cleanup_browser_cache(profile_dir: &Path) {
    let cache_dirs = [
        profile_dir.join("Crashpad"),
        profile_dir.join("ShaderCache"),
        profile_dir.join("GrShaderCache"),
        profile_dir.join("BrowserMetrics"),
        profile_dir.join("Snapshots"),
        profile_dir.join("Default").join("Cache"),
        profile_dir.join("Default").join("Code Cache"),
        profile_dir.join("Default").join("GPUCache"),
        profile_dir.join("Default").join("DawnWebGPUCache"),
        profile_dir.join("Default").join("EdgeCoupons"),
        profile_dir.join("Default").join("Service Worker"),
    ];
    for dir in cache_dirs {
        let _ = std::fs::remove_dir_all(dir);
    }
}

impl Drop for BrowserSession {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        cleanup_browser_cache(&self.profile_dir);
    }
}
