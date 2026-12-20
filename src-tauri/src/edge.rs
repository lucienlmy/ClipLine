//! The top edge, Windows side:
//!
//! * `foreground_fullscreen`: is the window in front covering a whole
//!   monitor (a video, a game, a slide show)? Hover does not summon the line
//!   over those. A maximised window is not full screen.
//! * The slide hint: while the pointer slides along the top edge in slide
//!   mode, a thin line in the accent colour runs from where the slide began
//!   to the pointer, with a tick where the line will drop. It is a native
//!   layered, click-through window (no WebView), so it never takes focus or
//!   eats a click meant for a tab underneath.
//!
//! On other platforms everything here is a no-op stub.

/// What the hint shows: physical pixels, virtual-desktop coordinates.
#[derive(Clone, Copy, PartialEq)]
pub struct Hint {
    pub x0: i32,     // where the slide began
    pub x: i32,      // the pointer
    pub target: i32, // the line drops when the pointer reaches here
    pub top: i32,    // the monitor's top edge
    pub scale: f64,
}

#[cfg(target_os = "windows")]
mod imp {
    use super::Hint;
    use once_cell::sync::Lazy;
    use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering::Relaxed};
    use std::sync::{Mutex, Once};

    use windows::core::w;
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, InvalidateRect, PAINTSTRUCT,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClassNameW, GetForegroundWindow,
        GetMessageW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsZoomed, PostMessageW,
        RegisterClassW, SetLayeredWindowAttributes, SetWindowPos, ShowWindow, TranslateMessage,
        HTTRANSPARENT, HWND_TOPMOST, LWA_ALPHA, LWA_COLORKEY, MSG, SWP_NOACTIVATE, SWP_SHOWWINDOW,
        SW_HIDE, WM_APP, WM_NCHITTEST, WM_PAINT, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };

    // ---- full screen -----------------------------------------------------

    pub fn foreground_fullscreen(mx: i32, my: i32, mw: i32, mh: i32) -> bool {
        if mw <= 0 || mh <= 0 {
            return false;
        }
        unsafe {
            let h = GetForegroundWindow();
            if h.0.is_null() || IsZoomed(h).as_bool() || IsIconic(h).as_bool() {
                return false;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid == std::process::id() {
                return false;
            }
            let mut buf = [0u16; 64];
            let n = GetClassNameW(h, &mut buf).max(0) as usize;
            let class = String::from_utf16_lossy(&buf[..n]);
            // The desktop and the taskbar cover the screen too.
            if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
                return false;
            }
            let mut r = RECT::default();
            if GetWindowRect(h, &mut r).is_err() {
                return false;
            }
            r.left <= mx && r.top <= my && r.right >= mx + mw && r.bottom >= my + mh
        }
    }

    // ---- slide hint ------------------------------------------------------

    const KEY: u32 = 0x00FF00FF; // magenta (COLORREF is 0x00BBGGRR): shown as transparent
    const MSG_SHOW: u32 = WM_APP + 1;
    const MSG_HIDE: u32 = WM_APP + 2;

    static HWND_V: AtomicIsize = AtomicIsize::new(0);
    static COLOR: AtomicU32 = AtomicU32::new(0x5777D9); // terra #d97757 as 0x00BBGGRR
    /// What the cursor thread asked for last (`None` = hidden), and the
    /// window's top-left corner the paint code draws relative to.
    static WANT: Lazy<Mutex<(Option<Hint>, i32, i32)>> = Lazy::new(|| Mutex::new((None, 0, 0)));
    static START: Once = Once::new();

    pub fn set_color(rgb: u32) {
        let (r, g, b) = ((rgb >> 16) & 0xFF, (rgb >> 8) & 0xFF, rgb & 0xFF);
        COLOR.store(r | (g << 8) | (b << 16), Relaxed);
    }

    fn hwnd() -> Option<HWND> {
        match HWND_V.load(Relaxed) {
            0 => None,
            v => Some(HWND(v as *mut _)),
        }
    }

    pub fn show(h: Hint) {
        START.call_once(start);
        {
            let mut w = WANT.lock().unwrap();
            if w.0 == Some(h) {
                return;
            }
            w.0 = Some(h);
        }
        if let Some(wnd) = hwnd() {
            unsafe {
                let _ = PostMessageW(wnd, MSG_SHOW, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn hide() {
        {
            let mut w = WANT.lock().unwrap();
            if w.0.is_none() {
                return;
            }
            w.0 = None;
        }
        if let Some(wnd) = hwnd() {
            unsafe {
                let _ = PostMessageW(wnd, MSG_HIDE, WPARAM(0), LPARAM(0));
            }
        }
    }

    /// Sizes for a scale factor: bar thickness, track thickness, tick
    /// width and height (= window height).
    fn sizes(scale: f64) -> (i32, i32, i32, i32) {
        let s = |v: f64| ((v * scale).round() as i32).max(1);
        (s(4.0), s(1.5), s(2.0).max(2), s(10.0))
    }

    /// Window rectangle for a hint: from the start to the target (either
    /// direction), plus room for the tick.
    fn frame(h: &Hint) -> (i32, i32, i32, i32) {
        let (_, _, tw, th) = sizes(h.scale);
        let lo = h.x0.min(h.target) - tw;
        let hi = h.x0.max(h.target) + tw;
        (lo, h.top, (hi - lo).max(1), th)
    }

    fn mix_white(c: u32, keep: u32) -> u32 {
        let ch = |v: u32| (v * keep + 255 * (100 - keep)) / 100;
        ch(c & 0xFF) | (ch((c >> 8) & 0xFF) << 8) | (ch((c >> 16) & 0xFF) << 16)
    }

    unsafe fn fill(dc: windows::Win32::Graphics::Gdi::HDC, r: RECT, c: u32) {
        let br = CreateSolidBrush(COLORREF(c));
        FillRect(dc, &r, br);
        let _ = DeleteObject(br);
    }

    unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match msg {
            WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
            MSG_SHOW => {
                let hint = {
                    let mut w = WANT.lock().unwrap();
                    let Some(hint) = w.0 else { return LRESULT(0) };
                    let (x, y, _, _) = frame(&hint);
                    w.1 = x;
                    w.2 = y;
                    hint
                };
                let (x, y, cw, ch) = frame(&hint);
                let _ = SetWindowPos(h, HWND_TOPMOST, x, y, cw, ch, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                let _ = InvalidateRect(h, None, true);
                LRESULT(0)
            }
            MSG_HIDE => {
                if WANT.lock().unwrap().0.is_none() {
                    let _ = ShowWindow(h, SW_HIDE);
                }
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                let (hint, ox, oy) = *WANT.lock().unwrap();
                fill(dc, ps.rcPaint, KEY);
                if let Some(hint) = hint {
                    let (bar, track, tw, th) = sizes(hint.scale);
                    let c = COLOR.load(Relaxed);
                    let span = |a: i32, b: i32, t: i32| RECT {
                        left: a.min(b) - ox,
                        top: hint.top - oy,
                        right: a.max(b) - ox,
                        bottom: hint.top - oy + t,
                    };
                    // the rest of the way, faint and thin
                    fill(dc, span(hint.x0, hint.target, track), mix_white(c, 45));
                    // how far the pointer has pulled it
                    let x = if hint.target >= hint.x0 {
                        hint.x.clamp(hint.x0, hint.target)
                    } else {
                        hint.x.clamp(hint.target, hint.x0)
                    };
                    fill(dc, span(hint.x0, x, bar), c);
                    // where it drops
                    let tx = if hint.target >= hint.x0 { hint.target } else { hint.target - tw };
                    fill(dc, RECT { left: tx - ox, top: hint.top - oy, right: tx + tw - ox, bottom: hint.top - oy + th }, c);
                }
                let _ = EndPaint(h, &ps);
                LRESULT(0)
            }
            _ => DefWindowProcW(h, msg, wp, lp),
        }
    }

    /// The hint window lives on its own thread with its own message loop.
    fn start() {
        std::thread::spawn(|| unsafe {
            let Ok(inst) = GetModuleHandleW(None) else { return };
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: inst.into(),
                lpszClassName: w!("ClipLineEdgeHint"),
                ..Default::default()
            };
            RegisterClassW(&wc);
            let Ok(h) = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("ClipLineEdgeHint"),
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                inst,
                None,
            ) else {
                return;
            };
            let _ = SetLayeredWindowAttributes(h, COLORREF(KEY), 235, LWA_COLORKEY | LWA_ALPHA);
            HWND_V.store(h.0 as isize, Relaxed);
            // A show asked for before the window existed.
            if WANT.lock().unwrap().0.is_some() {
                let _ = PostMessageW(h, MSG_SHOW, WPARAM(0), LPARAM(0));
            }
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::Hint;
    pub fn foreground_fullscreen(_x: i32, _y: i32, _w: i32, _h: i32) -> bool {
        false
    }
    pub fn set_color(_rgb: u32) {}
    pub fn show(_h: Hint) {}
    pub fn hide() {}
}

pub use imp::{foreground_fullscreen, hide, set_color, show};
