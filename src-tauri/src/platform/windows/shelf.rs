use crate::platform::common::encode_bgra_as_png_data_url;
use std::ffi::c_void;
use std::mem::size_of;
use std::path::Path;
use windows::core::{BOOL, PCWSTR};
use windows::Win32::Foundation::{GlobalFree, HANDLE, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, DROPFILES, SIIGBF_BIGGERSIZEOK,
    SIIGBF_RESIZETOFIT,
};

const CF_HDROP: u32 = 15;

/// Extract a real Windows Shell thumbnail (compact 64×64 PNG to keep config/memory tiny!).
pub fn extract_thumbnail(path: &Path) -> Option<String> {
    let wide: Vec<u16> = path
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    let _com = super::windows_ctl::ComGuard::apartment();
    unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
        let hbmp = factory
            .GetImage(
                SIZE { cx: 64, cy: 64 },
                SIIGBF_RESIZETOFIT | SIIGBF_BIGGERSIZEOK,
            )
            .ok()?;

        let mut bm = BITMAP::default();
        let got = GetObjectW(
            hbmp.into(),
            size_of::<BITMAP>() as i32,
            Some(&mut bm as *mut _ as *mut _),
        );
        if got == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
            let _ = DeleteObject(hbmp.into());
            return None;
        }

        let w = bm.bmWidth;
        let h = bm.bmHeight;
        let row_bytes = (w as usize) * 4;
        let pixel_size = row_bytes * (h as usize);
        let mut pixels = vec![0u8; pixel_size];

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                biSizeImage: pixel_size as u32,
                ..Default::default()
            },
            ..Default::default()
        };

        let hdc = GetDC(None);
        let lines = GetDIBits(
            hdc,
            hbmp,
            0,
            h as u32,
            Some(pixels.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        let _ = ReleaseDC(None, hdc);
        let _ = DeleteObject(hbmp.into());

        if lines == 0 {
            return None;
        }

        encode_bgra_as_png_data_url(w as u32, h as u32, &pixels)
    }
}

/// Copy an actual file into the Windows Clipboard (`CF_HDROP`) natively without spawning PowerShell.
pub fn copy_file_to_clipboard(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() || !Path::new(trimmed).exists() {
        return false;
    }
    let wide_path: Vec<u16> = trimmed
        .encode_utf16()
        .chain([0u16, 0u16]) // double-null terminated file list
        .collect();
    let header_bytes = size_of::<DROPFILES>();
    let total_bytes = header_bytes + wide_path.len() * size_of::<u16>();

    unsafe {
        let mut opened = false;
        for _ in 0..5 {
            if OpenClipboard(None).is_ok() {
                opened = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        if !opened {
            return false;
        }

        let _ = EmptyClipboard();
        let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, total_bytes) else {
            let _ = CloseClipboard();
            return false;
        };
        let ptr = GlobalLock(hmem) as *mut u8;
        if ptr.is_null() {
            let _ = GlobalFree(Some(hmem));
            let _ = CloseClipboard();
            return false;
        }

        let df = DROPFILES {
            pFiles: header_bytes as u32,
            pt: POINT { x: 0, y: 0 },
            fNC: BOOL(0),
            fWide: BOOL(1),
        };
        std::ptr::write_unaligned(ptr as *mut DROPFILES, df);
        std::ptr::copy_nonoverlapping(
            wide_path.as_ptr() as *const u8,
            ptr.add(header_bytes),
            wide_path.len() * size_of::<u16>(),
        );
        let _ = GlobalUnlock(hmem);

        let ok = SetClipboardData(CF_HDROP, Some(HANDLE(hmem.0 as *mut c_void))).is_ok();
        if !ok {
            let _ = GlobalFree(Some(hmem));
        }
        let _ = CloseClipboard();
        ok
    }
}
