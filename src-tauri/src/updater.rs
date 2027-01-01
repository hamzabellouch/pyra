//! Cross-platform GitHub Releases update checker & verified zero-leftover in-app updater
//! for `https://github.com/hamzabellouch/pyra`.
//! Zero extra Rust crate dependencies: uses built-in `curl` (Windows 10/11, macOS, Linux)
//! with `wget` fallback on Unix, and verifies SHA-256 against `SHA256SUMS.txt` before applying.

use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const REPO_RELEASES_API: &str = "https://api.github.com/repos/hamzabellouch/pyra/releases/latest";
pub const REPO_RELEASES_PAGE: &str = "https://github.com/hamzabellouch/pyra/releases/latest";
const ALLOWED_DOWNLOAD_PREFIX: &str = "https://github.com/hamzabellouch/pyra/releases/download/";

#[derive(Debug, Clone, Serialize)]
pub struct UpdateCheckResult {
    pub status: String, // "up_to_date" | "update_available" | "no_releases" | "error"
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub download_url: String,
    pub asset_name: String,
    pub checksum_url: String,
    pub can_auto_update: bool,
}

#[derive(Debug, PartialEq, Eq)]
struct SemVer {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Option<String>,
}

fn parse_semver(raw: &str) -> Option<SemVer> {
    let without_v = raw.trim().trim_start_matches('v').trim_start_matches('V');
    let without_build = without_v.split('+').next()?;
    let (core, pre) = match without_build.split_once('-') {
        Some((c, p)) if !p.trim().is_empty() => (c, Some(p.trim().to_string())),
        Some((c, _)) => (c, None),
        None => (without_build, None),
    };
    let mut parts = core.split('.').map(|p| p.trim().parse::<u64>().ok());
    let major = parts.next()??;
    let minor = parts.next().flatten().unwrap_or(0);
    let patch = parts.next().flatten().unwrap_or(0);
    Some(SemVer {
        major,
        minor,
        patch,
        pre,
    })
}

fn compare_pre(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let mut ia = a.split('.');
    let mut ib = b.split('.');
    loop {
        match (ia.next(), ib.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(pa), Some(pb)) => {
                if pa == pb {
                    continue;
                }
                let ord = match (pa.parse::<u64>(), pb.parse::<u64>()) {
                    (Ok(na), Ok(nb)) => na.cmp(&nb),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => pa.cmp(pb),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

fn is_newer(latest: &str, current: &str) -> bool {
    use std::cmp::Ordering;
    match (parse_semver(latest), parse_semver(current)) {
        (Some(l), Some(c)) => match (l.major, l.minor, l.patch).cmp(&(c.major, c.minor, c.patch)) {
            Ordering::Greater => true,
            Ordering::Less => false,
            Ordering::Equal => match (l.pre.as_deref(), c.pre.as_deref()) {
                (None, Some(_)) => true,  // 0.0.1 > 0.0.1-beta
                (Some(_), None) => false, // 0.0.1-beta < 0.0.1
                (None, None) => false,
                (Some(lp), Some(cp)) => compare_pre(lp, cp) == Ordering::Greater,
            },
        },
        _ => !latest.trim().is_empty() && latest.trim() != current.trim(),
    }
}

fn is_safe_asset_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

#[cfg(target_os = "windows")]
fn is_windows_installed() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("uninstall.exe").is_file()))
        .unwrap_or(false)
}

#[cfg(target_os = "macos")]
fn macos_app_bundle_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let exe_str = exe.to_string_lossy();
    let idx = exe_str.find(".app/Contents/MacOS/")?;
    Some(PathBuf::from(&exe_str[..idx + 4]))
}

