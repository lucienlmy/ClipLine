//! Where the pinned line lies among the other windows (v1.22.0).
//!
//! A pinned line is an ordinary, non-topmost window that other windows may
//! cover. Touching the top edge lifts it above everything for a moment;
//! afterwards it goes back to exactly where it was in the z-order. The
//! helpers here answer "what is right above the line", "is it covered", and
//! put it back. On other platforms everything is a stub.

/// On top of the ordinary windows (just below the always-on-top ones).
pub const Z_TOP: isize = 0;
/// Behind every window, right on the desktop.
pub const Z_BOTTOM: isize = 1;

/// Who has the keyboard focus, as seen from the line.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Front {
    Line,
    /// Another ClipLine window (settings, a pin, a Save dialog…).
    Own,
    /// The rope of another screen.
    Rope,
    Other,
    None,
}

#[cfg(target_os = "windows")]
mod imp {
    use super::{Front, Z_BOTTOM, Z_TOP};
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetWindow, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId,
        IsIconic, IsWindow, IsWindowVisible, SetForegroundWindow, SetWindowPos, GWL_EXSTYLE,
        GW_HWNDPREV, HWND_BOTTOM, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WS_EX_TOPMOST,
        WS_EX_TRANSPARENT,
    };

    fn hwnd(v: isize) -> HWND {
        HWND(v as *mut _)
    }

    unsafe fn ex_style(h: HWND) -> u32 {
        GetWindowLongW(h, GWL_EXSTYLE) as u32
    }

    unsafe fn is_own(h: HWND) -> bool {
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        pid == std::process::id()
    }

    /// Really on screen: visible, not minimised, not cloaked (a suspended
    /// Store app, a window on another virtual desktop).
    unsafe fn on_screen(h: HWND) -> bool {
        if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
            return false;
        }
        let mut cloaked: u32 = 0;
        !(DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4).is_ok() && cloaked != 0)
    }

    /// The ordinary windows of other programs above the line, nearest first.
    unsafe fn above(line: isize) -> Vec<HWND> {
        let mut v = Vec::new();
        let mut h = hwnd(line);
        // Bounded: the z-order can change while it is being walked.
        for _ in 0..2000 {
            h = match GetWindow(h, GW_HWNDPREV) {
                Ok(p) if !p.0.is_null() => p,
                _ => break,
            };
            let ex = ex_style(h);
            if ex & WS_EX_TOPMOST.0 != 0 {
                break; // only always-on-top windows from here up
            }
            if ex & WS_EX_TRANSPARENT.0 == 0 && on_screen(h) && !is_own(h) {
                v.push(h);
            }
        }
        v
    }

    /// The window right above the line (`Z_TOP` when there is none).
    pub fn z_above(line: isize) -> isize {
        if line == 0 {
            return Z_TOP;
        }
        unsafe { above(line).first().map(|h| h.0 as isize).unwrap_or(Z_TOP) }
    }

    /// Put the line (already made non-topmost) back right under `z`.
    pub fn z_put(line: isize, z: isize) {
        if line == 0 || z == Z_TOP {
            return;
        }
        unsafe {
            // The window it lay under was closed, minimised or is topmost
            // now: go to the back rather than cover something.
            let after = if z != Z_BOTTOM
                && IsWindow(hwnd(z)).as_bool()
                && on_screen(hwnd(z))
                && ex_style(hwnd(z)) & WS_EX_TOPMOST.0 == 0
            {
                hwnd(z)
            } else {
                HWND_BOTTOM
            };
            let _ = SetWindowPos(hwnd(line), after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    /// Do other windows hide a good part (over 15 %) of the line's strip
    /// `[x, y, w, h]`?
    pub fn covered(line: isize, strip: [i32; 4]) -> bool {
        let [x, y, w, h] = strip;
        if line == 0 || w <= 0 || h <= 0 {
            return false;
        }
        let whole = w as i64 * h as i64;
        unsafe {
            above(line).into_iter().any(|o| {
                let mut r = RECT::default();
                let ok = DwmGetWindowAttribute(
                    o,
                    DWMWA_EXTENDED_FRAME_BOUNDS,
                    &mut r as *mut RECT as *mut _,
                    std::mem::size_of::<RECT>() as u32,
                )
                .is_ok()
                    || GetWindowRect(o, &mut r).is_ok();
                let iw = (r.right.min(x + w) - r.left.max(x)).max(0) as i64;
                let ih = (r.bottom.min(y + h) - r.top.max(y)).max(0) as i64;
                ok && iw * ih * 100 > whole * 15
            })
        }
    }

    pub fn front(line: isize) -> Front {
        unsafe {
            let h = GetForegroundWindow();
            if h.0.is_null() {
                Front::None
            } else if h.0 as isize == line {
                Front::Line
            } else if is_own(h) {
                Front::Own
            } else {
                Front::Other
            }
        }
    }

    pub fn foreground() -> isize {
        unsafe { GetForegroundWindow().0 as isize }
    }

    /// The active window, if it is an ordinary one of another program (not
    /// the desktop or the taskbar, not always on top).
    pub fn front_app() -> Option<isize> {
        unsafe {
            let h = GetForegroundWindow();
            if h.0.is_null() || is_own(h) || !on_screen(h) || ex_style(h) & WS_EX_TOPMOST.0 != 0 {
                return None;
            }
            let mut buf = [0u16; 64];
            let n = GetClassNameW(h, &mut buf).max(0) as usize;
            let class = String::from_utf16_lossy(&buf[..n]);
            if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
                return None;
            }
            Some(h.0 as isize)
        }
    }

    pub fn set_foreground(h: isize) {
        if h != 0 {
            unsafe {
                let _ = SetForegroundWindow(hwnd(h));
            }
        }
    }

    /// The window's real rectangle `[x, y, w, h]`.
    pub fn rect(line: isize) -> Option<[i32; 4]> {
        if line == 0 {
            return None;
        }
        let mut r = RECT::default();
        unsafe { GetWindowRect(hwnd(line), &mut r).ok()? };
        Some([r.left, r.top, r.right - r.left, r.bottom - r.top])
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::{Front, Z_TOP};
    pub fn z_above(_line: isize) -> isize {
        Z_TOP
    }
    pub fn z_put(_line: isize, _z: isize) {}
    pub fn covered(_line: isize, _strip: [i32; 4]) -> bool {
        false
    }
    pub fn front(_line: isize) -> Front {
        Front::None
    }
    pub fn foreground() -> isize {
        0
    }
    pub fn front_app() -> Option<isize> {
        None
    }
    pub fn set_foreground(_h: isize) {}
    pub fn rect(_line: isize) -> Option<[i32; 4]> {
        None
    }
}

pub use imp::*;
