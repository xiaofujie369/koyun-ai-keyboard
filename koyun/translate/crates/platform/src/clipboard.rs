//! 带回执的剪贴板粘贴。
//!
//! 移植自 Handy（https://github.com/cjpais/Handy，提交 cbde284ecdd9c157a9fea81ee7459b4967f9d840，
//! MIT License，Copyright (c) 2025 CJ Pais，全文见 licenses/Handy-MIT.txt），
//! 去掉了自动回车和对 Tauri 的依赖，增加了把“有没有被读走”返回给调用方。
//!
//! 译文以延迟渲染方式放进剪贴板，目标程序真正读取时系统会发来 WM_RENDERFORMAT，这就是回执。
//! 回执安静下来以后恢复原来的剪贴板；期间用户复制了别的东西就不再动它。
use crate::Outcome;
use std::sync::{mpsc::Sender, Arc, Mutex, Once};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const QUIET: Duration = Duration::from_millis(200);
const RESTORE_TIMEOUT: Duration = Duration::from_secs(8);
const FAILED_TIMEOUT: Duration = Duration::from_millis(500);
/// 调用方最多等这么久的回执；之后仍由后台线程负责恢复剪贴板。
const REPORT_TIMEOUT: Duration = Duration::from_millis(1500);
const CLASS: PCWSTR = w!("KoyunTranslatePasteTx");
const MAX_FORMAT_BYTES: usize = 64 * 1024 * 1024;

struct TxState {
    published: Instant,
    injected: Option<Instant>,
    failed: bool,
    receipts: Vec<Instant>,
    lost: bool,
    done: bool,
}
impl TxState {
    fn receipt(&self) -> Option<Instant> {
        let at = self.injected?;
        self.receipts.iter().copied().rev().find(|t| *t >= at)
    }
    fn finished(&self, now: Instant) -> bool {
        self.lost || self.done || self.receipt().is_some_and(|t| now.duration_since(t) >= QUIET) || now.duration_since(self.published) >= if self.failed { FAILED_TIMEOUT } else { RESTORE_TIMEOUT }
    }
}

struct Tx {
    state: Mutex<TxState>,
    text: Vec<u16>,
    saved: Mutex<Option<Snapshot>>,
    sequence: Mutex<u32>,
}

static PENDING: Mutex<Option<Arc<Tx>>> = Mutex::new(None);

/// 别的程序可能正占着剪贴板，稍等重试。
unsafe fn open(owner: Option<HWND>) -> Result<(), String> {
    for _ in 0..20 {
        if OpenClipboard(owner).is_ok() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(15));
    }
    Err("剪贴板被其他程序占用".into())
}

unsafe fn put(format: u32, data: &[u8]) -> bool {
    let Ok(hg) = GlobalAlloc(GMEM_MOVEABLE, data.len()) else { return false };
    let p = GlobalLock(hg) as *mut u8;
    if !p.is_null() {
        std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
        let _ = GlobalUnlock(hg);
        if SetClipboardData(format, Some(HANDLE(hg.0))).is_ok() {
            return true;
        }
    }
    let _ = GlobalFree(Some(hg));
    false
}

