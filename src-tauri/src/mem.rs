//! Less memory while the line is up (v1.25.0).
//!
//! Most of what ClipLine uses is WebView2 (browser, GPU and one renderer
//! process per window), and it is the same whether the line shows or not. A
//! rope that has been up for a while asks its WebView for the *low* memory
//! target: caches are dropped and pages that are not needed go out of the
//! working set. Scripts keep running, so clipboard events, folder watching
//! and reminders are not affected — unlike `TrySuspend`, which stops them and
//! must not be mixed with this. Before the rope shows it goes back to normal.
//!
//! Needs a WebView2 runtime from 2023 or later (`ICoreWebView2_19`); with an
//! older one nothing happens.

/// Up for this long before the memory is given back, so that a line that is
/// summoned again right away doesn't pay for it.
pub const AFTER_MS: u64 = 8_000;

/// Call on the main thread. Returns at once; the browser does the rest.
#[cfg(windows)]
pub fn set_low(w: &tauri::WebviewWindow, low: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    };
    use webview2_windows_core::Interface;
    let label = w.label().to_string();
    let _ = w.with_webview(move |v| {
        let level = if low {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
        } else {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
        };
        let done = unsafe {
            v.controller()
                .CoreWebView2()
                .and_then(|c| c.cast::<ICoreWebView2_19>())
                .and_then(|c| c.SetMemoryUsageTargetLevel(level))
        };
        let state = if low { "low" } else { "normal" };
        match done {
            Ok(()) => crate::winx::dlog(&format!("[mem] {label}: {state}")),
            Err(e) => crate::winx::dlog(&format!("[mem] {label}: {state} not set: {e}")),
        }
    });
}

#[cfg(not(windows))]
pub fn set_low(_w: &tauri::WebviewWindow, _low: bool) {}
