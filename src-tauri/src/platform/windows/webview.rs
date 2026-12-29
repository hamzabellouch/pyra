use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicIsize, Ordering};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2_19, ICoreWebView2_3, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
};
use windows::core::{Interface as _, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, POINT};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::K32EmptyWorkingSet;
use windows::Win32::System::Threading::{
    CreateMutexW, OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_SET_QUOTA,
};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

static SINGLE_INSTANCE_HANDLE: AtomicIsize = AtomicIsize::new(0);

/// Ensure only one Pyra instance runs per user session (prevents duplicate WebView2 trees and JSON races).
pub fn acquire_single_instance() -> bool {
    let name: Vec<u16> = "Local\\PyraAppSingleInstanceMutex"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let Ok(handle) = CreateMutexW(None, false, PCWSTR(name.as_ptr())) else {
            return true;
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            return false;
        }
        SINGLE_INSTANCE_HANDLE.store(handle.0 as isize, Ordering::Relaxed);
        true
    }
}

extern "system" {
    fn GetAsyncKeyState(vkey: i32) -> i16;
}

pub fn get_cursor_pos(_app: &tauri::AppHandle) -> Option<(i32, i32)> {
    let mut pt = POINT::default();
    unsafe {
        if GetCursorPos(&mut pt).is_ok() {
            Some((pt.x, pt.y))
        } else {
            None
        }
    }
}

pub fn is_left_button_down() -> bool {
    unsafe { (GetAsyncKeyState(0x01) as u16 & 0x8000) != 0 }
}

/// Toggle WebView2 memory usage mode: LOW only when hidden/suspended, NORMAL when active so animations never stutter.
pub fn set_webview_memory_low(bar: &tauri::WebviewWindow, low: bool) {
    let level = if low {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
    } else {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
    };
    let _ = bar.with_webview(move |webview| unsafe {
        let controller = webview.controller();
        if let Ok(core) = controller.CoreWebView2() {
            if let Ok(wv19) = core.cast::<ICoreWebView2_19>() {
                let _ = wv19.SetMemoryUsageTargetLevel(level);
            }
        }
    });
}

/// Suspend WebView2 when fully hidden (user toggle / fullscreen) and resume when visible again.
pub fn set_webview_suspended(bar: &tauri::WebviewWindow, suspend: bool) {
    let _ = bar.with_webview(move |webview| unsafe {
        let controller = webview.controller();
        if let Ok(core) = controller.CoreWebView2() {
            if let Ok(wv3) = core.cast::<ICoreWebView2_3>() {
                if suspend {
                    let _ = wv3.TrySuspend(None);
                } else {
                    let _ = wv3.Resume();
                }
            }
        }
    });
}

/// Trim cold Working Set pages from descendant msedgewebview2.exe processes (called only when hidden/fullscreen).
pub fn trim_process_tree_working_set(root_pid: u32) {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                children
                    .entry(entry.th32ParentProcessID)
                    .or_default()
                    .push(entry.th32ProcessID);
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }

    let mut targets: HashSet<u32> = HashSet::new();
    let mut stack = vec![root_pid];
    targets.insert(root_pid);
    while let Some(pid) = stack.pop() {
        if let Some(kids) = children.get(&pid) {
            for &cpid in kids {
                if targets.insert(cpid) {
                    stack.push(cpid);
                }
            }
        }
    }

    unsafe {
        for pid in targets {
            if pid == root_pid {
                continue;
            }
            if let Ok(handle) = OpenProcess(PROCESS_SET_QUOTA | PROCESS_QUERY_INFORMATION, false, pid)
            {
                let _ = K32EmptyWorkingSet(handle);
                let _ = CloseHandle(handle);
            }
        }
    }
}