unsafe fn put_text(text: &[u16]) -> bool {
    put(CF_UNICODETEXT.0 as u32, std::slice::from_raw_parts(text.as_ptr() as *const u8, text.len() * 2))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn copy_text(text: &str) -> Result<(), String> {
    settle_pending();
    unsafe {
        open(None)?;
        let ok = EmptyClipboard().is_ok() && put_text(&wide(&text.replace("\r\n", "\n").replace('\n', "\r\n")));
        let _ = CloseClipboard();
        if ok { Ok(()) } else { Err("写入剪贴板失败".into()) }
    }
}

pub fn read_text() -> Option<String> {
    unsafe {
        open(None).ok()?;
        let text = (|| {
            let h = GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?;
            let hg = HGLOBAL(h.0);
            let p = GlobalLock(hg) as *const u16;
            if p.is_null() {
                return None;
            }
            let units = std::slice::from_raw_parts(p, GlobalSize(hg) / 2);
            let end = units.iter().position(|u| *u == 0).unwrap_or(units.len());
            let s = String::from_utf16_lossy(&units[..end]);
            let _ = GlobalUnlock(hg);
            Some(s)
        })();
        let _ = CloseClipboard();
        text
    }
}

/// 剪贴板内容的完整副本，包括图片和各程序自己的格式。
pub struct Snapshot {
    formats: Vec<(u32, Vec<u8>)>,
    bitmap: Option<usize>,
}
impl Snapshot {
    pub fn take() -> Result<Self, String> {
        unsafe { Self::take_for(None) }
    }

    unsafe fn take_for(owner: Option<HWND>) -> Result<Self, String> {
        open(owner)?;
        let mut s = Snapshot { formats: vec![], bitmap: None };
        let mut f = 0;
        loop {
            f = EnumClipboardFormats(f);
            if f == 0 {
                break;
            }
            if f == CF_BITMAP.0 as u32 {
                if let Ok(c) = GetClipboardData(f).and_then(|h| CopyImage(h, IMAGE_BITMAP, 0, 0, LR_CREATEDIBSECTION)) {
                    s.bitmap = Some(c.0 as usize);
                }
                continue;
            }
            // 这些格式的句柄不是普通内存，不能按字节复制。
            if [CF_ENHMETAFILE, CF_DSPENHMETAFILE, CF_METAFILEPICT, CF_DSPBITMAP, CF_DSPMETAFILEPICT, CF_DSPTEXT, CF_OWNERDISPLAY, CF_PALETTE].iter().any(|x| x.0 as u32 == f) {
                continue;
            }
            if let Ok(h) = GetClipboardData(f) {
                let hg = HGLOBAL(h.0);
                let size = GlobalSize(hg);
                if size == 0 || size > MAX_FORMAT_BYTES {
                    continue;
                }
                let p = GlobalLock(hg) as *const u8;
                if !p.is_null() {
                    s.formats.push((f, std::slice::from_raw_parts(p, size).to_vec()));
                    let _ = GlobalUnlock(hg);
                }
            }
        }
        let _ = CloseClipboard();
        Ok(s)
    }

    pub fn restore(self) {
        unsafe {
            if open(None).is_err() {
                return;
            }
            let _ = EmptyClipboard();
            for (f, d) in &self.formats {
                put(*f, d);
            }
            if let Some(b) = self.bitmap {
                let _ = SetClipboardData(CF_BITMAP.0 as u32, Some(HANDLE(b as *mut _)));
            }
            let _ = CloseClipboard();
        }
    }
}

/// 上一次粘贴还占着剪贴板时先了结它，免得把译文当成用户原来的内容存下来。
pub fn settle_pending() {
    let Some(tx) = PENDING.lock().unwrap().take() else { return };
    tx.state.lock().unwrap().done = true;
    if unsafe { GetClipboardSequenceNumber() } == *tx.sequence.lock().unwrap() {
        if let Some(s) = tx.saved.lock().unwrap().take() {
            s.restore();
        }
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let tx = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Tx;
    if tx.is_null() {
        return DefWindowProcW(h, m, wp, lp);
    }
    let tx = &*tx;
    match m {
        WM_RENDERFORMAT => {
            tx.state.lock().unwrap().receipts.push(Instant::now());
            if wp.0 as u32 == CF_UNICODETEXT.0 as u32 {
                put_text(&tx.text);
            }
        }
        // 窗口销毁时承诺还没兑现才会来，不算有人读取；这里要自己打开剪贴板。
        WM_RENDERALLFORMATS => {
            if OpenClipboard(Some(h)).is_ok() {
                if GetClipboardOwner().is_ok_and(|o| o == h) {
                    put_text(&tx.text);
                }
                let _ = CloseClipboard();
            }
        }
        WM_DESTROYCLIPBOARD => tx.state.lock().unwrap().lost = true,
        WM_TIMER => {
            let mut st = tx.state.lock().unwrap();
            if st.finished(Instant::now()) {
                let settled_elsewhere = st.done;
                st.done = true;
                let lost = st.lost;
                drop(st);
                if !settled_elsewhere {
                    if !lost && GetClipboardSequenceNumber() == *tx.sequence.lock().unwrap() {
                        if let Some(s) = tx.saved.lock().unwrap().take() {
                            s.restore();
                        }
                    }
                    let mut p = PENDING.lock().unwrap();
                    if p.as_ref().is_some_and(|x| std::ptr::eq(Arc::as_ptr(x), tx)) {
                        *p = None;
                    }
                }
                PostQuitMessage(0);
            }
        }
        _ => return DefWindowProcW(h, m, wp, lp),
    }
    LRESULT(0)
}

unsafe fn publish(h: HWND) -> Result<u32, String> {
    open(Some(h))?;
    let r = (|| {
        EmptyClipboard().map_err(|e| e.message())?;
        // 让剪贴板历史、云剪贴板和守规矩的剪贴板管理器忽略这次内容。
        for (name, v) in [(w!("ExcludeClipboardContentFromMonitorProcessing"), 1u32), (w!("CanIncludeInClipboardHistory"), 0), (w!("CanUploadToCloudClipboard"), 0)] {
            let f = RegisterClipboardFormatW(name);
            if f != 0 {
                put(f, &v.to_ne_bytes());
            }
        }
        // 句柄为空即延迟渲染；成功时返回值也是空，只有线程错误码非零才是真失败。
        SetLastError(ERROR_SUCCESS);
        match SetClipboardData(CF_UNICODETEXT.0 as u32, None) {
            Err(e) if e.code().is_err() => Err(e.message()),
            _ => Ok(()),
        }
    })();
    let _ = CloseClipboard();
    r.map(|_| GetClipboardSequenceNumber())
}

unsafe fn worker(tx: Arc<Tx>, ready: Sender<Result<(), String>>) {
    settle_pending();
    static CLASS_ONCE: Once = Once::new();
    let instance = HINSTANCE(GetModuleHandleW(None).map(|m| m.0).unwrap_or(std::ptr::null_mut()));
    CLASS_ONCE.call_once(|| {
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: instance, lpszClassName: CLASS, ..Default::default() });
    });
    let h = match CreateWindowExW(WINDOW_EX_STYLE(0), CLASS, w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(instance), None) {
        Ok(h) => h,
        Err(e) => {
            let _ = ready.send(Err(e.message()));
            return;
        }
    };
    let started = (|| {
        *tx.saved.lock().unwrap() = Some(Snapshot::take_for(Some(h))?);
        SetWindowLongPtrW(h, GWLP_USERDATA, Arc::as_ptr(&tx) as isize);
        let seq = publish(h).inspect_err(|_| {
            if let Some(s) = tx.saved.lock().unwrap().take() {
                s.restore();
            }
        })?;
        *tx.sequence.lock().unwrap() = seq;
        let mut st = tx.state.lock().unwrap();
        st.published = Instant::now();
        // EmptyClipboard 会先通知上一个所有者，不是我们失去了剪贴板。
        st.lost = false;
        Ok(())
    })();
    let ok = started.is_ok();
    if ok {
        *PENDING.lock().unwrap() = Some(tx.clone());
        SetTimer(Some(h), 1, 25, None);
    }
    let _ = ready.send(started);
    if ok {
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
    }
    let _ = DestroyWindow(h);
}