fn pick_platform_asset(release: &Value) -> (Option<(String, String)>, String) {
    let mut best: Option<(String, String)> = None;
    let mut fallback: Option<(String, String)> = None;
    let mut checksum_url = String::new();

    let Some(assets) = release.get("assets").and_then(|v| v.as_array()) else {
        return (None, checksum_url);
    };

    for asset in assets {
        let orig_name = asset.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let name = orig_name.to_lowercase();
        let url = asset
            .get("browser_download_url")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if orig_name.is_empty() || url.is_empty() {
            continue;
        }
        if name == "sha256sums.txt" {
            checksum_url = url.to_string();
            continue;
        }

        #[cfg(target_os = "windows")]
        {
            if name.ends_with(".exe") || name.ends_with(".msi") {
                let installed = is_windows_installed();
                let exact_match = if installed {
                    (name.contains("setup") || name.contains("installer")) && name.ends_with(".exe")
                } else {
                    name.contains("portable") && name.ends_with(".exe")
                };
                if exact_match {
                    best = Some((orig_name.to_string(), url.to_string()));
                } else if fallback.is_none() && (name.contains("pyra") || name.contains("win")) {
                    fallback = Some((orig_name.to_string(), url.to_string()));
                }
            }
        }

        #[cfg(target_os = "macos")]
        {
            let has_arch = name.contains("arm64")
                || name.contains("aarch64")
                || name.contains("x64")
                || name.contains("x86_64")
                || name.contains("intel");
            let prefer_arch = if !has_arch {
                true
            } else if cfg!(target_arch = "aarch64") {
                name.contains("arm64") || name.contains("aarch64")
            } else {
                name.contains("x64") || name.contains("x86_64") || name.contains("intel")
            };
            let in_applications = macos_app_bundle_path()
                .map(|p| p.starts_with("/Applications"))
                .unwrap_or(false);
            if in_applications {
                if name.ends_with(".pkg") && prefer_arch {
                    best = Some((orig_name.to_string(), url.to_string()));
                } else if name.ends_with(".app.zip") && prefer_arch && best.is_none() {
                    best = Some((orig_name.to_string(), url.to_string()));
                }
            } else if name.ends_with(".dmg") && prefer_arch {
                best = Some((orig_name.to_string(), url.to_string()));
            }
            if (name.ends_with(".pkg") || name.ends_with(".dmg") || name.ends_with(".app.zip"))
                && fallback.is_none()
            {
                fallback = Some((orig_name.to_string(), url.to_string()));
            }
        }

        #[cfg(target_os = "linux")]
        {
            let is_appimage = std::env::var_os("APPIMAGE").is_some();
            if is_appimage && name.ends_with(".appimage") {
                best = Some((orig_name.to_string(), url.to_string()));
            } else if !is_appimage && name.ends_with(".deb") {
                best = Some((orig_name.to_string(), url.to_string()));
            } else if (name.ends_with(".appimage") || name.ends_with(".deb")) && fallback.is_none() {
                fallback = Some((orig_name.to_string(), url.to_string()));
            }
        }
    }

    (best.or(fallback), checksum_url)
}

fn can_auto_update_asset(asset_name: &str, download_url: &str, checksum_url: &str) -> bool {
    if !download_url.starts_with(ALLOWED_DOWNLOAD_PREFIX)
        || !checksum_url.starts_with(ALLOWED_DOWNLOAD_PREFIX)
        || !is_safe_asset_name(asset_name)
    {
        return false;
    }
    let lower = asset_name.to_lowercase();

    #[cfg(target_os = "windows")]
    {
        return lower.ends_with(".exe");
    }

    #[cfg(target_os = "linux")]
    {
        return std::env::var_os("APPIMAGE").is_some() && lower.ends_with(".appimage");
    }

    #[cfg(target_os = "macos")]
    {
        if !lower.ends_with(".app.zip") {
            return false;
        }
        let Some(bundle) = macos_app_bundle_path() else {
            return false;
        };
        let Some(parent) = bundle.parent() else {
            return false;
        };
        return fs::metadata(parent)
            .map(|m| !m.permissions().readonly())
            .unwrap_or(false);
    }

    #[allow(unreachable_code)]
    false
}

