//! 拖窗口边框时，系统对每一像素都发 WM_SIZE，wry 随即 SetBounds。
//! 页面排版慢于鼠标时，消息堆在界面线程上，窗口追不上光标，看起来像卡死。
//! 拖动期间先不把尺寸交给 WebView，松手再排一次。

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::WebviewWindow;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClientRect, SendMessageW, SIZE_RESTORED, WM_ENTERSIZEMOVE, WM_EXITSIZEMOVE, WM_SIZE, WM_USER,
};

const SUBCLASS_ID: usize = (WM_USER + 0x91) as usize;

static SIZING: AtomicBool = AtomicBool::new(false);

pub fn hold_webview_until_resize_ends(window: &WebviewWindow) {
    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    unsafe {
        SetWindowSubclass(hwnd.0 as HWND, Some(subclass_proc), SUBCLASS_ID, 0);
    }
}

unsafe extern "system" fn subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _uidsubclass: usize,
    _dwrefdata: usize,
) -> LRESULT {
    match msg {
        WM_ENTERSIZEMOVE => {
            SIZING.store(true, Ordering::Relaxed);
        }
        WM_EXITSIZEMOVE => {
            SIZING.store(false, Ordering::Relaxed);
            let result = DefSubclassProc(hwnd, msg, wparam, lparam);
            apply_size_once(hwnd);
            return result;
        }
        WM_SIZE if SIZING.load(Ordering::Relaxed) => {
            return 0;
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

unsafe fn apply_size_once(hwnd: HWND) {
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    if GetClientRect(hwnd, &mut rect) == 0 {
        return;
    }
    let width = (rect.right - rect.left) as isize;
    let height = (rect.bottom - rect.top) as isize;
    let packed = (height << 16) | (width & 0xffff);
    SendMessageW(hwnd, WM_SIZE, SIZE_RESTORED as WPARAM, packed);
}
