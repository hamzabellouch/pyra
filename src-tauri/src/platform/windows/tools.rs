use crate::platform::common::{OcrResult, TaskbarColor};
use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use windows::core::{HSTRING, PCWSTR};
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::Foundation::{
    GlobalFree, COLORREF, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    AlphaBlend, BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW, CreatePen,
    CreateRoundRectRgn, CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect,
    GetDC, GetDeviceCaps, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, ReleaseDC, RoundRect,
    SelectObject, SetBkMode, SetTextColor, SetWindowRgn, UpdateWindow, AC_SRC_OVER, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DT_CENTER, DT_LEFT, DT_SINGLELINE, DT_VCENTER,
    FF_SWISS, FW_SEMIBOLD, HBITMAP, HBRUSH, HGDIOBJ, LOGPIXELSX, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_DWORD,
    RRF_RT_REG_SZ,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    GetSystemMetrics, LoadCursorW, PostQuitMessage, RegisterClassW, SetCursor, SetForegroundWindow,
    SetLayeredWindowAttributes, SetWindowPos, ShowWindow, TranslateMessage, UnregisterClassW,
    HCURSOR, HWND_TOPMOST, IDC_CROSS, LWA_ALPHA, MSG, SM_CXSCREEN, SM_CXVIRTUALSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_NOACTIVATE, SWP_NOSIZE, SW_SHOW,
    WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const CF_UNICODETEXT: u32 = 13;

extern "system" {
    fn GetAsyncKeyState(vkey: i32) -> i16;
    fn SetCapture(hwnd: isize) -> isize;
    fn ReleaseCapture() -> i32;
}

struct FlagReset(&'static AtomicBool);
impl Drop for FlagReset {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

struct MtaComGuard(bool);
impl MtaComGuard {
    fn new() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self(hr.is_ok())
    }
}
impl Drop for MtaComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Read a `REG_DWORD` from `HKCU` directly via Win32 Registry API (zero `reg.exe` subprocesses).
fn query_reg_dword(subkey: &str, value_name: &str) -> Option<u32> {
    let w_sub = to_wide_null(subkey);
    let w_val = to_wide_null(value_name);
    let mut data: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(w_sub.as_ptr()),
            PCWSTR(w_val.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    if status.0 == 0 {
        Some(data)
    } else {
        None
    }
}

/// Detect the exact Windows Taskbar RGB color (respects accent color on taskbar + Dark/Light mode).
pub fn get_taskbar_color() -> TaskbarColor {
    let personalize = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    let dwm = r"Software\Microsoft\Windows\DWM";

    let light_taskbar = query_reg_dword(personalize, "SystemUsesLightTheme").unwrap_or(0) == 1;
    let color_prev = query_reg_dword(personalize, "ColorPrevalence").unwrap_or(0) == 1;

    if color_prev {
        if let Some(accent) = query_reg_dword(dwm, "AccentColor") {
            // DWM AccentColor is stored as 0xAABBGGRR
            let r = (accent & 0xFF) as u8;
            let g = ((accent >> 8) & 0xFF) as u8;
            let b = ((accent >> 16) & 0xFF) as u8;
            let lum = 0.299 * (r as f32) + 0.587 * (g as f32) + 0.114 * (b as f32);
            return TaskbarColor {
                r,
                g,
                b,
                is_light: lum > 155.0,
            };
        }
    }

    if light_taskbar {
        TaskbarColor {
            r: 243,
            g: 243,
            b: 243,
            is_light: true,
        }
    } else {
        TaskbarColor {
            r: 28,
            g: 28,
            b: 28,
            is_light: false,
        }
    }
}

/// Check if "Pyra" is registered in `HKCU\...\Run` natively via `RegGetValueW` (zero `reg.exe`).
pub fn is_autostart_enabled() -> bool {
    let w_sub = to_wide_null(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let w_val = to_wide_null("Pyra");
    let mut size: u32 = 0;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(w_sub.as_ptr()),
            PCWSTR(w_val.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        )
    };
    status.0 == 0 && size > 0
}

/// Add or cleanly remove "Pyra" from `HKCU\...\Run` natively (no admin, no `reg.exe`, zero residue when OFF).
pub fn set_autostart(enabled: bool) -> bool {
    let w_sub = to_wide_null(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let w_val = to_wide_null("Pyra");
    if enabled {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let val = format!("\"{}\"", exe.to_string_lossy());
        let w_data = to_wide_null(&val);
        let status = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                PCWSTR(w_sub.as_ptr()),
                PCWSTR(w_val.as_ptr()),
                REG_SZ.0,
                Some(w_data.as_ptr() as *const c_void),
                (w_data.len() * std::mem::size_of::<u16>()) as u32,
            )
        };
        status.0 == 0
    } else {
        unsafe {
            let _ = RegDeleteKeyValueW(
                HKEY_CURRENT_USER,
                PCWSTR(w_sub.as_ptr()),
                PCWSTR(w_val.as_ptr()),
            );
        }
        true
    }
}

/// Copy UTF-8 text to Windows clipboard natively via `CF_UNICODETEXT` (zero `powershell.exe` spawn).
pub fn copy_to_clipboard(text: &str) -> bool {
    let wide = to_wide_null(text);
    let byte_len = wide.len() * std::mem::size_of::<u16>();

    unsafe {
        let mut opened = false;
        for _ in 0..5 {
            if OpenClipboard(None).is_ok() {
                opened = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if !opened {
            return false;
        }

        let _ = EmptyClipboard();
        let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) else {
            let _ = CloseClipboard();
            return false;
        };
        let ptr = GlobalLock(hmem) as *mut u16;
        if ptr.is_null() {
            let _ = GlobalFree(Some(hmem));
            let _ = CloseClipboard();
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        let _ = GlobalUnlock(hmem);

        let ok = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(hmem.0 as *mut c_void))).is_ok();
        if !ok {
            let _ = GlobalFree(Some(hmem));
        }
        let _ = CloseClipboard();
        ok
    }
}

// =========================================================================
// Shared Single-Copy Screen DIB Snapshot (Multi-Monitor + DPI Aware)
// =========================================================================

static OVERLAY_ACTIVE: AtomicBool = AtomicBool::new(false);
static OCR_RUNNING: AtomicBool = AtomicBool::new(false);

/// Owns a single top-down 32-bit BGRA virtual desktop `HBITMAP` + direct CPU pixel pointer.
/// Eliminates redundant `.to_vec()` and `.clone()` full-screen copies!
struct DesktopDib {
    virt_x: i32,
    virt_y: i32,
    virt_w: i32,
    virt_h: i32,
    hbm: HBITMAP,
    bits: *const u8,
    byte_len: usize,
    scale: f32,
}

impl DesktopDib {
    unsafe fn sample_rgb(&self, screen_x: i32, screen_y: i32) -> (u8, u8, u8) {
        if self.bits.is_null() || self.virt_w <= 0 || self.virt_h <= 0 {
            return (0, 0, 0);
        }
        let lx = (screen_x - self.virt_x).clamp(0, self.virt_w - 1);
        let ly = (screen_y - self.virt_y).clamp(0, self.virt_h - 1);
        let off = ((ly as usize) * (self.virt_w as usize) + (lx as usize)) * 4;
        if off + 2 < self.byte_len {
            let p = self.bits.add(off);
            (*p.add(2), *p.add(1), *p)
        } else {
            (0, 0, 0)
        }
    }

    unsafe fn pixels_slice(&self) -> &[u8] {
        if self.bits.is_null() || self.byte_len == 0 {
            &[]
        } else {
            std::slice::from_raw_parts(self.bits, self.byte_len)
        }
    }
}

impl Drop for DesktopDib {
    fn drop(&mut self) {
        if !self.hbm.0.is_null() {
            unsafe {
                let _ = DeleteObject(self.hbm.into());
            }
        }
    }
}

fn wait_for_lmb_release() {
    const VK_LBUTTON: i32 = 0x01;
    for _ in 0..40 {
        unsafe {
            if (GetAsyncKeyState(VK_LBUTTON) as u16 & 0x8000) == 0 {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(16));
    }
}

fn capture_virtual_desktop_dib() -> Option<DesktopDib> {
    unsafe {
        let virt_x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let virt_y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let virt_w = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
        let virt_h = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);

        let screen_dc = GetDC(None);
        if screen_dc.0.is_null() {
            return None;
        }
        let dpi = GetDeviceCaps(Some(screen_dc), LOGPIXELSX);
        let scale = (dpi as f32 / 96.0).clamp(1.0, 3.0);

        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: virt_w,
            biHeight: -virt_h, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let Ok(hbm) = CreateDIBSection(Some(screen_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(None, screen_dc);
            return None;
        };
        if bits.is_null() {
            let _ = DeleteObject(hbm.into());
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(None, screen_dc);
            return None;
        }
        let old_bm = SelectObject(mem_dc, hbm.into());
        let _ = BitBlt(
            mem_dc, 0, 0, virt_w, virt_h, Some(screen_dc), virt_x, virt_y, SRCCOPY,
        );
        SelectObject(mem_dc, old_bm);
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(None, screen_dc);

        let byte_len = (virt_w as usize).checked_mul(virt_h as usize)?.checked_mul(4)?;
        Some(DesktopDib {
            virt_x,
            virt_y,
            virt_w,
            virt_h,
            hbm,
            bits: bits as *const u8,
            byte_len,
            scale,
        })
    }
}

/// Create a tiny 1×1 black 32-bit DIB (4 bytes!) used with `AlphaBlend` to dim outside the OCR selection.
fn create_1x1_black_dib() -> Option<HBITMAP> {
    unsafe {
        let screen_dc = GetDC(None);
        if screen_dc.0.is_null() {
            return None;
        }
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: 1,
            biHeight: -1,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let hbm = CreateDIBSection(Some(screen_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok();
        let _ = ReleaseDC(None, screen_dc);
        if let Some(bm) = hbm {
            if !bits.is_null() {
                *(bits as *mut u32) = 0x0000_0000;
            }
            return Some(bm);
        }
        None
    }
}

// =========================================================================
// Fullscreen Color Picker (Crosshair + Floating #HEX Badge + Single DIB)
// =========================================================================

struct PickerState {
    dib: DesktopDib,
    badge_hwnd: HWND,
    badge_w: i32,
    badge_h: i32,
    curr_r: u8,
    curr_g: u8,
    curr_b: u8,
    picked_hex: Option<String>,
    pending_pick: bool,
    pending_cancel: bool,
    cross_cursor: HCURSOR,
}

thread_local! {
    static PICKER_STATE: RefCell<Option<PickerState>> = const { RefCell::new(None) };
}

#[derive(Clone, Copy)]
struct BadgeMoveInfo {
    hwnd: HWND,
    virt_x: i32,
    virt_y: i32,
    virt_w: i32,
    virt_h: i32,
    badge_w: i32,
    badge_h: i32,
    scale: f32,
}

fn position_badge_info(info: BadgeMoveInfo, cursor_x: i32, cursor_y: i32) {
    if info.hwnd.0.is_null() {
        return;
    }
    let gap = (18.0 * info.scale).round() as i32;
    let margin = (10.0 * info.scale).round() as i32;

    let pt = POINT {
        x: cursor_x,
        y: cursor_y,
    };
    let mut mon_left = info.virt_x;
    let mut mon_top = info.virt_y;
    let mut mon_right = info.virt_x + info.virt_w;
    let mut mon_bottom = info.virt_y + info.virt_h;
    unsafe {
        let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            mon_left = mi.rcMonitor.left;
            mon_top = mi.rcMonitor.top;
            mon_right = mi.rcMonitor.right;
            mon_bottom = mi.rcMonitor.bottom;
        }
    }

    let mut px = cursor_x + gap;
    let mut py = cursor_y + gap;
    if px + info.badge_w > mon_right - margin {
        px = cursor_x - info.badge_w - gap;
    }
    if py + info.badge_h > mon_bottom - margin {
        py = cursor_y - info.badge_h - gap;
    }
    px = px.clamp(mon_left + 4, (mon_right - info.badge_w - 4).max(mon_left + 4));
    py = py.clamp(mon_top + 4, (mon_bottom - info.badge_h - 4).max(mon_top + 4));

    unsafe {
        let _ = SetWindowPos(
            info.hwnd,
            Some(HWND_TOPMOST),
            px,
            py,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

unsafe extern "system" fn badge_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);

            // Copy all state out and drop RefCell borrow before any Win32/GDI call!
            let snap = PICKER_STATE.with(|cell| {
                cell.borrow().as_ref().map(|st| {
                    (
                        st.dib.scale,
                        st.badge_w,
                        st.badge_h,
                        st.curr_r,
                        st.curr_g,
                        st.curr_b,
                    )
                })
            });

            if let Some((s, w, h, curr_r, curr_g, curr_b)) = snap {
                let mem_dc = CreateCompatibleDC(Some(hdc));
                let mut bmi = BITMAPINFO::default();
                bmi.bmiHeader = BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                };
                let mut bits: *mut c_void = std::ptr::null_mut();
                if let Ok(hbm) = CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
                    let old_bm = SelectObject(mem_dc, hbm.into());

                    let bg_rect = RECT {
                        left: 0,
                        top: 0,
                        right: w,
                        bottom: h,
                    };
                    let bg_brush = CreateSolidBrush(COLORREF(0x0023_1F1F));
                    FillRect(mem_dc, &bg_rect, bg_brush);
                    let _ = DeleteObject(bg_brush.into());

                    let border_pen = CreatePen(PS_SOLID, 1, COLORREF(0x004A_4340));
                    let card_brush = CreateSolidBrush(COLORREF(0x0023_1F1F));
                    let old_pen = SelectObject(mem_dc, border_pen.into());
                    let old_br = SelectObject(mem_dc, card_brush.into());
                    let rad = (18.0 * s).round() as i32;
                    let _ = RoundRect(mem_dc, 0, 0, w, h, rad, rad);
                    SelectObject(mem_dc, old_pen);
                    SelectObject(mem_dc, old_br);
                    let _ = DeleteObject(border_pen.into());
                    let _ = DeleteObject(card_brush.into());

                    let pad = (8.0 * s).round() as i32;
                    let sw = (28.0 * s).round() as i32;
                    let sw_rad = (10.0 * s).round() as i32;
                    let sw_col = COLORREF(
                        (curr_r as u32) | ((curr_g as u32) << 8) | ((curr_b as u32) << 16),
                    );
                    let lum = 0.299 * curr_r as f32 + 0.587 * curr_g as f32 + 0.114 * curr_b as f32;
                    let sw_border_col = if lum < 60.0 {
                        COLORREF(0x0066_605A)
                    } else {
                        COLORREF(0x0022_1F1E)
                    };
                    let sw_pen = CreatePen(PS_SOLID, 1, sw_border_col);
                    let sw_brush = CreateSolidBrush(sw_col);
                    let op2 = SelectObject(mem_dc, sw_pen.into());
                    let ob2 = SelectObject(mem_dc, sw_brush.into());
                    let _ = RoundRect(mem_dc, pad, pad, pad + sw, pad + sw, sw_rad, sw_rad);
                    SelectObject(mem_dc, op2);
                    SelectObject(mem_dc, ob2);
                    let _ = DeleteObject(sw_pen.into());
                    let _ = DeleteObject(sw_brush.into());

                    let hex = format!("#{:02X}{:02X}{:02X}", curr_r, curr_g, curr_b);
                    let mut hex_w: Vec<u16> = hex.encode_utf16().collect();
                    let font_h = -((14.0 * s).round() as i32);
                    let face = to_wide_null("Segoe UI");
                    let hfont = CreateFontW(
                        font_h,
                        0,
                        0,
                        0,
                        FW_SEMIBOLD.0 as i32,
                        0,
                        0,
                        0,
                        DEFAULT_CHARSET,
                        OUT_DEFAULT_PRECIS,
                        CLIP_DEFAULT_PRECIS,
                        CLEARTYPE_QUALITY,
                        (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
                        PCWSTR(face.as_ptr()),
                    );
                    let old_font = SelectObject(mem_dc, HGDIOBJ(hfont.0));
                    SetBkMode(mem_dc, TRANSPARENT);
                    SetTextColor(mem_dc, COLORREF(0x00FA_F6F4));
                    let mut tr = RECT {
                        left: pad + sw + (10.0 * s).round() as i32,
                        top: 0,
                        right: w - (8.0 * s).round() as i32,
                        bottom: h,
                    };
                    DrawTextW(mem_dc, &mut hex_w, &mut tr, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                    SelectObject(mem_dc, old_font);
                    let _ = DeleteObject(hfont.into());

                    let _ = BitBlt(hdc, 0, 0, w, h, Some(mem_dc), 0, 0, SRCCOPY);
                    SelectObject(mem_dc, old_bm);
                    let _ = DeleteObject(hbm.into());
                } else {
                    let br: HBRUSH = CreateSolidBrush(COLORREF(0x0023_1F1F));
                    let r = RECT {
                        left: 0,
                        top: 0,
                        right: w,
                        bottom: h,
                    };
                    FillRect(hdc, &r, br);
                    let _ = DeleteObject(br.into());
                }
                let _ = DeleteDC(mem_dc);
            }

            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_SETCURSOR => {
            let cursor = PICKER_STATE.with(|cell| cell.borrow().as_ref().map(|st| st.cross_cursor));
            if let Some(c) = cursor {
                SetCursor(Some(c));
                LRESULT(1)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEMOVE => {
            let mut pt = POINT::default();
            if GetCursorPos(&mut pt).is_ok() {
                let badge_info = PICKER_STATE.with(|cell| {
                    let mut borrow = cell.borrow_mut();
                    let st = borrow.as_mut()?;
                    let (r, g, b) = st.dib.sample_rgb(pt.x, pt.y);
                    st.curr_r = r;
                    st.curr_g = g;
                    st.curr_b = b;
                    Some(BadgeMoveInfo {
                        hwnd: st.badge_hwnd,
                        virt_x: st.dib.virt_x,
                        virt_y: st.dib.virt_y,
                        virt_w: st.dib.virt_w,
                        virt_h: st.dib.virt_h,
                        badge_w: st.badge_w,
                        badge_h: st.badge_h,
                        scale: st.dib.scale,
                    })
                });
                if let Some(info) = badge_info {
                    position_badge_info(info, pt.x, pt.y);
                    if !info.hwnd.0.is_null() {
                        let _ = InvalidateRect(Some(info.hwnd), None, false);
                        let _ = UpdateWindow(info.hwnd);
                    }
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            PICKER_STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    let (r, g, b) = st.dib.sample_rgb(pt.x, pt.y);
                    st.picked_hex = Some(format!("#{:02X}{:02X}{:02X}", r, g, b));
                    st.pending_pick = true;
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let done = PICKER_STATE.with(|cell| {
                cell.borrow().as_ref().map(|s| s.pending_pick).unwrap_or(false)
            });
            if done {
                let _ = ReleaseCapture();
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            PICKER_STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    st.pending_cancel = true;
                }
            });
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let cancel = PICKER_STATE.with(|cell| {
                cell.borrow().as_ref().map(|s| s.pending_cancel).unwrap_or(false)
            });
            if cancel {
                let _ = ReleaseCapture();
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 == 0x1B {
                PICKER_STATE.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        st.picked_hex = None;
                        st.pending_cancel = true;
                    }
                });
                let _ = ReleaseCapture();
                let _ = DestroyWindow(hwnd);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn pick_screen_color() -> Option<String> {
    if OVERLAY_ACTIVE.swap(true, Ordering::SeqCst) {
        return None;
    }
    let _active_guard = FlagReset(&OVERLAY_ACTIVE);
    wait_for_lmb_release();

    let dib = capture_virtual_desktop_dib()?;
    let virt_x = dib.virt_x;
    let virt_y = dib.virt_y;
    let virt_w = dib.virt_w;
    let virt_h = dib.virt_h;
    let scale = dib.scale;

    let picked = unsafe {
        let hinst_raw = GetModuleHandleW(None).ok()?;
        let hinst = HINSTANCE(hinst_raw.0);
        let cross_cursor = LoadCursorW(None, IDC_CROSS).ok()?;

        let overlay_cls = to_wide_null("XColorPickerOverlay");
        let badge_cls = to_wide_null("XColorPickerBadge");
        let empty_title = to_wide_null("");

        let wc_ov = WNDCLASSW {
            lpfnWndProc: Some(overlay_wnd_proc),
            hInstance: hinst,
            hCursor: cross_cursor,
            lpszClassName: PCWSTR(overlay_cls.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc_ov);

        let wc_bg = WNDCLASSW {
            lpfnWndProc: Some(badge_wnd_proc),
            hInstance: hinst,
            lpszClassName: PCWSTR(badge_cls.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc_bg);

        let badge_w = (128.0 * scale).round() as i32;
        let badge_h = (44.0 * scale).round() as i32;

        let Ok(overlay_hwnd) = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            PCWSTR(overlay_cls.as_ptr()),
            PCWSTR(empty_title.as_ptr()),
            WS_POPUP,
            virt_x,
            virt_y,
            virt_w,
            virt_h,
            None,
            None,
            Some(hinst),
            None,
        ) else {
            let _ = UnregisterClassW(PCWSTR(overlay_cls.as_ptr()), Some(hinst));
            let _ = UnregisterClassW(PCWSTR(badge_cls.as_ptr()), Some(hinst));
            return None;
        };
        let _ = SetLayeredWindowAttributes(overlay_hwnd, COLORREF(0), 1, LWA_ALPHA);

        let badge_hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            PCWSTR(badge_cls.as_ptr()),
            PCWSTR(empty_title.as_ptr()),
            WS_POPUP,
            0,
            0,
            badge_w,
            badge_h,
            None,
            None,
            Some(hinst),
            None,
        )
        .unwrap_or_default();

        if !badge_hwnd.0.is_null() {
            let rgn_rad = (20.0 * scale).round() as i32;
            let rgn = CreateRoundRectRgn(0, 0, badge_w + 1, badge_h + 1, rgn_rad, rgn_rad);
            let _ = SetWindowRgn(badge_hwnd, Some(rgn), true);
        }

        let mut init_pt = POINT::default();
        let _ = GetCursorPos(&mut init_pt);
        let (r, g, b) = dib.sample_rgb(init_pt.x, init_pt.y);
        let init_info = BadgeMoveInfo {
            hwnd: badge_hwnd,
            virt_x,
            virt_y,
            virt_w,
            virt_h,
            badge_w,
            badge_h,
            scale,
        };
        PICKER_STATE.with(|cell| {
            *cell.borrow_mut() = Some(PickerState {
                dib,
                badge_hwnd,
                badge_w,
                badge_h,
                curr_r: r,
                curr_g: g,
                curr_b: b,
                picked_hex: None,
                pending_pick: false,
                pending_cancel: false,
                cross_cursor,
            });
        });
        position_badge_info(init_info, init_pt.x, init_pt.y);

        let _ = ShowWindow(overlay_hwnd, SW_SHOW);
        let _ = SetForegroundWindow(overlay_hwnd);
        let _ = SetCapture(overlay_hwnd.0 as isize);
        SetCursor(Some(cross_cursor));

        if !badge_hwnd.0.is_null() {
            let _ = ShowWindow(badge_hwnd, SW_SHOW);
            let _ = InvalidateRect(Some(badge_hwnd), None, false);
            let _ = UpdateWindow(badge_hwnd);
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if !badge_hwnd.0.is_null() {
            let _ = DestroyWindow(badge_hwnd);
        }
        let _ = UnregisterClassW(PCWSTR(overlay_cls.as_ptr()), Some(hinst));
        let _ = UnregisterClassW(PCWSTR(badge_cls.as_ptr()), Some(hinst));

        PICKER_STATE.with(|cell| cell.borrow_mut().take().and_then(|st| st.picked_hex))
    };

    if let Some(ref hex) = picked {
        let _ = copy_to_clipboard(hex);
    }
    picked
}

// =========================================================================
// Screen Region OCR (Single-Copy Desktop DIB + AlphaBlend Dim + Native WinRT)
// =========================================================================

struct OcrOverlayState {
    dib: DesktopDib,
    dim_1x1_hbm: HBITMAP, // 4-byte black pixel blended via AlphaBlend (saves 3 full-screen copies!)
    dragging: bool,
    start_x: i32,
    start_y: i32,
    curr_x: i32,
    curr_y: i32,
    sel_rect: Option<RECT>,
    canceled: bool,
    hint: String,
    cross_cursor: HCURSOR,
}

impl Drop for OcrOverlayState {
    fn drop(&mut self) {
        if !self.dim_1x1_hbm.0.is_null() {
            unsafe {
                let _ = DeleteObject(self.dim_1x1_hbm.into());
            }
        }
    }
}

thread_local! {
    static OCR_STATE: RefCell<Option<OcrOverlayState>> = const { RefCell::new(None) };
}

fn normalized_rect(x1: i32, y1: i32, x2: i32, y2: i32) -> RECT {
    RECT {
        left: x1.min(x2),
        top: y1.min(y2),
        right: x1.max(x2),
        bottom: y1.max(y2),
    }
}

fn union_rect(a: RECT, b: RECT) -> RECT {
    RECT {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    }
}

fn intersect_rect(a: RECT, b: RECT) -> Option<RECT> {
    let r = RECT {
        left: a.left.max(b.left),
        top: a.top.max(b.top),
        right: a.right.min(b.right),
        bottom: a.bottom.min(b.bottom),
    };
    if r.right > r.left && r.bottom > r.top {
        Some(r)
    } else {
        None
    }
}

/// Paint a dimmed strip (`orig_hbm` + `AlphaBlend` 1×1 black) intersecting `clip`.
unsafe fn paint_dimmed_strip(
    hdc: windows::Win32::Graphics::Gdi::HDC,
    orig_dc: windows::Win32::Graphics::Gdi::HDC,
    dim_dc: windows::Win32::Graphics::Gdi::HDC,
    strip: RECT,
    clip: RECT,
    blend: BLENDFUNCTION,
) {
    let Some(r) = intersect_rect(strip, clip) else {
        return;
    };
    let w = r.right - r.left;
    let h = r.bottom - r.top;
    let _ = BitBlt(hdc, r.left, r.top, w, h, Some(orig_dc), r.left, r.top, SRCCOPY);
    let _ = AlphaBlend(hdc, r.left, r.top, w, h, dim_dc, 0, 0, 1, 1, blend);
}

/// Crop BGRA region directly from the desktop DIB with safe bounds clamping (fixes edge panic!),
/// 2× bilinear upscaling for small regions, 16px background padding, and dark-mode auto-inversion.
/// Output stays purely in RAM as BGRA8 for direct WinRT `OcrEngine` consumption (zero temp BMP file!).
fn extract_crop_bgra_for_ocr(
    src: &[u8],
    src_w: i32,
    src_h: i32,
    rect: RECT,
) -> Option<(u32, u32, Vec<u8>)> {
    if src_w <= 0 || src_h <= 0 {
        return None;
    }
    let max_x = src_w - 1;
    let max_y = src_h - 1;
    let x0 = rect.left.clamp(0, max_x);
    let y0 = rect.top.clamp(0, max_y);
    let x1 = rect.right.clamp(x0 + 1, src_w);
    let y1 = rect.bottom.clamp(y0 + 1, src_h);
    let cw = (x1 - x0) as usize;
    let ch = (y1 - y0) as usize;
    let src_w_u = src_w as usize;
    if cw < 4 || ch < 4 || src.len() < src_w_u.checked_mul(src_h as usize)?.checked_mul(4)? {
        return None;
    }

    // Estimate background color/luminance from top and bottom edges of the crop
    let mut bg_r = 0u64;
    let mut bg_g = 0u64;
    let mut bg_b = 0u64;
    let mut bg_n = 0u64;
    let step = (cw / 40).max(1);
    for cx in (0..cw).step_by(step) {
        for &cy in &[0usize, ch - 1] {
            let off = ((y0 as usize + cy) * src_w_u + (x0 as usize + cx)) * 4;
            bg_b += src[off] as u64;
            bg_g += src[off + 1] as u64;
            bg_r += src[off + 2] as u64;
            bg_n += 1;
        }
    }
    let avg_b = if bg_n > 0 { (bg_b / bg_n) as u8 } else { 255 };
    let avg_g = if bg_n > 0 { (bg_g / bg_n) as u8 } else { 255 };
    let avg_r = if bg_n > 0 { (bg_r / bg_n) as u8 } else { 255 };
    let bg_lum = 0.299 * avg_r as f32 + 0.587 * avg_g as f32 + 0.114 * avg_b as f32;
    let invert = bg_lum < 115.0;

    let (pad_b, pad_g, pad_r) = if invert {
        (
            255u8.saturating_sub(avg_b),
            255u8.saturating_sub(avg_g),
            255u8.saturating_sub(avg_r),
        )
    } else {
        (avg_b, avg_g, avg_r)
    };

    let upscale = if ch < 220 && cw < 1200 { 2usize } else { 1usize };
    let pad_px = 16usize;
    let content_w = cw * upscale;
    let content_h = ch * upscale;
    let out_w = content_w + pad_px * 2;
    let out_h = content_h + pad_px * 2;
    let total_bytes = out_w.checked_mul(out_h)?.checked_mul(4)?;
    let mut out = vec![0u8; total_bytes];

    let sample = |fx: f32, fy: f32| -> (u8, u8, u8) {
        let sx = fx.clamp(0.0, (cw - 1) as f32);
        let sy = fy.clamp(0.0, (ch - 1) as f32);
        let ix = sx.floor() as usize;
        let iy = sy.floor() as usize;
        let ix1 = (ix + 1).min(cw - 1);
        let iy1 = (iy + 1).min(ch - 1);
        let tx = sx - ix as f32;
        let ty = sy - iy as f32;

        let px = |cx: usize, cy: usize| -> (f32, f32, f32) {
            let off = ((y0 as usize + cy) * src_w_u + (x0 as usize + cx)) * 4;
            (src[off] as f32, src[off + 1] as f32, src[off + 2] as f32)
        };
        let (b00, g00, r00) = px(ix, iy);
        let (b10, g10, r10) = px(ix1, iy);
        let (b01, g01, r01) = px(ix, iy1);
        let (b11, g11, r11) = px(ix1, iy1);

        let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let mut b = lerp(lerp(b00, b10, tx), lerp(b01, b11, tx), ty)
            .round()
            .clamp(0.0, 255.0) as u8;
        let mut g = lerp(lerp(g00, g10, tx), lerp(g01, g11, tx), ty)
            .round()
            .clamp(0.0, 255.0) as u8;
        let mut r = lerp(lerp(r00, r10, tx), lerp(r01, r11, tx), ty)
            .round()
            .clamp(0.0, 255.0) as u8;
        if invert {
            b = 255 - b;
            g = 255 - g;
            r = 255 - r;
        }
        (b, g, r)
    };

    for oy in 0..out_h {
        let in_y = oy >= pad_px && oy < pad_px + content_h;
        let cy = oy.saturating_sub(pad_px);
        let row_base = oy * out_w * 4;
        for ox in 0..out_w {
            let (b, g, r) = if in_y && ox >= pad_px && ox < pad_px + content_w {
                let cx = ox - pad_px;
                if upscale == 1 {
                    let off = ((y0 as usize + cy) * src_w_u + (x0 as usize + cx)) * 4;
                    let (mut b, mut g, mut r) = (src[off], src[off + 1], src[off + 2]);
                    if invert {
                        b = 255 - b;
                        g = 255 - g;
                        r = 255 - r;
                    }
                    (b, g, r)
                } else {
                    sample(cx as f32 / upscale as f32, cy as f32 / upscale as f32)
                }
            } else {
                (pad_b, pad_g, pad_r)
            };
            let dst = row_base + ox * 4;
            out[dst] = b;
            out[dst + 1] = g;
            out[dst + 2] = r;
            out[dst + 3] = 255;
        }
    }

    Some((out_w as u32, out_h as u32, out))
}

unsafe extern "system" fn ocr_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_SETCURSOR => {
            let cursor = OCR_STATE.with(|cell| cell.borrow().as_ref().map(|st| st.cross_cursor));
            if let Some(c) = cursor {
                SetCursor(Some(c));
                LRESULT(1)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);

            // Copy all state out and drop RefCell borrow before any GDI call
            let snap = OCR_STATE.with(|cell| {
                cell.borrow().as_ref().map(|st| {
                    (
                        st.dib.virt_x,
                        st.dib.virt_y,
                        st.dib.virt_w,
                        st.dib.virt_h,
                        st.dib.scale,
                        st.dib.hbm,
                        st.dim_1x1_hbm,
                        st.dragging,
                        st.start_x,
                        st.start_y,
                        st.curr_x,
                        st.curr_y,
                        st.hint.clone(),
                    )
                })
            });

            if let Some((
                virt_x,
                virt_y,
                virt_w,
                virt_h,
                s,
                orig_hbm,
                dim_1x1_hbm,
                dragging,
                start_x,
                start_y,
                curr_x,
                curr_y,
                hint,
            )) = snap
            {
                let rc = ps.rcPaint;
                let orig_dc = CreateCompatibleDC(Some(hdc));
                let old_orig = SelectObject(orig_dc, orig_hbm.into());
                let dim_dc = CreateCompatibleDC(Some(hdc));
                let old_dim = SelectObject(dim_dc, dim_1x1_hbm.into());
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 115, // ~45% dark dim
                    AlphaFormat: 0,
                };

                if dragging {
                    let sr = normalized_rect(start_x, start_y, curr_x, curr_y);
                    // Paint the 4 dimmed strips outside `sr` intersecting `rc` (zero full-screen copy!)
                    let top_s = RECT { left: 0, top: 0, right: virt_w, bottom: sr.top };
                    let bot_s = RECT { left: 0, top: sr.bottom, right: virt_w, bottom: virt_h };
                    let left_s = RECT { left: 0, top: sr.top, right: sr.left, bottom: sr.bottom };
                    let right_s = RECT { left: sr.right, top: sr.top, right: virt_w, bottom: sr.bottom };
                    paint_dimmed_strip(hdc, orig_dc, dim_dc, top_s, rc, blend);
                    paint_dimmed_strip(hdc, orig_dc, dim_dc, bot_s, rc, blend);
                    paint_dimmed_strip(hdc, orig_dc, dim_dc, left_s, rc, blend);
                    paint_dimmed_strip(hdc, orig_dc, dim_dc, right_s, rc, blend);

                    if let Some(br_rc) = intersect_rect(sr, rc) {
                        let _ = BitBlt(
                            hdc,
                            br_rc.left,
                            br_rc.top,
                            br_rc.right - br_rc.left,
                            br_rc.bottom - br_rc.top,
                            Some(orig_dc),
                            br_rc.left,
                            br_rc.top,
                            SRCCOPY,
                        );
                    }

                    if sr.right > sr.left && sr.bottom > sr.top {
                        let border_br = CreateSolidBrush(COLORREF(0x00FF_840A)); // #0A84FF
                        let t = 2i32;
                        let top_r = RECT { left: sr.left, top: sr.top, right: sr.right, bottom: sr.top + t };
                        let bot_r = RECT { left: sr.left, top: (sr.bottom - t).max(sr.top), right: sr.right, bottom: sr.bottom };
                        let left_r = RECT { left: sr.left, top: sr.top, right: sr.left + t, bottom: sr.bottom };
                        let right_r = RECT { left: (sr.right - t).max(sr.left), top: sr.top, right: sr.right, bottom: sr.bottom };
                        FillRect(hdc, &top_r, border_br);
                        FillRect(hdc, &bot_r, border_br);
                        FillRect(hdc, &left_r, border_br);
                        FillRect(hdc, &right_r, border_br);
                        let _ = DeleteObject(border_br.into());
                    }
                } else {
                    paint_dimmed_strip(
                        hdc,
                        orig_dc,
                        dim_dc,
                        RECT { left: 0, top: 0, right: virt_w, bottom: virt_h },
                        rc,
                        blend,
                    );

                    if !hint.is_empty() {
                        let pill_w = ((if hint.chars().count() > 40 { 370.0 } else { 260.0 }) * s).round() as i32;
                        let pill_h = (32.0 * s).round() as i32;
                        let primary_cx = -virt_x + (GetSystemMetrics(SM_CXSCREEN) / 2);
                        let px = primary_cx - pill_w / 2;
                        let py = -virt_y + (22.0 * s).round() as i32;

                        let pill_br = CreateSolidBrush(COLORREF(0x0022_1C1A));
                        let pill_pen = CreatePen(PS_SOLID, 1, COLORREF(0x0052_4945));
                        let op = SelectObject(hdc, pill_pen.into());
                        let ob = SelectObject(hdc, pill_br.into());
                        let _ = RoundRect(hdc, px, py, px + pill_w, py + pill_h, pill_h, pill_h);
                        SelectObject(hdc, op);
                        SelectObject(hdc, ob);
                        let _ = DeleteObject(pill_pen.into());
                        let _ = DeleteObject(pill_br.into());

                        let font_h = -((12.5 * s).round() as i32);
                        let face = to_wide_null("Segoe UI");
                        let hfont = CreateFontW(
                            font_h,
                            0,
                            0,
                            0,
                            FW_SEMIBOLD.0 as i32,
                            0,
                            0,
                            0,
                            DEFAULT_CHARSET,
                            OUT_DEFAULT_PRECIS,
                            CLIP_DEFAULT_PRECIS,
                            CLEARTYPE_QUALITY,
                            (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
                            PCWSTR(face.as_ptr()),
                        );
                        let of = SelectObject(hdc, HGDIOBJ(hfont.0));
                        SetBkMode(hdc, TRANSPARENT);
                        SetTextColor(hdc, COLORREF(0x00F6_F2F0));
                        let mut hint_w: Vec<u16> = hint.encode_utf16().collect();
                        let mut tr = RECT {
                            left: px + 8,
                            top: py,
                            right: px + pill_w - 8,
                            bottom: py + pill_h,
                        };
                        DrawTextW(hdc, &mut hint_w, &mut tr, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                        SelectObject(hdc, of);
                        let _ = DeleteObject(hfont.into());
                    }
                }

                SelectObject(dim_dc, old_dim);
                let _ = DeleteDC(dim_dc);
                SelectObject(orig_dc, old_orig);
                let _ = DeleteDC(orig_dc);
            }

            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let mut pt = POINT::default();
            if GetCursorPos(&mut pt).is_ok() {
                OCR_STATE.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        let lx = pt.x - st.dib.virt_x;
                        let ly = pt.y - st.dib.virt_y;
                        st.dragging = true;
                        st.start_x = lx;
                        st.start_y = ly;
                        st.curr_x = lx;
                        st.curr_y = ly;
                    }
                });
                let _ = InvalidateRect(Some(hwnd), None, false);
                let _ = UpdateWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let mut pt = POINT::default();
            if GetCursorPos(&mut pt).is_ok() {
                let dirty = OCR_STATE.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        if !st.dragging {
                            return None;
                        }
                        let prev = normalized_rect(st.start_x, st.start_y, st.curr_x, st.curr_y);
                        st.curr_x = pt.x - st.dib.virt_x;
                        st.curr_y = pt.y - st.dib.virt_y;
                        let curr = normalized_rect(st.start_x, st.start_y, st.curr_x, st.curr_y);
                        let mut u = union_rect(prev, curr);
                        u.left = (u.left - 4).max(0);
                        u.top = (u.top - 4).max(0);
                        u.right = (u.right + 4).min(st.dib.virt_w);
                        u.bottom = (u.bottom + 4).min(st.dib.virt_h);
                        Some(u)
                    } else {
                        None
                    }
                });
                if let Some(r) = dirty {
                    let _ = InvalidateRect(Some(hwnd), Some(&r), false);
                    let _ = UpdateWindow(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let should_close = OCR_STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    if st.dragging {
                        st.curr_x = pt.x - st.dib.virt_x;
                        st.curr_y = pt.y - st.dib.virt_y;
                        st.dragging = false;
                        st.sel_rect = Some(normalized_rect(
                            st.start_x, st.start_y, st.curr_x, st.curr_y,
                        ));
                        return true;
                    }
                }
                false
            });
            if should_close {
                let _ = ReleaseCapture();
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            OCR_STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    st.canceled = true;
                }
            });
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let cancel = OCR_STATE.with(|cell| {
                cell.borrow().as_ref().map(|s| s.canceled).unwrap_or(false)
            });
            if cancel {
                let _ = ReleaseCapture();
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 == 0x1B {
                OCR_STATE.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        st.canceled = true;
                        st.sel_rect = None;
                    }
                });
                let _ = ReleaseCapture();
                let _ = DestroyWindow(hwnd);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn take_screenshot() {
    super::open_target("ms-screenclip:");
}

fn is_arabic_letter(ch: char) -> bool {
    ('\u{0621}'..='\u{064A}').contains(&ch) || ('\u{0671}'..='\u{06D3}').contains(&ch)
}

fn is_ltr_word(word: &str) -> bool {
    let mut has_ascii_alnum = false;
    for ch in word.chars() {
        if is_arabic_letter(ch) {
            return false;
        }
        if ch.is_ascii_alphanumeric() {
            has_ascii_alnum = true;
        }
    }
    has_ascii_alnum
}

/// Reconstruct logical reading order for a single OCR line from physical word bounding boxes.
/// `Windows.Media.Ocr` often concatenates Arabic words in visual left-to-right order inside
/// `line.Text()`, reversing Arabic sentences (e.g. "الملفات المعدلة" -> "المعدلة الملفات").
fn reconstruct_ocr_line_text(words: &[(f32, f32, String)], fallback_text: &str) -> (f32, String) {
    if words.is_empty() {
        return (0.0, fallback_text.to_string());
    }
    let avg_y = words.iter().map(|(_, y, _)| *y).sum::<f32>() / words.len() as f32;

    let mut ar_letters = 0usize;
    let mut latin_letters = 0usize;
    for (_, _, w) in words {
        for ch in w.chars() {
            if is_arabic_letter(ch) {
                ar_letters += 1;
            } else if ch.is_ascii_alphabetic() {
                latin_letters += 1;
            }
        }
    }

    let is_rtl = ar_letters > 0 && ar_letters >= latin_letters;
    let mut sorted = words.to_vec();
    if is_rtl {
        // Right-to-left physical order
        sorted.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        // Keep consecutive multi-word English/number runs in natural left-to-right order
        let mut i = 0;
        while i < sorted.len() {
            if is_ltr_word(&sorted[i].2) {
                let start = i;
                while i < sorted.len() && is_ltr_word(&sorted[i].2) {
                    i += 1;
                }
                if i - start > 1 {
                    sorted[start..i].reverse();
                }
            } else {
                i += 1;
            }
        }
    } else {
        // Left-to-right physical order
        sorted.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    }

    let line_text = sorted
        .into_iter()
        .map(|(_, _, w)| w)
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (avg_y, line_text)
}

fn recognize_with_engine(engine: &OcrEngine, bitmap: &SoftwareBitmap) -> Option<String> {
    let op = engine.RecognizeAsync(bitmap).ok()?;
    let res = super::media::await_async_timeout(&op, Duration::from_secs(10))?;
    let lines = res.Lines().ok()?;
    let count = lines.Size().ok()?;
    if count == 0 {
        return Some(String::new());
    }
    let mut rows: Vec<(f32, String)> = Vec::with_capacity(count as usize);
    for i in 0..count {
        if let Ok(line) = lines.GetAt(i) {
            let fallback = line.Text().map(|s| s.to_string_lossy()).unwrap_or_default();
            let mut word_boxes: Vec<(f32, f32, String)> = Vec::new();
            if let Ok(words) = line.Words() {
                let wc = words.Size().unwrap_or(0);
                word_boxes.reserve(wc as usize);
                for j in 0..wc {
                    if let Ok(word) = words.GetAt(j) {
                        let text = word
                            .Text()
                            .map(|s| s.to_string_lossy())
                            .unwrap_or_default();
                        if let Ok(rect) = word.BoundingRect() {
                            word_boxes.push((rect.X, rect.Y + rect.Height * 0.5, text));
                        }
                    }
                }
            }
            let (avg_y, reconstructed) = reconstruct_ocr_line_text(&word_boxes, &fallback);
            if !reconstructed.trim().is_empty() {
                rows.push((avg_y, reconstructed));
            }
        }
    }
    rows.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let parts: Vec<String> = rows.into_iter().map(|(_, t)| t).collect();
    Some(parts.join("\r\n").trim().to_string())
}

fn count_arabic_letters(text: &str) -> (usize, usize) {
    let mut ar = 0usize;
    let mut non_ws = 0usize;
    for ch in text.chars() {
        if !ch.is_whitespace() {
            non_ws += 1;
            if ('\u{0621}'..='\u{064A}').contains(&ch) {
                ar += 1;
            }
        }
    }
    (ar, non_ws)
}

/// Native offline Windows WinRT `OcrEngine` directly in Rust (zero `powershell.exe`, zero temp BMP!).
fn run_windows_ocr_native(w: u32, h: u32, bgra: &[u8], app_lang: &str) -> OcrResult {
    let _com = MtaComGuard::new();

    let writer = match DataWriter::new() {
        Ok(wr) => wr,
        Err(_) => {
            return OcrResult {
                ok: false,
                text: String::new(),
                message: "OCR unavailable".into(),
            }
        }
    };
    if writer.WriteBytes(bgra).is_err() {
        return OcrResult {
            ok: false,
            text: String::new(),
            message: "OCR buffer failed".into(),
        };
    }
    let Ok(buffer) = writer.DetachBuffer() else {
        return OcrResult {
            ok: false,
            text: String::new(),
            message: "OCR buffer failed".into(),
        };
    };
    let Ok(bitmap) = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        w as i32,
        h as i32,
        BitmapAlphaMode::Ignore,
    ) else {
        return OcrResult {
            ok: false,
            text: String::new(),
            message: "Bitmap conversion failed".into(),
        };
    };

    let pref = match app_lang {
        "ar" => "ar",
        "fr" => "fr",
        _ => "en",
    };

    let Ok(avail) = OcrEngine::AvailableRecognizerLanguages() else {
        return OcrResult {
            ok: false,
            text: String::new(),
            message: "No OCR language pack".into(),
        };
    };
    let lang_count = avail.Size().unwrap_or(0);
    if lang_count == 0 {
        return OcrResult {
            ok: false,
            text: String::new(),
            message: "No OCR language pack".into(),
        };
    }

    let mut pref_lang = None;
    let mut ar_lang = None;
    for i in 0..lang_count {
        if let Ok(lang_obj) = avail.GetAt(i) {
            let tag = lang_obj
                .LanguageTag()
                .map(|s: HSTRING| s.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if pref_lang.is_none() && tag.starts_with(pref) {
                pref_lang = Some((tag.clone(), lang_obj.clone()));
            }
            if ar_lang.is_none() && tag.starts_with("ar") {
                ar_lang = Some((tag, lang_obj));
            }
        }
    }

    let ar_text = if let Some((_, ref ar_obj)) = ar_lang {
        OcrEngine::TryCreateFromLanguage(ar_obj)
            .ok()
            .and_then(|eng| recognize_with_engine(&eng, &bitmap))
            .unwrap_or_default()
    } else {
        String::new()
    };

    let pref_text = if let Some((ref p_tag, ref p_obj)) = pref_lang {
        if ar_lang.as_ref().is_some_and(|(a_tag, _)| a_tag == p_tag) {
            ar_text.clone()
        } else {
            OcrEngine::TryCreateFromLanguage(p_obj)
                .ok()
                .and_then(|eng| recognize_with_engine(&eng, &bitmap))
                .unwrap_or_default()
        }
    } else {
        OcrEngine::TryCreateFromUserProfileLanguages()
            .ok()
            .and_then(|eng| recognize_with_engine(&eng, &bitmap))
            .unwrap_or_default()
    };

    let _ = bitmap.Close();

    let (ar_letters, ar_non_ws) = count_arabic_letters(&ar_text);
    let ar_ratio = if ar_non_ws > 0 {
        ar_letters as f32 / ar_non_ws as f32
    } else {
        0.0
    };

    let best = if pref == "ar" && !ar_text.is_empty() {
        ar_text
    } else if ar_letters >= 2 && ar_ratio >= 0.45 {
        ar_text
    } else if !pref_text.is_empty() {
        pref_text
    } else {
        ar_text
    };

    if best.is_empty() {
        OcrResult {
            ok: false,
            text: String::new(),
            message: "No text found".into(),
        }
    } else if copy_to_clipboard(&best) {
        OcrResult {
            ok: true,
            text: best,
            message: "Copied".into(),
        }
    } else {
        OcrResult {
            ok: false,
            text: best,
            message: "Clipboard copy failed".into(),
        }
    }
}

/// Freeze the screen with a single desktop DIB, let the user drag a selection rectangle,
/// crop in RAM (2× upscaled for small text), run native WinRT OCR, and copy text to clipboard.
pub fn capture_screen_ocr(lang: &str) -> Option<OcrResult> {
    if OVERLAY_ACTIVE.swap(true, Ordering::SeqCst) {
        return None;
    }
    let _active_guard = FlagReset(&OVERLAY_ACTIVE);
    if OCR_RUNNING.load(Ordering::SeqCst) {
        return None;
    }
    wait_for_lmb_release();

    let dib = capture_virtual_desktop_dib()?;
    let dim_1x1_hbm = create_1x1_black_dib()?;
    let virt_x = dib.virt_x;
    let virt_y = dib.virt_y;
    let virt_w = dib.virt_w;
    let virt_h = dib.virt_h;

    let crop = unsafe {
        let Some(hinst_raw) = GetModuleHandleW(None).ok() else {
            let _ = DeleteObject(dim_1x1_hbm.into());
            return None;
        };
        let hinst = HINSTANCE(hinst_raw.0);
        let Some(cross_cursor) = LoadCursorW(None, IDC_CROSS).ok() else {
            let _ = DeleteObject(dim_1x1_hbm.into());
            return None;
        };

        let cls = to_wide_null("XScreenOcrOverlay");
        let empty = to_wide_null("");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(ocr_wnd_proc),
            hInstance: hinst,
            hCursor: cross_cursor,
            lpszClassName: PCWSTR(cls.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            PCWSTR(cls.as_ptr()),
            PCWSTR(empty.as_ptr()),
            WS_POPUP,
            virt_x,
            virt_y,
            virt_w,
            virt_h,
            None,
            None,
            Some(hinst),
            None,
        ) else {
            let _ = UnregisterClassW(PCWSTR(cls.as_ptr()), Some(hinst));
            let _ = DeleteObject(dim_1x1_hbm.into());
            return None;
        };

        let hint = match lang {
            "ar" => "اسحب لتحديد النص · Esc للإلغاء".to_string(),
            "fr" => "Glissez pour sélectionner le texte · Échap pour annuler".to_string(),
            _ => "Drag to select text · Esc to cancel".to_string(),
        };

        OCR_STATE.with(|cell| {
            *cell.borrow_mut() = Some(OcrOverlayState {
                dib,
                dim_1x1_hbm,
                dragging: false,
                start_x: 0,
                start_y: 0,
                curr_x: 0,
                curr_y: 0,
                sel_rect: None,
                canceled: false,
                hint,
                cross_cursor,
            });
        });

        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetCapture(hwnd.0 as isize);
        SetCursor(Some(cross_cursor));
        let _ = InvalidateRect(Some(hwnd), None, false);
        let _ = UpdateWindow(hwnd);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = UnregisterClassW(PCWSTR(cls.as_ptr()), Some(hinst));

        OCR_STATE.with(|cell| {
            let st = cell.borrow_mut().take()?;
            if st.canceled {
                return None;
            }
            let rect = st.sel_rect?;
            if (rect.right - rect.left) < 8 || (rect.bottom - rect.top) < 8 {
                return None;
            }
            // Extract crop straight from the DIB while `st.dib` is still alive, then drop `st`!
            extract_crop_bgra_for_ocr(st.dib.pixels_slice(), st.dib.virt_w, st.dib.virt_h, rect)
        })
    };

    // Release OVERLAY_ACTIVE before running OCR, guard OCR_RUNNING so calls don't pile up
    drop(_active_guard);

    let (w, h, bgra) = crop?;
    if OCR_RUNNING.swap(true, Ordering::SeqCst) {
        return None;
    }
    let _ocr_guard = FlagReset(&OCR_RUNNING);
    Some(run_windows_ocr_native(w, h, &bgra, lang))
}
