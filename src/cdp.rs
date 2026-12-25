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

const MOBILE_USER_AGENT: &str = "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36 EdgA/131.0.2903.86";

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

    pub fn apply_mobile_emulation(&mut self) -> Result<(), String> {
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
        self.call(
            "Emulation.setUserAgentOverride",
            json!({
                "userAgent": MOBILE_USER_AGENT,
                "platform": "Linux armv8l",
                "userAgentMetadata": {
                    "brands": [
                        {"brand": "Not_A Brand", "version": "8"},
                        {"brand": "Chromium", "version": "131"},
                        {"brand": "Microsoft Edge", "version": "131"}
                    ],
                    "fullVersionList": [
                        {"brand": "Not_A Brand", "version": "8.0.0.0"},
                        {"brand": "Chromium", "version": "131.0.6778.108"},
                        {"brand": "Microsoft Edge", "version": "131.0.2903.86"}
                    ],
                    "platform": "Android",
                    "platformVersion": "14.0.0",
                    "architecture": "",
                    "model": "Pixel 8",
                    "mobile": true,
                    "bitness": "",
                    "wow64": false
                }
            }),
        )?;
        Ok(())
    }

    pub fn click_selector(&mut self, selector: &str) -> Result<bool, String> {
        let sel_json = serde_json::to_string(selector).unwrap_or_default();
        let js = format!(
            r#"(() => {{
                const el = document.querySelector({sel_json});
                if (!el) return null;
                el.scrollIntoView({{ block: 'center' }});
                const r = el.getBoundingClientRect();
                if (r.width === 0 || r.height === 0) return null;
                return {{ x: r.left + r.width / 2, y: r.top + r.height / 2 }};
            }})()"#
        );
        let pos = self.eval(&js)?;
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
        // Select all & Backspace via JS/keyboard safely
        let _ = self.eval("if (document.activeElement && 'value' in document.activeElement) { document.activeElement.value = ''; }");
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
    profile_dir: std::path::PathBuf,
    child: Child,
}

impl BrowserSession {
    pub fn launch(profile_dir: &Path, mobile: bool) -> Result<Self, String> {
        let exe = find_browser_exe().ok_or("Không tìm thấy Microsoft Edge hoặc Chrome trên máy.")?;
        let port = free_port()?;
        let _ = std::fs::create_dir_all(profile_dir);

        let mut cmd = Command::new(&exe);
        cmd.arg(format!("--remote-debugging-port={port}"))
            .arg(format!("--user-data-dir={}", profile_dir.display()))
            .arg("--disk-cache-size=1048576")
            .arg("--no-first-run")
            .arg("--disable-sync")
            .arg("--disable-features=Translate");

        if mobile {
            cmd.arg("--window-size=430,932");
        } else {
            cmd.arg("--start-maximized");
        }
        cmd.arg("about:blank");

        let child = cmd.spawn().map_err(|e| format!("Không mở được trình duyệt: {e}"))?;
        Ok(Self {
            port,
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