/// Returns `(http_status_opt, body)`.
fn fetch_latest_release_json() -> Result<(Option<u16>, String), ()> {
    let curl_bin = if cfg!(target_os = "windows") {
        "curl.exe"
    } else {
        "curl"
    };

    let mut cmd = Command::new(curl_bin);
    cmd.args([
        "-sS",
        "-L",
        "--proto",
        "=https",
        "--tlsv1.2",
        "--max-time",
        "10",
        "-H",
        "Accept: application/vnd.github+json",
        "-H",
        "User-Agent: Pyra-Updater",
        "-w",
        "\n%{http_code}",
        REPO_RELEASES_API,
    ]);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    if let Ok(out) = cmd.output() {
        if out.status.success() {
            let full = String::from_utf8_lossy(&out.stdout);
            if let Some((body, code_str)) = full.rsplit_once('\n') {
                let code = code_str.trim().parse::<u16>().ok();
                return Ok((code, body.to_string()));
            }
            return Ok((None, full.to_string()));
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        if let Ok(out) = Command::new("wget")
            .args([
                "-qO-",
                "--timeout=10",
                "--https-only",
                "--header=Accept: application/vnd.github+json",
                "--header=User-Agent: Pyra-Updater",
                REPO_RELEASES_API,
            ])
            .output()
        {
            if out.status.success() {
                return Ok((Some(200), String::from_utf8_lossy(&out.stdout).to_string()));
            }
        }
    }

    Err(())
}

pub fn check_for_update(current_version: &str) -> UpdateCheckResult {
    let err_res = |status: &str| UpdateCheckResult {
        status: status.into(),
        current_version: current_version.to_string(),
        latest_version: String::new(),
        update_available: false,
        release_url: REPO_RELEASES_PAGE.into(),
        download_url: REPO_RELEASES_PAGE.into(),
        asset_name: String::new(),
        checksum_url: String::new(),
        can_auto_update: false,
    };

    let Ok((code, body)) = fetch_latest_release_json() else {
        return err_res("error");
    };

    if code == Some(404) {
        return err_res("no_releases");
    }
    if let Some(c) = code {
        if !(200..300).contains(&c) {
            return err_res("error");
        }
    }

    let Ok(release) = serde_json::from_str::<Value>(&body) else {
        return err_res("error");
    };

    let raw_tag = release
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if raw_tag.is_empty() {
        return err_res("no_releases");
    }

    let latest_version = raw_tag
        .trim_start_matches('v')
        .trim_start_matches('V')
        .to_string();
    let release_url = release
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or(REPO_RELEASES_PAGE)
        .to_string();
    let (picked, checksum_url) = pick_platform_asset(&release);
    let (asset_name, download_url) = picked.unwrap_or_else(|| (String::new(), release_url.clone()));
    let update_available = is_newer(&latest_version, current_version);
    let can_auto_update =
        update_available && can_auto_update_asset(&asset_name, &download_url, &checksum_url);

    UpdateCheckResult {
        status: if update_available {
            "update_available".into()
        } else {
            "up_to_date".into()
        },
        current_version: current_version.to_string(),
        latest_version,
        update_available,
        release_url,
        download_url,
        asset_name,
        checksum_url,
        can_auto_update,
    }
}

fn download_file(url: &str, dest: &Path, max_secs: &str) -> Result<(), String> {
    if !url.starts_with(ALLOWED_DOWNLOAD_PREFIX) {
        return Err("Blocked untrusted download URL.".into());
    }
    let curl_bin = if cfg!(target_os = "windows") {
        "curl.exe"
    } else {
        "curl"
    };
    let mut cmd = Command::new(curl_bin);
    cmd.args([
        "-sS",
        "-L",
        "-f",
        "--proto",
        "=https",
        "--tlsv1.2",
        "--retry",
        "2",
        "--max-time",
        max_secs,
        "-A",
        "Pyra-Updater",
        "-o",
    ])
    .arg(dest)
    .arg(url);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = cmd.output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("Failed to download update file.".into());
    }
    Ok(())
}

