//! Cross-platform GitHub Releases update checker for `https://github.com/hamzabellouch/pyra`.
//! Zero extra Rust crate dependencies: uses built-in `curl` (Windows 10/11, macOS, Linux)
//! with `wget` fallback on Unix.

use serde::Serialize;
use serde_json::Value;
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const REPO_RELEASES_API: &str = "https://api.github.com/repos/hamzabellouch/pyra/releases/latest";
pub const REPO_RELEASES_PAGE: &str = "https://github.com/hamzabellouch/pyra/releases/latest";

#[derive(Debug, Clone, Serialize)]
pub struct UpdateCheckResult {
    pub status: String, // "up_to_date" | "update_available" | "no_releases" | "error"
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub download_url: String,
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

fn pick_platform_asset(release: &Value) -> Option<String> {
    let assets = release.get("assets")?.as_array()?;
    let mut fallback: Option<String> = None;

    for asset in assets {
        let name = asset
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_lowercase();
        let url = asset
            .get("browser_download_url")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if url.is_empty() {
            continue;
        }

        #[cfg(target_os = "windows")]
        {
            if name.ends_with(".exe") || name.ends_with(".msi") {
                if name.contains("pyra") || name.contains("win") {
                    return Some(url.to_string());
                }
                if fallback.is_none() {
                    fallback = Some(url.to_string());
                }
            }
        }

        #[cfg(target_os = "macos")]
        {
            if name.ends_with(".dmg") || name.ends_with(".app.zip") {
                let prefer_arch = if cfg!(target_arch = "aarch64") {
                    name.contains("arm64") || name.contains("aarch64")
                } else {
                    name.contains("x64") || name.contains("x86_64") || name.contains("intel")
                };
                if name.ends_with(".dmg") && prefer_arch {
                    return Some(url.to_string());
                }
                if fallback.is_none() {
                    fallback = Some(url.to_string());
                }
            }
        }

        #[cfg(target_os = "linux")]
        {
            if name.ends_with(".appimage") {
                return Some(url.to_string());
            }
            if name.ends_with(".deb") && fallback.is_none() {
                fallback = Some(url.to_string());
            }
        }
    }

    fallback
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
        "--max-time",
        "8",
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
                "--timeout=8",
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
    let download_url = pick_platform_asset(&release).unwrap_or_else(|| release_url.clone());
    let update_available = is_newer(&latest_version, current_version);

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
    }
}
