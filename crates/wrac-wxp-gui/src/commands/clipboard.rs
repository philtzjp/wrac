use serde_json::json;
use wxp::WxpCommandHandler;

/// Registers a native clipboard bridge command for WebView frontends.
///
/// `navigator.clipboard.writeText` is unreliable inside DAW-hosted WebViews
/// (file:// origin, no secure context, host-controlled permissions), so the
/// frontend can fall back to `invoke("copy_to_clipboard", { text })` and rely
/// on the OS clipboard via this bridge.
pub fn register_clipboard_commands(command_handler: &WxpCommandHandler) {
    command_handler.register_sync("copy_to_clipboard", move |ctx| {
        let text = ctx.arg::<String>("text").map_err(|e| e.to_string())?;
        copy_text_to_clipboard(&text).map_err(|e| format!("copy_to_clipboard failed: {e}"))?;
        Ok::<_, String>(json!({ "ok": true }))
    });
}

#[cfg(target_os = "macos")]
fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
    use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
    use objc2_foundation::NSString;

    let ns_text = NSString::from_str(text);
    let pasteboard = NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    let ok = unsafe { pasteboard.setString_forType(&ns_text, NSPasteboardTypeString) };
    if ok {
        Ok(())
    } else {
        Err("NSPasteboard rejected the string".to_string())
    }
}

#[cfg(target_os = "windows")]
fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
    use std::ptr;
    // GlobalFree lives in Foundation in windows-sys 0.59; the rest are in Memory.
    use windows_sys::Win32::Foundation::{GlobalFree, HANDLE};
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{GHND, GlobalAlloc, GlobalLock, GlobalUnlock};
    use windows_sys::Win32::System::Ole::CF_UNICODETEXT;

    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_size = wide.len() * std::mem::size_of::<u16>();

    unsafe {
        let h_mem = GlobalAlloc(GHND, byte_size);
        if h_mem.is_null() {
            return Err("GlobalAlloc failed".to_string());
        }
        let dst = GlobalLock(h_mem) as *mut u16;
        if dst.is_null() {
            GlobalFree(h_mem);
            return Err("GlobalLock failed".to_string());
        }
        ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
        GlobalUnlock(h_mem);

        if OpenClipboard(ptr::null_mut()) == 0 {
            GlobalFree(h_mem);
            return Err("OpenClipboard failed".to_string());
        }
        EmptyClipboard();
        let set_handle = SetClipboardData(CF_UNICODETEXT as u32, h_mem as HANDLE);
        if set_handle.is_null() {
            GlobalFree(h_mem);
            CloseClipboard();
            return Err("SetClipboardData failed".to_string());
        }
        CloseClipboard();
        Ok(())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn copy_text_to_clipboard(_text: &str) -> Result<(), String> {
    Err("clipboard bridge is not implemented for this platform".to_string())
}
