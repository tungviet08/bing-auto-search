use serde::Deserialize;
use std::fs::{self, File};
use std::io;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

use crate::telemetry::APP_VERSION;

const GITHUB_REPO: &str = "tungviet08/bing-auto-search";
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub tag: String,
    pub name: String,
    pub url: String,
}

#[derive(Deserialize)]
struct ReleaseAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    assets: Vec<ReleaseAsset>,
}

pub fn parse_version(v: &str) -> Vec<u32> {
    v.trim()
        .trim_start_matches(['v', 'V'])
        .split('.')
        .map(|part| {
            part.chars()
                .filter(|c| c.is_ascii_digit())
                .collect::<String>()
                .parse::<u32>()
                .unwrap_or(0)
        })
        .collect()
}

pub fn fetch_latest_update() -> Option<UpdateInfo> {
    let url = format!("https://api.github.com/repos/{GITHUB_REPO}/releases/latest");
    let resp = ureq::get(&url)
        .set("Accept", "application/vnd.github+json")
        .set("User-Agent", &format!("BingAutoSearch/{APP_VERSION}"))
        .timeout(std::time::Duration::from_secs(5))
        .call()
        .ok()?;

    let release: GithubRelease = resp.into_json().ok()?;
    if parse_version(&release.tag_name) <= parse_version(APP_VERSION) {
        return None;
    }

    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name.to_lowercase().ends_with(".exe") && !a.browser_download_url.is_empty())?;

    Some(UpdateInfo {
        tag: release.tag_name,
        name: asset.name,
        url: asset.browser_download_url,
    })
}

pub fn download_update(info: &UpdateInfo, current_exe: &Path) -> Result<std::path::PathBuf, String> {
    let new_exe = current_exe.with_extension("exe.new");
    let resp = ureq::get(&info.url)
        .set("User-Agent", &format!("BingAutoSearch/{APP_VERSION}"))
        .timeout(std::time::Duration::from_secs(60))
        .call()
        .map_err(|e| e.to_string())?;

    let mut reader = resp.into_reader();
    let mut out = File::create(&new_exe).map_err(|e| e.to_string())?;
    if let Err(e) = io::copy(&mut reader, &mut out) {
        drop(out);
        let _ = fs::remove_file(&new_exe);
        return Err(e.to_string());
    }
    Ok(new_exe)
}

pub fn apply_update_script(new_exe: &Path, current_exe: &Path) -> Result<(), String> {
    let bat_path = std::env::temp_dir().join("bing_auto_search_update.bat");
    let script = format!(
        "@echo off\r\nchcp 65001 >nul\r\nfor /L %%i in (1,1,10) do (\r\n  timeout /t 1 /nobreak >nul\r\n  move /y \"{}\" \"{}\" >nul 2>nul && goto launched\r\n)\r\ndel /q \"{}\" >nul 2>nul\r\ngoto done\r\n:launched\r\nstart \"\" \"{}\"\r\n:done\r\ndel \"%~f0\"\r\n",
        new_exe.display(),
        current_exe.display(),
        new_exe.display(),
        current_exe.display()
    );
    fs::write(&bat_path, script).map_err(|e| e.to_string())?;

    Command::new("cmd.exe")
        .args(["/c", &bat_path.to_string_lossy()])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| e.to_string())?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_version_compares_semver() {
        assert!(parse_version("v4.0.0") > parse_version("3.3.0"));
        assert!(parse_version("3.10.0") > parse_version("3.9.9"));
        assert_eq!(parse_version("V3.3.0"), vec![3, 3, 0]);
    }
}