/// 发布译文、执行 `chord`（发送粘贴键），等到目标读取或超时。
pub fn paste(text: &str, chord: impl FnOnce() -> Result<(), String>) -> Result<Outcome, String> {
    let tx = Arc::new(Tx {
        state: Mutex::new(TxState { published: Instant::now(), injected: None, failed: false, receipts: vec![], lost: false, done: false }),
        text: wide(text),
        saved: Mutex::new(None),
        sequence: Mutex::new(0),
    });
    let (send, recv) = std::sync::mpsc::channel();
    let t2 = tx.clone();
    thread::spawn(move || unsafe { worker(t2, send) });
    recv.recv().map_err(|_| "剪贴板线程意外退出".to_owned())??;
    tx.state.lock().unwrap().injected = Some(Instant::now());
    if let Err(e) = chord() {
        tx.state.lock().unwrap().failed = true;
        return Err(e);
    }
    let end = Instant::now() + REPORT_TIMEOUT;
    loop {
        let st = tx.state.lock().unwrap();
        // 每种格式只会来一次回执：注入前就被别的程序读过的话，之后再读也不会通知，只能当作已填入。
        if st.receipt().is_some() || (!st.receipts.is_empty() && st.published.elapsed() > Duration::from_millis(400)) {
            return Ok(Outcome::Confirmed);
        }
        if Instant::now() > end {
            return Ok(Outcome::Unconfirmed);
        }
        drop(st);
        thread::sleep(Duration::from_millis(10));
    }
}
