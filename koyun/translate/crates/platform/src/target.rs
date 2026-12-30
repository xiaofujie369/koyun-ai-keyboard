use crate::{uia, InsertError, Target};
use std::time::{Duration, Instant};
use windows::core::PWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::Security::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::*;

fn hwnd(v: isize) -> HWND {
    HWND(v as *mut _)
}

fn exe_name(pid: u32) -> String {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        if ok { String::from_utf16_lossy(&buf[..n as usize]).rsplit('\\').next().unwrap_or("").to_owned() } else { String::new() }
    }
}

/// None 表示查不到，对别的进程来说通常就是权限比我们高。
fn elevated(pid: u32) -> Option<bool> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut token = HANDLE::default();
        let opened = OpenProcessToken(p, TOKEN_QUERY, &mut token);
        let _ = CloseHandle(p);
        opened.ok()?;
        let mut e = TOKEN_ELEVATION::default();
        let mut n = 0;
        let r = GetTokenInformation(token, TokenElevation, Some(&mut e as *mut _ as *mut _), size_of::<TOKEN_ELEVATION>() as u32, &mut n);
        let _ = CloseHandle(token);
        r.ok()?;
        Some(e.TokenIsElevated != 0)
    }
}

fn focus_of(window: HWND) -> HWND {
    unsafe {
        let mut g = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let _ = GetGUIThreadInfo(GetWindowThreadProcessId(window, None), &mut g);
        g.hwndFocus
    }
}

fn class_of(window: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(window, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// 传统 Edit 控件看样式，其他控件问 UI Automation。
pub fn password_focused(window: HWND, pid: u32) -> bool {
    const ES_PASSWORD_STYLE: isize = 0x20;
    let f = focus_of(window);
    let class = class_of(f).to_ascii_lowercase();
    if !f.is_invalid() && class.contains("edit") && !class.contains("rich") && unsafe { GetWindowLongPtrW(f, GWL_STYLE) } & ES_PASSWORD_STYLE != 0 {
        return true;
    }
    uia::focused_is_password(pid).unwrap_or(false)
}

/// 当前前台窗口。前台是我们自己、桌面或任务栏时返回 None。
/// 前台是不是我们自己的窗口。
pub fn foreground_is_ours() -> bool {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
        pid == GetCurrentProcessId()
    }
}

pub fn capture() -> Option<Target> {
    unsafe {
        let w = GetForegroundWindow();
        if w.is_invalid() {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(w, Some(&mut pid));
        let class = class_of(w);
        if pid == GetCurrentProcessId() || ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"].contains(&class.as_str()) {
            return None;
        }
        let ours = elevated(GetCurrentProcessId()).unwrap_or(false);
        Some(Target { hwnd: w.0 as isize, focus: focus_of(w).0 as isize, pid, exe: exe_name(pid), class, elevated: !ours && elevated(pid).unwrap_or(true), password: password_focused(w, pid) })
    }
}

pub fn is_foreground(t: &Target) -> bool {
    unsafe { GetForegroundWindow() == hwnd(t.hwnd) }
}

/// 切回目标并确认焦点落在原来的输入框所在窗口。
pub fn activate(t: &Target) -> Result<(), InsertError> {
    unsafe {
        let w = hwnd(t.hwnd);
        let mut pid = 0;
        if !IsWindow(Some(w)).as_bool() || GetWindowThreadProcessId(w, Some(&mut pid)) == 0 || pid != t.pid {
            return Err(InsertError::TargetGone);
        }
        if IsIconic(w).as_bool() {
            let _ = ShowWindow(w, SW_RESTORE);
        }
        let end = Instant::now() + Duration::from_millis(800);
        while !is_foreground(t) {
            let _ = SetForegroundWindow(w);
            if Instant::now() > end {
                return Err(InsertError::FocusFailed);
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        // 多数程序会自己恢复焦点，给它一点时间；没恢复才替它设。
        let want = hwnd(t.focus);
        let end = Instant::now() + Duration::from_millis(150);
        while !want.is_invalid() && focus_of(w) != want && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        if !want.is_invalid() && focus_of(w) != want && IsWindow(Some(want)).as_bool() {
            let (me, other) = (GetCurrentThreadId(), GetWindowThreadProcessId(want, None));
            if AttachThreadInput(me, other, true).as_bool() {
                let _ = SetFocus(Some(want));
                let _ = AttachThreadInput(me, other, false);
            }
        }
        if is_foreground(t) { Ok(()) } else { Err(InsertError::FocusFailed) }
    }
}

/// 光标的屏幕位置；程序不提供时用整个窗口。返回 (左, 上, 右, 下)。
pub fn caret_or_window_rect(t: &Target) -> Option<(i32, i32, i32, i32)> {
    unsafe {
        let w = hwnd(t.hwnd);
        let mut g = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let _ = GetGUIThreadInfo(GetWindowThreadProcessId(w, None), &mut g);
        if !g.hwndCaret.is_invalid() && g.rcCaret.bottom > g.rcCaret.top {
            let mut a = POINT { x: g.rcCaret.left, y: g.rcCaret.top };
            let mut b = POINT { x: g.rcCaret.right, y: g.rcCaret.bottom };
            if ClientToScreen(g.hwndCaret, &mut a).as_bool() && ClientToScreen(g.hwndCaret, &mut b).as_bool() {
                return Some((a.x, a.y, b.x, b.y));
            }
        }
        let mut r = RECT::default();
        GetWindowRect(w, &mut r).ok()?;
        Some((r.left, r.top, r.right, r.bottom))
    }
}
