//! Light / dark for native menus (the tray menu, the pinned picture's
//! right-click menu).
//!
//! * `allow_dark_menus`: lets Windows draw this process's popup menus dark
//!   when the system's app theme is dark (uxtheme ordinal 135 —
//!   `SetPreferredAppMode(AllowDark)` on 1903+, `AllowDarkModeForApp(TRUE)` on
//!   1809; both take 1 — then ordinal 136 `FlushMenuThemes`). Without this the
//!   tray menu's colours were whatever the hosting code happened to set, and
//!   the icon ink could not be matched to them.
//! * `apps_dark`: the same switch Windows reads (`AppsUseLightTheme` = 0), so
//!   the menu icons are drawn in the ink that suits the menu.

#[cfg(windows)]
mod imp {
    use windows::core::{w, PCSTR};
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};

    pub fn apps_dark() -> bool {
        let mut v: u32 = 1;
        let mut n = std::mem::size_of::<u32>() as u32;
        let r = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
                w!("AppsUseLightTheme"),
                RRF_RT_REG_DWORD,
                None,
                Some(&mut v as *mut u32 as *mut _),
                Some(&mut n),
            )
        };
        r.is_ok() && v == 0
    }

    pub fn allow_dark_menus() {
        unsafe {
            let Ok(ux) = LoadLibraryW(w!("uxtheme.dll")) else {
                return;
            };
            // Ordinals, passed as the low word of the name pointer.
            let set_mode = GetProcAddress(ux, PCSTR(135usize as *const u8));
            let flush = GetProcAddress(ux, PCSTR(136usize as *const u8));
            if let Some(f) = set_mode {
                let f: extern "system" fn(i32) -> i32 = std::mem::transmute(f);
                f(1);
            }
            if let Some(f) = flush {
                let f: extern "system" fn() = std::mem::transmute(f);
                f();
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn apps_dark() -> bool {
        false
    }
    pub fn allow_dark_menus() {}
}

pub use imp::{allow_dark_menus, apps_dark};
