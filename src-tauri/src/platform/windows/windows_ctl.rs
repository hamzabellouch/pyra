use crate::platform::common::ResolvedShortcut;
use std::fs;
use std::path::Path;
use windows::core::{Interface, PCWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile, CLSCTX_ALL,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, IShellLinkW, ShellExecuteW, ShellLink, FOS_FILEMUSTEXIST,
    FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH, SLGP_RAWPATH,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// RAII wrapper ensuring `CoUninitialize` balances every successful `CoInitializeEx`.
pub struct ComGuard(bool);

impl ComGuard {
    pub fn apartment() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self(hr.is_ok())
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

struct LnkInfo {
    target: String,
    args: String,
    working_dir: String,
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn expand_env_vars(raw: &str) -> String {
    if !raw.contains('%') {
        return raw.to_string();
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        if let Some(end) = after_start.find('%') {
            let var_name = &after_start[..end];
            if !var_name.is_empty() {
                if let Ok(val) = std::env::var(var_name) {
                    out.push_str(&val);
                    rest = &after_start[end + 1..];
                    continue;
                }
            }
            out.push('%');
            out.push_str(var_name);
            out.push('%');
            rest = &after_start[end + 1..];
        } else {
            out.push('%');
            out.push_str(after_start);
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn wide_buf_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

pub fn open_target(target: &str) {
    open_target_ex(target, "", "");
}

/// Launch a URL, app, folder, or shortcut with optional CLI arguments and working directory.
pub fn open_target_ex(target: &str, args: &str, working_dir: &str) {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return;
    }
    let w_open = to_wide_null("open");
    let w_target = to_wide_null(trimmed);
    let w_args = if args.trim().is_empty() {
        None
    } else {
        Some(to_wide_null(args.trim()))
    };
    let w_dir = if working_dir.trim().is_empty() {
        None
    } else {
        Some(to_wide_null(working_dir.trim()))
    };

    unsafe {
        ShellExecuteW(
            None,
            PCWSTR(w_open.as_ptr()),
            PCWSTR(w_target.as_ptr()),
            w_args.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            w_dir.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            SW_SHOWNORMAL,
        );
    }
}

/// Native Windows file or folder picker (zero extra crates, uses built-in IFileOpenDialog).
pub fn pick_local_path(pick_folder: bool) -> Option<String> {
    let _com = ComGuard::apartment();
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
        let mut opts = dialog.GetOptions().ok()?;
        opts |= FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST;
        if pick_folder {
            opts |= FOS_PICKFOLDERS;
        }
        let _ = dialog.SetOptions(opts);
        if dialog.Show(None).is_err() {
            return None;
        }
        let item = dialog.GetResult().ok()?;
        let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = pwstr.to_string().ok();
        CoTaskMemFree(Some(pwstr.0 as *const _));
        path
    }
}

/// Parse a Windows `.url` internet shortcut file (returns the URL if present).
fn parse_url_file(path: &Path) -> Option<String> {
    let content = fs::read_to_string(path).ok()?;
    for line in content.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("URL=").or_else(|| t.strip_prefix("url=")) {
            let url = rest.trim();
            if !url.is_empty() {
                return Some(url.to_string());
            }
        }
    }
    None
}

/// Resolve a Windows `.lnk` desktop shortcut natively via COM `IShellLinkW` + `IPersistFile`
/// (zero PowerShell spawn, preserves Chrome/Edge PWA `--app-id=...` arguments and working dir).
fn resolve_lnk_full(path: &Path) -> Option<LnkInfo> {
    let _com = ComGuard::apartment();
    let w_path = to_wide_null(&path.to_string_lossy());
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistFile = link.cast().ok()?;
        persist.Load(PCWSTR(w_path.as_ptr()), STGM_READ).ok()?;

        let mut target_buf = [0u16; 1024];
        let _ = link.GetPath(&mut target_buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32);

        let mut args_buf = [0u16; 2048];
        let _ = link.GetArguments(&mut args_buf);

        let mut dir_buf = [0u16; 1024];
        let _ = link.GetWorkingDirectory(&mut dir_buf);

        Some(LnkInfo {
            target: expand_env_vars(&wide_buf_to_string(&target_buf)),
            args: wide_buf_to_string(&args_buf),
            working_dir: expand_env_vars(&wide_buf_to_string(&dir_buf)),
        })
    }
}

/// Convert any dropped desktop item (`.lnk`, `.url`, `.exe`, file, or folder)
/// into a complete `ResolvedShortcut` preserving CLI arguments and working directory.
pub fn resolve_dropped_path(path: &Path) -> Option<ResolvedShortcut> {
    let raw_str = path.to_string_lossy().to_string();
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| path.file_name().map(|s| s.to_string_lossy().to_string()))
        .unwrap_or_else(|| raw_str.clone());

    if path.is_dir() {
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or(stem);
        return Some(ResolvedShortcut {
            name,
            target: raw_str,
            args: String::new(),
            working_dir: String::new(),
            kind: "folder".into(),
        });
    }

    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    if ext == "url" {
        if let Some(url) = parse_url_file(path) {
            return Some(ResolvedShortcut {
                name: stem,
                target: url,
                args: String::new(),
                working_dir: String::new(),
                kind: "url".into(),
            });
        }
    }

    if ext == "lnk" {
        if let Some(info) = resolve_lnk_full(path) {
            let target = info.target;
            let args = info.args;
            let working_dir = info.working_dir;
            if !target.is_empty() {
                let rpath = Path::new(&target);
                let kind = if rpath.is_dir() && args.is_empty() {
                    "folder"
                } else if target.starts_with("http://") || target.starts_with("https://") {
                    "url"
                } else {
                    "app"
                };
                return Some(ResolvedShortcut {
                    name: stem,
                    target,
                    args,
                    working_dir,
                    kind: kind.into(),
                });
            }
        }
        // Fallback: store the .lnk itself (ShellExecuteW launches it with all metadata intact)
        return Some(ResolvedShortcut {
            name: stem,
            target: raw_str,
            args: String::new(),
            working_dir: String::new(),
            kind: "app".into(),
        });
    }

    if path.exists() {
        return Some(ResolvedShortcut {
            name: stem,
            target: raw_str,
            args: String::new(),
            working_dir: String::new(),
            kind: "app".into(),
        });
    }

    None
}