fn parse_expected_sha256(sums_text: &str, asset_name: &str) -> Option<String> {
    for line in sums_text.lines() {
        let trimmed = line.trim();
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(raw_name) = parts.next() else {
            continue;
        };
        let fname = raw_name.trim_start_matches('*');
        if fname == asset_name
            && hash.len() == 64
            && hash.chars().all(|c| c.is_ascii_hexdigit())
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn compute_file_sha256(path: &Path) -> Result<String, String> {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new("certutil.exe");
        cmd.args(["-hashfile"]).arg(path).arg("SHA256");
        cmd.creation_flags(CREATE_NO_WINDOW);
        let out = cmd.output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err("Could not compute SHA-256 hash.".into());
        }
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
            if compact.len() == 64 && compact.chars().all(|c| c.is_ascii_hexdigit()) {
                return Ok(compact.to_ascii_lowercase());
            }
        }
        return Err("SHA-256 output parsing failed.".into());
    }

    #[cfg(target_os = "linux")]
    {
        let out = Command::new("sha256sum")
            .arg(path)
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err("Could not compute SHA-256 hash.".into());
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let hash = text.split_whitespace().next().unwrap_or("");
        if hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
            return Ok(hash.to_ascii_lowercase());
        }
        return Err("SHA-256 output parsing failed.".into());
    }

    #[cfg(target_os = "macos")]
    {
        let out = Command::new("shasum")
            .args(["-a", "256"])
            .arg(path)
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err("Could not compute SHA-256 hash.".into());
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let hash = text.split_whitespace().next().unwrap_or("");
        if hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
            return Ok(hash.to_ascii_lowercase());
        }
        return Err("SHA-256 output parsing failed.".into());
    }
}

struct TempCleanup(PathBuf);

