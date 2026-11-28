//! Update check and self-update from the GitHub releases of the project.
//!
//! A release is "newer" when its tag (like `v3.2.0`) is above this build's version.
//! Installing downloads the release's .exe next to the running one, renames the running
//! exe out of the way (Windows allows renaming a running program, not overwriting it),
//! puts the new one in its place and starts it. The old file is removed on the next start.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

pub const REPO: &str = "Mariateb/proxyforge";
pub const REPO_URL: &str = "https://github.com/Mariateb/proxyforge";
pub const ISSUES_URL: &str = "https://github.com/Mariateb/proxyforge/issues";

static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(60))
        .try_proxy_from_env(true)
        .user_agent(concat!("ProxyForge/", env!("CARGO_PKG_VERSION"), " (update check)"))
        .build()
});

#[derive(Clone, Debug)]
pub struct UpdateInfo {
    pub version: String,
    pub notes: String,
    pub page: String,
    pub download: String,
    pub size: u64,
}

fn parse_version(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches(['v', 'V']).split(['.', '-', '+']).take(3).map(|p| p.parse().unwrap_or(0)).collect()
}

pub fn is_newer(remote: &str, current: &str) -> bool {
    let (mut a, mut b) = (parse_version(remote), parse_version(current));
    a.resize(3, 0);
    b.resize(3, 0);
    a > b
}

/// Ok(Some) when a newer release with a Windows .exe exists, Ok(None) when up to date.
pub fn check() -> Result<Option<UpdateInfo>, String> {
    // PROXYFORGE_UPDATE_URL lets a test point the check at another server
    let url = std::env::var("PROXYFORGE_UPDATE_URL").unwrap_or_else(|_| format!("https://api.github.com/repos/{REPO}/releases/latest"));
    let resp = AGENT.get(&url).set("Accept", "application/vnd.github+json").call().map_err(|e| match e {
        ureq::Error::Status(404, _) => "No release has been published yet.".to_string(),
        ureq::Error::Status(code, _) => format!("GitHub answered with error {code}. Try again later."),
        ureq::Error::Transport(t) => format!("Could not reach GitHub ({t}). Check your internet connection."),
    })?;
    let j: serde_json::Value = resp.into_json().map_err(|e| format!("Unexpected answer from GitHub: {e}"))?;
    let tag = j["tag_name"].as_str().unwrap_or_default().to_string();
    if tag.is_empty() || !is_newer(&tag, env!("CARGO_PKG_VERSION")) {
        return Ok(None);
    }
    let asset = j["assets"].as_array().and_then(|a| a.iter().find(|x| x["name"].as_str().is_some_and(|n| n.to_lowercase().ends_with(".exe"))));
    let Some(asset) = asset else {
        return Ok(None);
    };
    Ok(Some(UpdateInfo {
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        notes: j["body"].as_str().unwrap_or_default().replace("\r\n", "\n").trim().to_string(),
        page: j["html_url"].as_str().unwrap_or(REPO_URL).to_string(),
        download: asset["browser_download_url"].as_str().unwrap_or_default().to_string(),
        size: asset["size"].as_u64().unwrap_or(0),
    }))
}

fn old_path(exe: &std::path::Path) -> PathBuf {
    exe.with_extension("old")
}

/// Remove the previous version left behind by an update.
pub fn cleanup() {
    if let Ok(exe) = std::env::current_exe() {
        let old = old_path(&exe);
        if old.exists() {
            // the old process may still be closing; try a few times in the background
            std::thread::spawn(move || {
                for _ in 0..20 {
                    if std::fs::remove_file(&old).is_ok() || !old.exists() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
            });
        }
    }
}

/// Download the new exe and swap it in. `done` counts downloaded bytes.
/// On success the new version is in place; the caller restarts with [`restart`].
pub fn install(info: &UpdateInfo, done: Arc<AtomicU64>) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Can't find ProxyForge.exe: {e}"))?;
    let new = exe.with_extension("new");
    let resp = AGENT.get(&info.download).call().map_err(|e| format!("Download failed: {e}"))?;
    let mut reader = resp.into_reader();
    let mut file = std::fs::File::create(&new).map_err(|e| format!("Can't write next to ProxyForge.exe ({e}).\nMove ProxyForge to a folder you can write to (like Documents or the Desktop), or download the update from the website."))?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    let mut head = [0u8; 2];
    loop {
        let n = reader.read(&mut buf).map_err(|e| {
            let _ = std::fs::remove_file(&new);
            format!("Download interrupted: {e}")
        })?;
        if n == 0 {
            break;
        }
        if total == 0 && n >= 2 {
            head = [buf[0], buf[1]];
        }
        file.write_all(&buf[..n]).map_err(|e| format!("Can't save the update: {e}"))?;
        total += n as u64;
        done.store(total, Ordering::Relaxed);
    }
    drop(file);
    let bad = |msg: &str| {
        let _ = std::fs::remove_file(&new);
        Err(msg.to_string())
    };
    if &head != b"MZ" && cfg!(windows) {
        return bad("The downloaded file is not a Windows program. Nothing was changed.");
    }
    if info.size > 0 && total != info.size {
        return bad("The download is incomplete. Nothing was changed; try again.");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755));
    }
    let old = old_path(&exe);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).map_err(|e| {
        let _ = std::fs::remove_file(&new);
        format!("Can't replace ProxyForge.exe ({e}). Nothing was changed.")
    })?;
    if let Err(e) = std::fs::rename(&new, &exe) {
        let _ = std::fs::rename(&old, &exe); // put the old one back
        let _ = std::fs::remove_file(&new);
        return Err(format!("Can't put the new version in place ({e}). Nothing was changed."));
    }
    Ok(exe)
}

/// Start the (new) exe. The caller then closes this window.
/// `exe` is the path from before the update (the running file has been renamed since).
pub fn restart(exe: &std::path::Path) -> Result<(), String> {
    std::process::Command::new(exe).spawn().map(|_| ()).map_err(|e| format!("The update is installed, but ProxyForge couldn't restart by itself ({e}). Start it again."))
}

/// Open a web page in the default browser.
pub fn open_url(url: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("cmd").args(["/C", "start", "", url]).creation_flags(0x0800_0000).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

/// Open a folder in the file manager.
pub fn open_folder(path: &std::path::Path) {
    let _ = std::fs::create_dir_all(path);
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(path).spawn();
    #[cfg(not(windows))]
    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions() {
        assert!(is_newer("v3.2.0", "3.1.0"));
        assert!(is_newer("3.10.0", "3.9.9"));
        assert!(!is_newer("v3.1.0", "3.1.0"));
        assert!(!is_newer("v3.0.9", "3.1.0"));
        assert!(is_newer("v4", "3.9.9"));
    }
}
