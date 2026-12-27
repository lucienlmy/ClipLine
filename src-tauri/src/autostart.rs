//! Start with Windows: the "ClipLine" value under the user's `Run` key.
//!
//! * The setting `autostart` is what the user wants; the registry is what
//!   Windows does. They can part: running the installer by hand uninstalls
//!   the old version first by default, and that deletes the value while
//!   settings.json stays. So `ensure` puts it back at every start, and the
//!   settings page shows `state()`, not the setting.
//! * Turning an app off in Task Manager (or Windows Settings) leaves the
//!   `Run` value and marks it in `StartupApproved\Run` (first byte odd =
//!   disabled). That is the user's choice: `ensure` never touches the mark,
//!   only `set(true)` — the switch in our settings — clears it.
//! * Every write is read back: security software may refuse it, or accept it
//!   and drop it.
//!
//! The value name must stay the product name: the uninstaller deletes it by
//! that name.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    /// Starts with Windows.
    On,
    /// Registered, but turned off in Task Manager.
    Disabled,
    /// Not registered (or registered with an exe that is gone).
    Off,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::On => "on",
            State::Disabled => "disabled",
            State::Off => "off",
        }
    }
}

/// The program in a `Run` value: `"C:\a b\x.exe" --arg`, or unquoted as
/// versions before 1.24.1 wrote it (`C:\a b\x.exe `).
#[cfg_attr(not(windows), allow(dead_code))]
fn exe_of(value: &str) -> &str {
    let v = value.trim();
    if let Some(rest) = v.strip_prefix('"') {
        return rest.split('"').next().unwrap_or("");
    }
    let low = v.to_ascii_lowercase(); // same length, so the offsets hold
    let mut from = 0;
    while let Some(i) = low[from..].find(".exe") {
        let end = from + i + 4;
        if low[end..].chars().next().map_or(true, char::is_whitespace) {
            return &v[..end];
        }
        from = end;
    }
    v
}

/// What one `Run` value and its Task Manager mark amount to.
#[cfg_attr(not(windows), allow(dead_code))]
fn judge(run: Option<&str>, mark: Option<&[u8]>, exists: impl Fn(&str) -> bool) -> State {
    match run.map(exe_of) {
        Some(exe) if !exe.is_empty() && exists(exe) => {
            if mark.and_then(|m| m.first()).map_or(false, |b| b & 1 == 1) {
                State::Disabled
            } else {
                State::On
            }
        }
        _ => State::Off,
    }
}