impl Drop for TempCleanup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Re-checks GitHub Releases, downloads the matching build into a temporary folder,
/// verifies its SHA-256 against `SHA256SUMS.txt`, and spawns a self-cleaning applier
/// (no script files left behind; caller must exit promptly on `Ok(())`).
pub fn download_and_apply_update(current_version: &str) -> Result<(), String> {
    let info = check_for_update(current_version);
    if !info.update_available {
        return Err("Already up to date.".into());
    }
    if !info.can_auto_update {
        return Err("In-app update is not supported for this package type.".into());
    }

    let tmp_dir = std::env::temp_dir().join(format!("pyra-update-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;
    let mut cleanup = Some(TempCleanup(tmp_dir.clone()));

    let sums_path = tmp_dir.join("SHA256SUMS.txt");
    download_file(&info.checksum_url, &sums_path, "30")?;
    let sums_text = fs::read_to_string(&sums_path).map_err(|e| e.to_string())?;
    let expected = parse_expected_sha256(&sums_text, &info.asset_name)
        .ok_or_else(|| "Checksum entry not found in SHA256SUMS.txt.".to_string())?;

    let dl_path = tmp_dir.join(&info.asset_name);
    download_file(&info.download_url, &dl_path, "180")?;
    let actual = compute_file_sha256(&dl_path)?;
    if actual != expected {
        return Err("SHA-256 checksum mismatch.".into());
    }

    let my_pid = std::process::id().to_string();

    #[cfg(target_os = "windows")]
    {
        let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let installed = is_windows_installed();
        let script = if installed {
            "Wait-Process -Id $env:PYRA_UPD_PID -Timeout 15 -ErrorAction SilentlyContinue; \
             try { Start-Process -FilePath $env:PYRA_UPD_SRC -ArgumentList '/S' -Wait } finally { \
             Remove-Item -LiteralPath $env:PYRA_UPD_DIR -Recurse -Force -ErrorAction SilentlyContinue }; \
             if (Test-Path -LiteralPath $env:PYRA_UPD_DST) { Start-Process -FilePath $env:PYRA_UPD_DST }"
        } else {
            "Wait-Process -Id $env:PYRA_UPD_PID -Timeout 15 -ErrorAction SilentlyContinue; \
             try { for ($i=0; $i -lt 40; $i++) { try { Copy-Item -LiteralPath $env:PYRA_UPD_SRC -Destination $env:PYRA_UPD_DST -Force -ErrorAction Stop; break } catch { Start-Sleep -Milliseconds 250 } } } finally { \
             Remove-Item -LiteralPath $env:PYRA_UPD_DIR -Recurse -Force -ErrorAction SilentlyContinue }; \
             Start-Process -FilePath $env:PYRA_UPD_DST"
        };

        // Do NOT combine CREATE_NO_WINDOW with DETACHED_PROCESS on Windows:
        // that combination causes powershell.exe to exit 0 without executing `-Command`.
        Command::new("powershell.exe")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", script])
            .env("PYRA_UPD_PID", &my_pid)
            .env("PYRA_UPD_SRC", &dl_path)
            .env("PYRA_UPD_DST", &current_exe)
            .env("PYRA_UPD_DIR", &tmp_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| e.to_string())?;

        // Disarm Rust Drop cleanup: the detached PowerShell process removes `tmp_dir` after applying.
        if let Some(c) = cleanup.take() {
            std::mem::forget(c);
        }
        return Ok(());
    }

    #[cfg(target_os = "linux")]
    {
        let appimage = std::env::var_os("APPIMAGE")
            .map(PathBuf::from)
            .ok_or_else(|| "APPIMAGE path not found.".to_string())?;
        let script = "while kill -0 \"$PYRA_UPD_PID\" 2>/dev/null; do sleep 0.2; done; \
                      NEW=\"${PYRA_UPD_DST}.new\"; \
                      cp -f \"$PYRA_UPD_SRC\" \"$NEW\" && chmod +x \"$NEW\" && mv -f \"$NEW\" \"$PYRA_UPD_DST\"; \
                      rm -rf \"$PYRA_UPD_DIR\"; \
                      nohup \"$PYRA_UPD_DST\" >/dev/null 2>&1 &";
        Command::new("sh")
            .args(["-c", script])
            .env("PYRA_UPD_PID", &my_pid)
            .env("PYRA_UPD_SRC", &dl_path)
            .env("PYRA_UPD_DST", &appimage)
            .env("PYRA_UPD_DIR", &tmp_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;

        if let Some(c) = cleanup.take() {
            std::mem::forget(c);
        }
        return Ok(());
    }

    #[cfg(target_os = "macos")]
    {
        let bundle =
            macos_app_bundle_path().ok_or_else(|| "macOS .app bundle path not found.".to_string())?;
        let extracted = tmp_dir.join("extracted");
        fs::create_dir_all(&extracted).map_err(|e| e.to_string())?;
        let unzip_ok = Command::new("ditto")
            .args(["-x", "-k"])
            .arg(&dl_path)
            .arg(&extracted)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !unzip_ok {
            return Err("Failed to extract macOS update archive.".into());
        }
        let app_src = fs::read_dir(&extracted)
            .map_err(|e| e.to_string())?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().and_then(|e| e.to_str()) == Some("app"))
            .ok_or_else(|| "No .app bundle found inside update archive.".to_string())?;

        let script = "while kill -0 \"$PYRA_UPD_PID\" 2>/dev/null; do sleep 0.2; done; \
                      rm -rf \"$PYRA_UPD_DST\" && mv \"$PYRA_UPD_APP\" \"$PYRA_UPD_DST\"; \
                      rm -rf \"$PYRA_UPD_DIR\"; \
                      open \"$PYRA_UPD_DST\"";
        Command::new("sh")
            .args(["-c", script])
            .env("PYRA_UPD_PID", &my_pid)
            .env("PYRA_UPD_APP", &app_src)
            .env("PYRA_UPD_DST", &bundle)
            .env("PYRA_UPD_DIR", &tmp_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;

        if let Some(c) = cleanup.take() {
            std::mem::forget(c);
        }
        return Ok(());
    }

    #[allow(unreachable_code)]
    Err("Unsupported platform.".into())
}
