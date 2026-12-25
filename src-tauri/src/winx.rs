//! Extra Windows-only plumbing:
//!
//! * a low-level mouse hook that tracks the left button globally, so the
//!   cursor thread can tell "a drag is in progress and has reached the top
//!   edge" (GetAsyncKeyState is unreliable while another app runs an OLE
//!   drag loop);
//! * a native OLE drag source for text cards: dropped on Explorer / the
//!   desktop it becomes a .txt/.md file, dropped anywhere else it is plain
//!   text.
//!
//! On other platforms everything here is a no-op stub.

/// Diagnostic log, OFF by default. To turn it on, create an empty file
/// named `clipline-debug.log` next to the exe (or set CLIPLINE_DEBUG=1);
/// entries are then appended to it.
pub fn dlog(msg: &str) {
    use std::io::Write;
    use std::sync::OnceLock;
    static PATH: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();
    let path = PATH.get_or_init(|| {
        let p = std::env::current_exe().ok()?.parent()?.join("clipline-debug.log");
        if p.exists() || std::env::var_os("CLIPLINE_DEBUG").is_some() {
            Some(p)
        } else {
            None
        }
    });
    let Some(p) = path else { return };
    if std::fs::metadata(p).map(|m| m.len() > 512 * 1024).unwrap_or(false) {
        let _ = std::fs::write(p, b"");
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() % 1_000_000)
            .unwrap_or(0);
        let _ = writeln!(f, "{t:>6} {msg}");
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use super::dlog;
    use std::os::windows::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering::Relaxed};
    use std::sync::Once;
    use std::time::{SystemTime, UNIX_EPOCH};

    use windows::core::{implement, Error, Result};
    use windows::Win32::Foundation::{
        BOOL, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, DV_E_FORMATETC,
        E_NOTIMPL, HGLOBAL, HWND, LPARAM, LRESULT, OLE_E_ADVISENOTSUPPORTED, POINT, S_OK, WPARAM,
    };
    use windows::Win32::System::Com::{
        IAdviseSink, IDataObject, IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA, DVASPECT_CONTENT,
        FORMATETC, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::System::Ole::{
        DoDragDrop, IDropSource, IDropSource_Impl, IDropTarget, IDropTarget_Impl, OleInitialize,
        RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop, CF_HDROP, CF_UNICODETEXT, DROPEFFECT,
        DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DROPEFFECT_NONE,
    };
    use windows::Win32::Foundation::{BOOL as WBOOL, POINTL};
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
    use windows::Win32::UI::WindowsAndMessaging::EnumChildWindows;
    use std::cell::{Cell, RefCell};
    use std::sync::OnceLock;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::Shell::{
        ILCombine, ILCreateFromPathW, ILFree, SHCreateShellItemArrayFromIDLists,
        SHGetPathFromIDListEx, BHID_DataObject, GPFIDL_DEFAULT,
    };
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
    use windows::Win32::System::Memory::GlobalSize;
    use windows::core::w;
    use windows::core::PCWSTR;
    use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
    use windows::Win32::UI::Shell::SHCreateStdEnumFmtEtc;
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetAncestor, GetClassNameW, GetCursorPos, GetMessageW,
        GetWindowThreadProcessId, SetWindowsHookExW,
        WindowFromPoint, GA_ROOT, MSG, MSLLHOOKSTRUCT, WH_MOUSE_LL, WM_LBUTTONDOWN, WM_LBUTTONUP,
    };

    // ------------------------------------------------------------------
    // Global left-button tracking
    // ------------------------------------------------------------------

    static LDOWN: AtomicBool = AtomicBool::new(false);
    static DOWN_X: AtomicI32 = AtomicI32::new(0);
    static DOWN_Y: AtomicI32 = AtomicI32::new(0);
    static DOWN_AT: AtomicU64 = AtomicU64::new(0);
    static HOOK_STARTED: Once = Once::new();

    fn now_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }

    unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 {
            let msg = wparam.0 as u32;
            if msg == WM_LBUTTONDOWN {
                let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
                DOWN_X.store(info.pt.x, Relaxed);
                DOWN_Y.store(info.pt.y, Relaxed);
                DOWN_AT.store(now_ms(), Relaxed);
                LDOWN.store(true, Relaxed);
            } else if msg == WM_LBUTTONUP {
                LDOWN.store(false, Relaxed);
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }

    /// Install the low-level mouse hook on its own message-loop thread.
    pub fn start_mouse_hook() {
        HOOK_STARTED.call_once(|| {
            std::thread::spawn(|| unsafe {
                let hmod = GetModuleHandleW(None).ok();
                let hook = SetWindowsHookExW(
                    WH_MOUSE_LL,
                    Some(mouse_proc),
                    windows::Win32::Foundation::HINSTANCE(hmod.map(|m| m.0).unwrap_or(std::ptr::null_mut())),
                    0,
                );
                if hook.is_err() {
                    return;
                }
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
            });
        });
    }

    /// `Some((down_x, down_y, ms_since_down))` while the left button is held.
    pub fn left_drag_info() -> Option<(i32, i32, u64)> {
        if !LDOWN.load(Relaxed) {
            return None;
        }
        let age = now_ms().saturating_sub(DOWN_AT.load(Relaxed));
        // Safety net in case a button-up was ever missed.
        if age > 60_000 {
            LDOWN.store(false, Relaxed);
            return None;
        }
        Some((DOWN_X.load(Relaxed), DOWN_Y.load(Relaxed), age))
    }

    // ------------------------------------------------------------------
    // Text drag source
    // ------------------------------------------------------------------

    static OLE_INIT: Once = Once::new();

    fn init_ole() {
        OLE_INIT.call_once(|| unsafe {
            let _ = OleInitialize(None);
        });
    }

    static DRAG_ACTIVE: AtomicBool = AtomicBool::new(false);
    static LAST_EXPLORER: AtomicBool = AtomicBool::new(false);

    /// Is the drop target Explorer? Live while our drag runs; afterwards the
    /// last answer is frozen, because Explorer copies on a background thread
    /// and reads the data *after* the drop, when the cursor may be elsewhere.
    fn cursor_over_explorer() -> bool {
        if !DRAG_ACTIVE.load(Relaxed) {
            return LAST_EXPLORER.load(Relaxed);
        }
        let v = unsafe {
            let mut p = POINT::default();
            if GetCursorPos(&mut p).is_err() {
                false
            } else {
                point_is_explorer(p)
            }
        };
        LAST_EXPLORER.store(v, Relaxed);
        v
    }

    /// Does the window at screen point `p` belong to Explorer / the desktop?
    pub fn point_is_explorer_xy(x: i32, y: i32) -> bool {
        unsafe { point_is_explorer(POINT { x, y }) }
    }

    unsafe fn point_is_explorer(p: POINT) -> bool {
        {
            let h = WindowFromPoint(p);
            if h.0.is_null() {
                return false;
            }
            let root: HWND = GetAncestor(h, GA_ROOT);
            let mut buf = [0u16; 64];
            let n = GetClassNameW(root, &mut buf);
            if n <= 0 {
                return false;
            }
            let cls = String::from_utf16_lossy(&buf[..n as usize]);
            if matches!(
                cls.as_str(),
                "CabinetWClass" | "ExploreWClass" | "Progman" | "WorkerW"
            ) {
                return true;
            }
            // Fallback: any window that belongs to explorer.exe.
            process_is_explorer(root)
        }
    }

    unsafe fn process_is_explorer(h: HWND) -> bool {
        process_name(h).as_deref() == Some("explorer")
    }

    /// The window's process, as a lower-case exe name without ".exe".
    unsafe fn process_name(h: HWND) -> Option<String> {
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let ph = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            ph,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(ph);
        if !ok {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase();
        let file = full.rsplit('\\').next().unwrap_or(&full).to_string();
        Some(file.strip_suffix(".exe").map(str::to_string).unwrap_or(file))
    }

    /// Other file managers whose file drags the top edge catches too
    /// (setting `drag_apps`, one exe name per line, ".exe" optional).
    static DRAG_APPS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

    pub fn set_drag_apps(text: &str) {
        let v: Vec<String> = text
            .lines()
            .map(|l| l.trim().to_ascii_lowercase())
            .map(|l| l.strip_suffix(".exe").map(str::to_string).unwrap_or(l))
            .filter(|l| !l.is_empty())
            .collect();
        if let Ok(mut g) = DRAG_APPS.lock() {
            *g = v;
        }
    }

    /// The exe name (lower case, no ".exe") of the top-level window at a
    /// screen point; for the diagnostics log and the catch check.
    pub fn app_at_xy(x: i32, y: i32) -> String {
        unsafe {
            let h = WindowFromPoint(POINT { x, y });
            if h.0.is_null() {
                return String::new();
            }
            process_name(GetAncestor(h, GA_ROOT)).unwrap_or_default()
        }
    }

    /// Did a drag that began at this point start in a file manager the top
    /// edge should catch: Explorer / the desktop, or one in `drag_apps`?
    pub fn point_is_file_source_xy(x: i32, y: i32) -> bool {
        if point_is_explorer_xy(x, y) {
            return true;
        }
        let name = app_at_xy(x, y);
        !name.is_empty() && DRAG_APPS.lock().map(|g| g.iter().any(|a| *a == name)).unwrap_or(false)
    }

    /// The same shell data object Explorer itself produces for a file —
    /// this is what image/file card drags use, and Explorer accepts it.
    unsafe fn shell_file_object(file: &[u16]) -> Result<IDataObject> {
        let pidl = ILCreateFromPathW(PCWSTR(file.as_ptr()));
        if pidl.is_null() {
            return Err(Error::from_win32());
        }
        let arr = SHCreateShellItemArrayFromIDLists(&[pidl as *const _]);
        let r = arr.and_then(|a| a.BindToHandler::<_, IDataObject>(None, &BHID_DataObject));
        ILFree(Some(pidl as *const _));
        r
    }

    #[implement(IDropSource)]
    struct DropSource;

    impl IDropSource_Impl for DropSource_Impl {
        fn QueryContinueDrag(&self, esc: BOOL, keys: MODIFIERKEYS_FLAGS) -> windows::core::HRESULT {
            if esc.as_bool() {
                DRAGDROP_S_CANCEL
            } else if (keys & MK_LBUTTON) == MODIFIERKEYS_FLAGS(0) {
                DRAGDROP_S_DROP
            } else {
                S_OK
            }
        }
        fn GiveFeedback(&self, _effect: DROPEFFECT) -> windows::core::HRESULT {
            DRAGDROP_S_USEDEFAULTCURSORS
        }
    }

    /// Over Explorer / the desktop this object *is* the shell file object
    /// (everything is forwarded); over anything else it only offers text.
    #[implement(IDataObject)]
    struct TextData {
        text: Vec<u16>,     // UTF-16 incl. trailing NUL
        file: IDataObject,  // shell data object for the temp .txt/.md
    }

    fn fcf(f: *const FORMATETC) -> u16 {
        unsafe { f.as_ref().map(|f| f.cfFormat).unwrap_or(0) }
    }
    fn ftymed(f: *const FORMATETC) -> u32 {
        unsafe { f.as_ref().map(|f| f.tymed).unwrap_or(0) }
    }

    fn is_text(f: *const FORMATETC) -> bool {
        match unsafe { f.as_ref() } {
            Some(f) => {
                f.cfFormat == CF_UNICODETEXT.0
                    && (f.tymed & TYMED_HGLOBAL.0 as u32) != 0
                    && f.dwAspect == DVASPECT_CONTENT.0
            }
            None => false,
        }
    }

    fn alloc_bytes(header: &[u8], wide: &[u16]) -> Result<HGLOBAL> {
        let size = header.len() + wide.len() * 2;
        unsafe {
            let h = GlobalAlloc(GMEM_MOVEABLE, size)?;
            let p = GlobalLock(h) as *mut u8;
            if p.is_null() {
                return Err(Error::from_win32());
            }
            std::ptr::copy_nonoverlapping(header.as_ptr(), p, header.len());
            std::ptr::copy_nonoverlapping(
                wide.as_ptr() as *const u8,
                p.add(header.len()),
                wide.len() * 2,
            );
            let _ = GlobalUnlock(h);
            Ok(h)
        }
    }

    fn medium(h: HGLOBAL) -> STGMEDIUM {
        STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 { hGlobal: h },
            pUnkForRelease: std::mem::ManuallyDrop::new(None),
        }
    }

    impl IDataObject_Impl for TextData_Impl {
        fn GetData(&self, f: *const FORMATETC) -> Result<STGMEDIUM> {
            dlog(&format!("GetData cf={} tymed={}", fcf(f), ftymed(f)));
            if cursor_over_explorer() {
                return unsafe { self.file.GetData(f) };
            }
            if is_text(f) {
                return Ok(medium(alloc_bytes(&[], &self.text)?));
            }
            Err(Error::from(DV_E_FORMATETC))
        }

        fn GetDataHere(&self, f: *const FORMATETC, m: *mut STGMEDIUM) -> Result<()> {
            if cursor_over_explorer() {
                return unsafe { self.file.GetDataHere(f, m) };
            }
            Err(Error::from(DV_E_FORMATETC))
        }

        fn QueryGetData(&self, f: *const FORMATETC) -> windows::core::HRESULT {
            let ex = cursor_over_explorer();
            let r = if ex {
                unsafe { self.file.QueryGetData(f) }
            } else if is_text(f) {
                S_OK
            } else {
                DV_E_FORMATETC
            };
            dlog(&format!("QueryGetData cf={} tymed={} explorer={} -> {:#x}", fcf(f), ftymed(f), ex, r.0));
            r
        }

        fn GetCanonicalFormatEtc(
            &self,
            _i: *const FORMATETC,
            o: *mut FORMATETC,
        ) -> windows::core::HRESULT {
            if let Some(o) = unsafe { o.as_mut() } {
                o.ptd = std::ptr::null_mut();
            }
            E_NOTIMPL
        }

        fn SetData(&self, f: *const FORMATETC, m: *const STGMEDIUM, release: BOOL) -> Result<()> {
            unsafe { self.file.SetData(f, m, release) }
        }

        fn EnumFormatEtc(&self, dir: u32) -> Result<IEnumFORMATETC> {
            // OLE asks this ONCE when the drag starts (cursor still over us)
            // and caches the list for every other process. So always list
            // everything — the file formats AND text — and filter in GetData.
            dlog(&format!("EnumFormatEtc dir={dir}"));
            let mut all: Vec<FORMATETC> = Vec::new();
            unsafe {
                if let Ok(e) = self.file.EnumFormatEtc(dir) {
                    loop {
                        let mut one = [FORMATETC::default()];
                        let mut got = 0u32;
                        if e.Next(&mut one, Some(&mut got)) != S_OK || got == 0 {
                            break;
                        }
                        one[0].ptd = std::ptr::null_mut();
                        all.push(one[0]);
                    }
                }
                all.push(FORMATETC {
                    cfFormat: CF_UNICODETEXT.0,
                    ptd: std::ptr::null_mut(),
                    dwAspect: DVASPECT_CONTENT.0,
                    lindex: -1,
                    tymed: TYMED_HGLOBAL.0 as u32,
                });
                dlog(&format!("  advertised {} formats", all.len()));
                SHCreateStdEnumFmtEtc(&all)
            }
        }

        fn DAdvise(&self, _f: *const FORMATETC, _a: u32, _s: Option<&IAdviseSink>) -> Result<u32> {
            Err(Error::from(OLE_E_ADVISENOTSUPPORTED))
        }
        fn DUnadvise(&self, _c: u32) -> Result<()> {
            Err(Error::from(OLE_E_ADVISENOTSUPPORTED))
        }
        fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
            Err(Error::from(OLE_E_ADVISENOTSUPPORTED))
        }
    }

    // ------------------------------------------------------------------
    // Our own drop target for the line window (wry registers one only once,
    // at creation; it goes stale after the window is hidden and shown).
    // ------------------------------------------------------------------

    static ENTERED: AtomicBool = AtomicBool::new(false);
    pub fn drop_entered() -> bool {
        ENTERED.load(Relaxed)
    }
    /// When the last drag-enter with files happened (ms since the epoch).
    static ENTER_AT: AtomicU64 = AtomicU64::new(0);
    /// Forget an earlier drag's enter. One from the drag that is in the air
    /// now (it can reach us a moment before the line has finished dropping)
    /// is kept.
    pub fn reset_entered() {
        if LDOWN.load(Relaxed) && ENTER_AT.load(Relaxed) >= DOWN_AT.load(Relaxed) {
            dlog("catch: keeping the drag-enter that came just before the drop");
            return;
        }
        ENTERED.store(false, Relaxed);
        if let Ok(mut v) = ENTER_PATHS.lock() {
            v.clear();
        }
    }
    static ENTER_PATHS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    /// Files reported by the last drag-enter (if Windows got that far).
    pub fn take_enter_paths() -> Vec<String> {
        ENTER_PATHS.lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default()
    }

    /// For diagnostics: "child-class / root-class" of the window under the cursor.
    pub fn window_under_cursor() -> String {
        unsafe {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let h = WindowFromPoint(p);
            let root = GetAncestor(h, GA_ROOT);
            let mut a = [0u16; 64];
            let mut b = [0u16; 64];
            let na = GetClassNameW(h, &mut a).max(0) as usize;
            let nb = GetClassNameW(root, &mut b).max(0) as usize;
            format!(
                "({},{}) {} / {}",
                p.x,
                p.y,
                String::from_utf16_lossy(&a[..na]),
                String::from_utf16_lossy(&b[..nb])
            )
        }
    }

    /// (which line: its window label, kind, paths)
    type DropCb = Box<dyn Fn(&'static str, &'static str, Vec<String>) + Send + Sync>;
    static DROP_CB: OnceLock<DropCb> = OnceLock::new();

    pub fn set_drop_callback(f: DropCb) {
        let _ = DROP_CB.set(f);
    }

    fn emit_drop(tag: &'static str, kind: &'static str, paths: Vec<String>) {
        if let Some(cb) = DROP_CB.get() {
            // The catcher only ever lies over the main line.
            cb(if tag == "catcher" { "line" } else { tag }, kind, paths);
        }
    }

    unsafe fn read_hdrop(obj: &IDataObject) -> Vec<String> {
        let fmt = FORMATETC {
            cfFormat: CF_HDROP.0,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        let Ok(mut med) = obj.GetData(&fmt) else {
            // Some file managers offer only the shell's item list (no
            // CF_HDROP): turn those items into paths.
            return read_idlist(obj);
        };
        let h = HDROP(med.u.hGlobal.0);
        let n = DragQueryFileW(h, 0xFFFF_FFFF, None);
        let mut out = Vec::new();
        for i in 0..n {
            let len = DragQueryFileW(h, i, None) as usize;
            let mut buf = vec![0u16; len + 1];
            let got = DragQueryFileW(h, i, Some(&mut buf)) as usize;
            out.push(String::from_utf16_lossy(&buf[..got.min(len)]));
        }
        ReleaseStgMedium(&mut med);
        out
    }

    /// Paths from "Shell IDList Array" (a CIDA: count, offsets, then the
    /// parent folder's ID list followed by each item's, relative to it).
    unsafe fn read_idlist(obj: &IDataObject) -> Vec<String> {
        let cf = RegisterClipboardFormatW(w!("Shell IDList Array"));
        if cf == 0 {
            return Vec::new();
        }
        let fmt = FORMATETC {
            cfFormat: cf as u16,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        let Ok(mut med) = obj.GetData(&fmt) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let hg = med.u.hGlobal;
        let base = GlobalLock(hg) as *const u8;
        if !base.is_null() {
            let size = GlobalSize(hg);
            let rd = |off: usize| -> Option<u32> {
                if off + 4 > size {
                    None
                } else {
                    Some(std::ptr::read_unaligned(base.add(off) as *const u32))
                }
            };
            if let Some(n) = rd(0) {
                let n = n.min(4096) as usize;
                let parent_off = rd(4).unwrap_or(0) as usize;
                if parent_off > 0 && parent_off < size {
                    let parent = base.add(parent_off) as *const ITEMIDLIST;
                    for i in 0..n {
                        let Some(off) = rd(8 + i * 4) else { break };
                        let off = off as usize;
                        if off == 0 || off >= size {
                            continue;
                        }
                        let child = base.add(off) as *const ITEMIDLIST;
                        let full = ILCombine(Some(parent), Some(child));
                        if full.is_null() {
                            continue;
                        }
                        let mut buf = [0u16; 1024];
                        if SHGetPathFromIDListEx(full, &mut buf, GPFIDL_DEFAULT).as_bool() {
                            let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
                            if len > 0 {
                                out.push(String::from_utf16_lossy(&buf[..len]));
                            }
                        }
                        ILFree(Some(full));
                    }
                }
            }
            let _ = GlobalUnlock(hg);
        }
        ReleaseStgMedium(&mut med);
        if !out.is_empty() {
            dlog(&format!("drop: {} path(s) from the shell item list", out.len()));
        }
        out
    }

    #[implement(IDropTarget)]
    struct FileDrop {
        ok: Cell<bool>,
        tag: &'static str, // the line's window label, or "catcher"
    }

    /// The effect to answer with: copy (ClipLine only keeps a reference); a
    /// source that allows no copy gets a link. Never move — the source
    /// would then delete its file.
    fn pick_effect(allowed: *mut DROPEFFECT) -> DROPEFFECT {
        let a = unsafe { allowed.as_ref().copied().unwrap_or(DROPEFFECT_COPY) };
        if (a.0 & DROPEFFECT_COPY.0) != 0 || a.0 == 0 {
            DROPEFFECT_COPY
        } else if (a.0 & DROPEFFECT_LINK.0) != 0 {
            DROPEFFECT_LINK
        } else {
            DROPEFFECT_COPY
        }
    }

    impl IDropTarget_Impl for FileDrop_Impl {
        fn DragEnter(
            &self,
            obj: Option<&IDataObject>,
            _k: MODIFIERKEYS_FLAGS,
            _pt: &POINTL,
            eff: *mut DROPEFFECT,
        ) -> Result<()> {
            let paths = obj.map(|o| unsafe { read_hdrop(o) }).unwrap_or_default();
            let ok = !paths.is_empty();
            self.ok.set(ok);
            let allowed = unsafe { eff.as_ref().map(|e| e.0).unwrap_or(0) };
            dlog(&format!("droptarget({}) enter files={} allowed={allowed}", self.tag, paths.len()));
            if !ok {
                if let Some(o) = obj {
                    dlog(&format!("droptarget({}) offered: {}", self.tag, unsafe { formats_of(o) }));
                }
            }
            unsafe { *eff = if ok { pick_effect(eff) } else { DROPEFFECT_NONE } };
            if ok {
                ENTERED.store(true, Relaxed);
                ENTER_AT.store(now_ms(), Relaxed);
                if let Ok(mut v) = ENTER_PATHS.lock() {
                    *v = paths.clone();
                }
                emit_drop(self.tag, "enter", paths);
            }
            Ok(())
        }
        fn DragOver(&self, _k: MODIFIERKEYS_FLAGS, _pt: &POINTL, eff: *mut DROPEFFECT) -> Result<()> {
            unsafe { *eff = if self.ok.get() { pick_effect(eff) } else { DROPEFFECT_NONE } };
            if self.ok.get() {
                emit_drop(self.tag, "over", Vec::new());
            }
            Ok(())
        }
        fn DragLeave(&self) -> Result<()> {
            dlog(&format!("droptarget({}) leave", self.tag));
            if self.ok.get() {
                emit_drop(self.tag, "leave", Vec::new());
            }
            self.ok.set(false);
            Ok(())
        }
        fn Drop(
            &self,
            obj: Option<&IDataObject>,
            _k: MODIFIERKEYS_FLAGS,
            _pt: &POINTL,
            eff: *mut DROPEFFECT,
        ) -> Result<()> {
            let paths = obj.map(|o| unsafe { read_hdrop(o) }).unwrap_or_default();
            dlog(&format!("droptarget({}) drop files={}", self.tag, paths.len()));
            self.ok.set(false);
            unsafe { *eff = if paths.is_empty() { DROPEFFECT_NONE } else { pick_effect(eff) } };
            if !paths.is_empty() {
                emit_drop(self.tag, "drop", paths);
            }
            Ok(())
        }
    }

    thread_local! {
        static TARGETS: RefCell<Vec<IDropTarget>> = RefCell::new(Vec::new());
    }

    unsafe extern "system" fn collect_child(h: HWND, l: LPARAM) -> WBOOL {
        let v = &mut *(l.0 as *mut Vec<HWND>);
        v.push(h);
        WBOOL(1)
    }

    /// (Re)register our drop target on the window and all its children.
    /// Must run on the window's (main) thread.
    pub fn install_drop_target(parent: isize, tag: &'static str) {
        init_ole();
        unsafe {
            let parent = HWND(parent as *mut core::ffi::c_void);
            let mut hwnds: Vec<HWND> = vec![parent];
            let _ = EnumChildWindows(
                parent,
                Some(collect_child),
                LPARAM(&mut hwnds as *mut Vec<HWND> as isize),
            );
            let mut n = 0;
            TARGETS.with(|t| {
                let mut t = t.borrow_mut();
                t.clear();
                for h in hwnds {
                    let target: IDropTarget = FileDrop { ok: Cell::new(false), tag }.into();
                    let _ = RevokeDragDrop(h);
                    if RegisterDragDrop(h, &target).is_ok() {
                        n += 1;
                        t.push(target);
                    }
                }
            });
            dlog(&format!("drop target installed on {n} window(s)"));
        }
    }

    /// For the log: the clipboard formats a drag offers (names where they
    /// are registered ones, numbers for the standard ones).
    unsafe fn formats_of(obj: &IDataObject) -> String {
        use windows::Win32::System::Com::DATADIR_GET;
        use windows::Win32::System::DataExchange::GetClipboardFormatNameW;
        let Ok(en) = obj.EnumFormatEtc(DATADIR_GET.0 as u32) else {
            return "?".into();
        };
        let mut out = Vec::new();
        let mut f = [FORMATETC::default()];
        while out.len() < 24 {
            let mut got = 0u32;
            if en.Next(&mut f, Some(&mut got)).is_err() || got == 0 {
                break;
            }
            let cf = f[0].cfFormat;
            let mut buf = [0u16; 128];
            let n = GetClipboardFormatNameW(cf as u32, &mut buf).max(0) as usize;
            out.push(if n > 0 { String::from_utf16_lossy(&buf[..n]) } else { cf.to_string() });
        }
        out.join(", ")
    }

    // ------------------------------------------------------------------
    // The catcher: while a file drag caught at the top edge is in the air,
    // a native, all but invisible window lies over the line and is the drop
    // target. The line itself is a WebView whose child windows register
    // drop targets of their own; those often won the race and the files
    // vanished inside WebView2. This window has only ours, registered once.
    // ------------------------------------------------------------------

    static CATCH_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
    static CATCH_RECT: std::sync::Mutex<Option<(i32, i32, i32, i32)>> = std::sync::Mutex::new(None);
    static CATCH_START: Once = Once::new();
    const CATCH_SHOW: u32 = 0x8000 + 21; // WM_APP + 21
    const CATCH_HIDE: u32 = 0x8000 + 22;

    unsafe extern "system" fn catcher_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        use windows::Win32::UI::WindowsAndMessaging::{
            DefWindowProcW, SetWindowPos, ShowWindow, HWND_TOPMOST, MA_NOACTIVATE, SWP_NOACTIVATE,
            SWP_SHOWWINDOW, SW_HIDE, WM_MOUSEACTIVATE,
        };
        match msg {
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            CATCH_SHOW => {
                if let Some((x, y, w, hh)) = *CATCH_RECT.lock().unwrap() {
                    let _ = SetWindowPos(h, HWND_TOPMOST, x, y, w, hh, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                }
                LRESULT(0)
            }
            CATCH_HIDE => {
                if CATCH_RECT.lock().unwrap().is_none() {
                    let _ = ShowWindow(h, SW_HIDE);
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(h, msg, wp, lp),
        }
    }

    fn catcher_start() {
        std::thread::spawn(|| unsafe {
            use windows::Win32::Foundation::COLORREF;
            use windows::Win32::Graphics::Gdi::{GetStockObject, BLACK_BRUSH, HBRUSH};
            use windows::Win32::UI::WindowsAndMessaging::{
                CreateWindowExW, DispatchMessageW, LoadCursorW, PostMessageW, RegisterClassW,
                SetLayeredWindowAttributes, TranslateMessage, IDC_ARROW, LWA_ALPHA, WNDCLASSW,
                WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
            };
            // A drop target needs OLE on the thread that owns the window.
            let _ = OleInitialize(None);
            let Ok(inst) = GetModuleHandleW(None) else { return };
            let wc = WNDCLASSW {
                lpfnWndProc: Some(catcher_proc),
                hInstance: inst.into(),
                lpszClassName: w!("ClipLineDropCatcher"),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                ..Default::default()
            };
            RegisterClassW(&wc);
            let Ok(h) = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("ClipLineDropCatcher"),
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
                dlog("catcher: window not created");
                return;
            };
            // Alpha 1 of 255: invisible, but still hit by the pointer (alpha
            // 0 or WS_EX_TRANSPARENT would let the drag fall through).
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 1, LWA_ALPHA);
            let target: IDropTarget = FileDrop { ok: Cell::new(false), tag: "catcher" }.into();
            if let Err(e) = RegisterDragDrop(h, &target) {
                dlog(&format!("catcher: RegisterDragDrop failed: {e}"));
            }
            CATCH_HWND.store(h.0 as isize, Relaxed);
            if CATCH_RECT.lock().unwrap().is_some() {
                let _ = PostMessageW(h, CATCH_SHOW, WPARAM(0), LPARAM(0));
            }
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            drop(target);
        });
    }

    fn catcher_post(msg: u32) {
        use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
        let v = CATCH_HWND.load(Relaxed);
        if v != 0 {
            unsafe {
                let _ = PostMessageW(HWND(v as *mut _), msg, WPARAM(0), LPARAM(0));
            }
        }
    }

    /// Lay the catcher over the line window (its current rectangle) and keep
    /// it on top. Call again after the line has moved or resized.
    pub fn catcher_show(line: isize) {
        use windows::Win32::Foundation::RECT;
        use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
        let mut r = RECT::default();
        if unsafe { GetWindowRect(HWND(line as *mut _), &mut r) }.is_err() || r.right <= r.left || r.bottom <= r.top {
            return;
        }
        let want = (r.left, r.top, r.right - r.left, r.bottom - r.top);
        let first = {
            let mut g = CATCH_RECT.lock().unwrap();
            let first = g.is_none();
            *g = Some(want);
            first
        };
        if first {
            dlog(&format!("catcher: over the line at {want:?}"));
        }
        CATCH_START.call_once(catcher_start);
        catcher_post(CATCH_SHOW);
    }

    pub fn catcher_hide() {
        {
            let mut g = CATCH_RECT.lock().unwrap();
            if g.is_none() {
                return;
            }
            *g = None;
        }
        dlog("catcher: hidden");
        catcher_post(CATCH_HIDE);
    }

    // ------------------------------------------------------------------
    // Fallback for the top-edge catch: when a drag from Explorer is released
    // over the line but Windows never delivered it to our drop target, ask
    // Explorer which items are selected in the window the drag began in —
    // dragged items are always the selected ones.
    // ------------------------------------------------------------------

    pub fn explorer_selection_at(x: i32, y: i32) -> Vec<String> {
        use windows::core::{Interface, VARIANT};
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, IServiceProvider, CLSCTX_ALL,
            COINIT_APARTMENTTHREADED,
        };
        use windows::Win32::UI::Shell::{
            IFolderView2, IShellBrowser, IShellWindows, IWebBrowserApp, ShellWindows,
            SIGDN_FILESYSPATH, SID_STopLevelBrowser, SWC_DESKTOP, SWFO_NEEDDISPATCH,
        };
        use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;

        unsafe fn selection_of(disp: &windows::Win32::System::Com::IDispatch) -> Option<(HWND, Vec<String>)> {
            let sp: IServiceProvider = disp.cast().ok()?;
            let sb: IShellBrowser = sp.QueryService(&SID_STopLevelBrowser).ok()?;
            let view = sb.QueryActiveShellView().ok()?;
            let view_hwnd = view.GetWindow().unwrap_or_default();
            let fv: IFolderView2 = view.cast().ok()?;
            let arr = fv.GetSelection(false).ok()?;
            let n = arr.GetCount().ok()?;
            let mut out = Vec::new();
            for i in 0..n {
                if let Ok(item) = arr.GetItemAt(i) {
                    if let Ok(p) = item.GetDisplayName(SIGDN_FILESYSPATH) {
                        out.push(p.to_string().unwrap_or_default());
                        CoTaskMemFree(Some(p.0 as *const _));
                    }
                }
            }
            out.retain(|s| !s.is_empty());
            Some((view_hwnd, out))
        }

        // Run on a fresh STA thread so COM state never leaks into other threads.
        std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let h = WindowFromPoint(POINT { x, y });
            let root = GetAncestor(h, GA_ROOT);
            let mut buf = [0u16; 64];
            let n = GetClassNameW(root, &mut buf).max(0) as usize;
            let cls = String::from_utf16_lossy(&buf[..n]);
            let Ok(sw) = CoCreateInstance::<_, IShellWindows>(&ShellWindows, None, CLSCTX_ALL) else {
                dlog("selection: no ShellWindows");
                return Vec::new();
            };
            if cls == "Progman" || cls == "WorkerW" {
                let loc = VARIANT::from(0i32); // CSIDL_DESKTOP
                let root_v = VARIANT::default();
                let mut hw = 0i32;
                if let Ok(d) = sw.FindWindowSW(&loc, &root_v, SWC_DESKTOP, &mut hw, SWFO_NEEDDISPATCH) {
                    if let Some((_, v)) = selection_of(&d) {
                        dlog(&format!("selection: desktop -> {} item(s)", v.len()));
                        return v;
                    }
                }
                return Vec::new();
            }
            // A folder window; with tabs several entries share the HWND —
            // take the one whose view is visible.
            let count = sw.Count().unwrap_or(0);
            let mut fallback = Vec::new();
            for i in 0..count {
                let Ok(d) = sw.Item(&VARIANT::from(i)) else { continue };
                let Ok(wb) = d.cast::<IWebBrowserApp>() else { continue };
                let Ok(wh) = wb.HWND() else { continue };
                if wh.0 as isize != root.0 as isize {
                    continue;
                }
                if let Some((vh, v)) = selection_of(&d) {
                    if IsWindowVisible(vh).as_bool() {
                        dlog(&format!("selection: folder window -> {} item(s)", v.len()));
                        return v;
                    }
                    if fallback.is_empty() {
                        fallback = v;
                    }
                }
            }
            dlog(&format!("selection: fallback {} item(s) (class {cls})", fallback.len()));
            fallback
        })
        .join()
        .unwrap_or_default()
    }

    /// Drag real files out (file / image cards): the shell's own data object,
    /// exactly what Explorer produces. `mov` = offer move only (Shift).
    pub fn drag_files(paths: &[String], mov: bool) -> std::result::Result<bool, String> {
        init_ole();
        unsafe {
            let wide: Vec<Vec<u16>> = paths
                .iter()
                .map(|p| p.encode_utf16().chain(std::iter::once(0)).collect())
                .collect();
            let pidls: Vec<*mut windows::Win32::UI::Shell::Common::ITEMIDLIST> = wide
                .iter()
                .map(|w| ILCreateFromPathW(PCWSTR(w.as_ptr())))
                .filter(|p| !p.is_null())
                .collect();
            if pidls.is_empty() {
                dlog("drag_files: no valid paths");
                return Err("文件不存在".into());
            }
            let list: Vec<*const _> = pidls.iter().map(|p| *p as *const _).collect();
            let obj = SHCreateShellItemArrayFromIDLists(&list)
                .and_then(|a| a.BindToHandler::<_, IDataObject>(None, &BHID_DataObject));
            for p in &pidls {
                ILFree(Some(*p as *const _));
            }
            let obj = obj.map_err(|e| {
                dlog(&format!("drag_files: data object failed {e}"));
                e.to_string()
            })?;
            let src: IDropSource = DropSource.into();
            let mut eff = DROPEFFECT::default();
            let allowed = if mov { DROPEFFECT_MOVE } else { DROPEFFECT_COPY };
            dlog(&format!("drag_files start n={} move={mov}", paths.len()));
            let hr = DoDragDrop(&obj, &src, allowed, &mut eff);
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            dlog(&format!(
                "drag_files -> {:#x}, effect={}, released over explorer={}",
                hr.0,
                eff.0,
                point_is_explorer(p)
            ));
            Ok(hr == DRAGDROP_S_DROP)
        }
    }

    /// Run a modal OLE drag of `text`, backed by `file` for Explorer drops.
    /// Must be called on the UI (main) thread. Returns true if dropped.
    pub fn drag_text(text: &str, file: &PathBuf) -> std::result::Result<bool, String> {
        init_ole();
        let mut wtext: Vec<u16> = text.encode_utf16().collect();
        wtext.push(0);
        let wfile: Vec<u16> = file.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        unsafe {
            dlog(&format!("drag_text start, file={}", file.display()));
            LAST_EXPLORER.store(false, Relaxed);
            DRAG_ACTIVE.store(true, Relaxed);
            let file = shell_file_object(&wfile).map_err(|e| { dlog(&format!("shell_file_object failed: {e}")); e.to_string() })?;
            let data: IDataObject = TextData { text: wtext, file }.into();
            let src: IDropSource = DropSource.into();
            let mut eff = DROPEFFECT::default();
            let hr = DoDragDrop(&data, &src, DROPEFFECT_COPY | DROPEFFECT_MOVE, &mut eff);
            DRAG_ACTIVE.store(false, Relaxed);
            dlog(&format!("DoDragDrop -> {:#x}, effect={}", hr.0, eff.0));
            Ok(hr == DRAGDROP_S_DROP)
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use std::path::PathBuf;
    pub fn start_mouse_hook() {}
    pub fn left_drag_info() -> Option<(i32, i32, u64)> {
        None
    }
    pub fn drag_text(_text: &str, _file: &PathBuf) -> Result<bool, String> {
        Err("text drag is only available on Windows".into())
    }
    pub fn set_drag_apps(_text: &str) {}
    pub fn app_at_xy(_x: i32, _y: i32) -> String {
        String::new()
    }
    pub fn point_is_file_source_xy(_x: i32, _y: i32) -> bool {
        false
    }
    pub fn point_is_explorer_xy(_x: i32, _y: i32) -> bool {
        false
    }
    pub fn set_drop_callback(_f: Box<dyn Fn(&'static str, &'static str, Vec<String>) + Send + Sync>) {}
    pub fn install_drop_target(_parent: isize, _tag: &'static str) {}
    pub fn catcher_show(_line: isize) {}
    pub fn catcher_hide() {}
    pub fn drop_entered() -> bool {
        false
    }
    pub fn reset_entered() {}
    pub fn take_enter_paths() -> Vec<String> {
        Vec::new()
    }
    pub fn window_under_cursor() -> String {
        String::new()
    }
    pub fn explorer_selection_at(_x: i32, _y: i32) -> Vec<String> {
        Vec::new()
    }
    pub fn drag_files(_paths: &[String], _mov: bool) -> Result<bool, String> {
        Err("file drag is only available on Windows".into())
    }
}

pub use imp::*;