#[cfg(windows)]
mod imp {
    use super::{judge, State};
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS, WIN32_ERROR};
    use windows::Win32::System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_BINARY,
        REG_ROUTINE_FLAGS, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ,
    };

    const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    const APPROVED: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
    const NAME: PCWSTR = w!("ClipLine");

    fn check(r: WIN32_ERROR) -> Result<(), String> {
        if r == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(windows::core::Error::from(r.to_hresult()).message().trim().to_string())
        }
    }

    /// The raw data of our value, `None` when it is not there.
    fn read(root: HKEY, key: PCWSTR, kind: REG_ROUTINE_FLAGS) -> Result<Option<Vec<u8>>, String> {
        let mut buf = vec![0u8; 1024];
        loop {
            let mut n = buf.len() as u32;
            let r = unsafe { RegGetValueW(root, key, NAME, kind, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut n)) };
            if r == ERROR_MORE_DATA && buf.len() < 1 << 20 {
                buf.resize(buf.len() * 4, 0);
                continue;
            }
            if r == ERROR_FILE_NOT_FOUND {
                return Ok(None);
            }
            check(r)?;
            buf.truncate(n as usize);
            return Ok(Some(buf));
        }
    }

    fn state_in(root: HKEY) -> Result<State, String> {
        let run = read(root, RUN, RRF_RT_REG_SZ)?.map(|b| {
            let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            String::from_utf16_lossy(&u).trim_end_matches('\0').to_string()
        });
        // An unreadable mark counts as none.
        let mark = read(root, APPROVED, RRF_RT_REG_BINARY).unwrap_or(None);
        // A path that cannot be checked counts as there.
        Ok(judge(run.as_deref(), mark.as_deref(), |p| std::path::Path::new(p).try_exists().unwrap_or(true)))
    }

    /// Ours is the user's key; before 1.24.1 a ClipLine run as administrator
    /// wrote the machine's instead, so that one counts too.
    pub fn state() -> Result<State, String> {
        let user = state_in(HKEY_CURRENT_USER)?;
        if user == State::On {
            return Ok(user);
        }
        let machine = state_in(HKEY_LOCAL_MACHINE).unwrap_or(State::Off);
        Ok(if machine == State::On || user == State::Off { machine } else { user })
    }

    fn write_run() -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let v: Vec<u16> = format!("\"{}\"", exe.display()).encode_utf16().chain([0]).collect();
        check(unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0, Some(v.as_ptr() as *const _), (v.len() * 2) as u32)
        })
    }

    pub fn set(on: bool) -> Result<(), String> {
        if on {
            if state()? == State::On {
                return Ok(());
            }
            write_run()?;
            if state_in(HKEY_CURRENT_USER)? == State::Disabled {
                let ok: [u8; 12] = [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
                check(unsafe {
                    RegSetKeyValueW(HKEY_CURRENT_USER, APPROVED, NAME, REG_BINARY.0, Some(ok.as_ptr() as *const _), 12)
                })?;
            }
            match state()? {
                State::On => Ok(()),
                s => Err(format!("read back: {}", s.as_str())),
            }
        } else {
            for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
                let r = unsafe { RegDeleteKeyValueW(root, RUN, NAME) };
                // The machine's key needs an administrator; whether it
                // matters shows when reading back.
                if r != ERROR_FILE_NOT_FOUND && root == HKEY_CURRENT_USER {
                    check(r)?;
                }
            }
            match state()? {
                State::On => Err("read back: on".into()),
                _ => Ok(()),
            }
        }
    }

    pub fn ensure() -> Result<bool, String> {
        if state()? != State::Off {
            return Ok(false);
        }
        write_run()?;
        match state()? {
            State::Off => Err("read back: off".into()),
            _ => Ok(true),
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::State;
    pub fn state() -> Result<State, String> {
        Ok(State::Off)
    }
    pub fn set(_on: bool) -> Result<(), String> {
        Ok(())
    }
    pub fn ensure() -> Result<bool, String> {
        Ok(false)
    }
}

/// `state`: what Windows will do at the next sign-in. `set`: the user turned
/// the switch. `ensure`: the setting is on — put a lost entry back; `true`
/// when there was one to put back.
pub use imp::{ensure, set, state};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exe_in_value() {
        assert_eq!(exe_of(r#""C:\Users\a b\ClipLine\clipline.exe" --x"#), r"C:\Users\a b\ClipLine\clipline.exe");
        assert_eq!(exe_of(r"C:\Users\a b\ClipLine\clipline.exe "), r"C:\Users\a b\ClipLine\clipline.exe");
        assert_eq!(exe_of(r"D:\工具\ClipLine_1.24.0.EXE --x"), r"D:\工具\ClipLine_1.24.0.EXE");
        assert_eq!(exe_of(r"D:\my.exes\clipline.exe"), r"D:\my.exes\clipline.exe");
        assert_eq!(exe_of(""), "");
    }

    #[test]
    fn states() {
        let yes = |_: &str| true;
        let no = |_: &str| false;
        let run = Some("\"C:\\c.exe\"");
        assert_eq!(judge(None, None, yes), State::Off);
        assert_eq!(judge(None, Some(&[3, 0]), yes), State::Off);
        assert_eq!(judge(Some(""), None, yes), State::Off);
        assert_eq!(judge(run, None, no), State::Off);
        assert_eq!(judge(run, None, yes), State::On);
        assert_eq!(judge(run, Some(&[2, 0, 0]), yes), State::On);
        assert_eq!(judge(run, Some(&[6, 0, 0]), yes), State::On);
        assert_eq!(judge(run, Some(&[3, 0, 0, 0, 1]), yes), State::Disabled);
        assert_eq!(judge(run, Some(&[]), yes), State::On);
    }

    /// The real registry (run on Windows only, by hand:
    /// `cargo test -- --ignored`). Leaves no value behind.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn round_trip() {
        set(false).unwrap();
        assert_eq!(state().unwrap(), State::Off);
        assert_eq!(ensure(), Ok(true));
        assert_eq!(state().unwrap(), State::On);
        assert_eq!(ensure(), Ok(false));
        set(false).unwrap();
        set(true).unwrap();
        assert_eq!(state().unwrap(), State::On);
        set(false).unwrap();
        assert_eq!(state().unwrap(), State::Off);
    }
}
