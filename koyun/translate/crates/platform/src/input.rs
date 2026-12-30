use crate::target::{activate, is_foreground, password_focused};
use crate::{clipboard, is_terminal, uia, InsertError, Outcome, Target};
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    let scan = unsafe { MapVirtualKeyW(vk.0 as u32, MAPVK_VK_TO_VSC) } as u16;
    let mut flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
    if vk == VK_INSERT {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, ..Default::default() } } }
}

fn send(events: &[INPUT]) -> Result<(), String> {
    let n = unsafe { SendInput(events, size_of::<INPUT>() as i32) } as usize;
    if n == events.len() { Ok(()) } else { Err(format!("SendInput 只发出 {n}/{}", events.len())) }
}

fn chord(modifier: VIRTUAL_KEY, k: VIRTUAL_KEY) -> Result<(), String> {
    let r = send(&[key(modifier, false), key(k, false)]);
    // 太快松开会被一些程序漏掉。
    sleep(Duration::from_millis(60));
    let up = send(&[key(k, true), key(modifier, true)]);
    r.and(up)
}

/// 等用户松开确认用的按键。否则长按的 Enter 会落进聊天框，把消息发出去。
fn wait_released(limit: Duration) -> bool {
    let keys = [VK_RETURN, VK_SPACE, VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN];
    let end = Instant::now() + limit;
    loop {
        if keys.iter().all(|k| unsafe { GetAsyncKeyState(k.0 as i32) } >= 0) {
            return true;
        }
        if Instant::now() > end {
            return false;
        }
        sleep(Duration::from_millis(10));
    }
}

/// 逐字输入的上限（UTF-16 单元）。对方来不及处理时，按键会堆在它的消息队列里，而队列有上限。
const MAX_TYPED: usize = 2000;

fn type_text(t: &Target, text: &str) -> Result<(), InsertError> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut i = 0;
    while i < units.len() {
        if !is_foreground(t) {
            return Err(InsertError::Interrupted);
        }
        let mut end = (i + 16).min(units.len());
        // 代理对不能拆到两批里。
        if end < units.len() && (0xD800..0xDC00).contains(&units[end - 1]) {
            end += 1;
        }
        let ev: Vec<INPUT> = units[i..end]
            .iter()
            .flat_map(|u| [KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP].map(|f| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wScan: *u, dwFlags: KEYEVENTF_UNICODE | f, ..Default::default() } } }))
            .collect();
        send(&ev).map_err(InsertError::System)?;
        i = end;
        sleep(Duration::from_millis(4));
    }
    Ok(())
}

/// 切回 `t` 并填入 `text`。从不发送 Enter。`before_focus` 在真正切换前调用，用来收起面板。
pub fn insert(t: &Target, text: &str, typing: bool, before_focus: impl FnOnce()) -> Result<Outcome, InsertError> {
    if t.elevated {
        return Err(InsertError::Elevated);
    }
    let text = text.trim_matches(['\r', '\n']).replace("\r\n", "\n");
    let multiline = text.contains('\n');
    if multiline && is_terminal(&t.class) {
        return Err(InsertError::TerminalMultiline);
    }
    if typing && !multiline && text.encode_utf16().count() > MAX_TYPED {
        return Err(InsertError::TooLongToType);
    }
    if !wait_released(Duration::from_secs(3)) {
        return Err(InsertError::System("请松开键盘再试".into()));
    }
    // 先切前台再收起面板：此刻我们还是前台进程，系统才允许切换。
    let r = activate(t);
    before_focus();
    r.or_else(|e| if e == InsertError::FocusFailed { activate(t) } else { Err(e) })?;
    if password_focused(HWND(t.hwnd as *mut _), t.pid) {
        return Err(InsertError::Password);
    }
    if typing && !multiline {
        return type_text(t, &text).map(|_| Outcome::Confirmed);
    }
    if !is_foreground(t) {
        return Err(InsertError::Interrupted);
    }
    let (m, k) = if ["mintty", "PuTTY"].iter().any(|c| c.eq_ignore_ascii_case(&t.class)) { (VK_SHIFT, VK_INSERT) } else { (VK_CONTROL, VK_V) };
    clipboard::paste(&text.replace('\n', "\r\n"), || chord(m, k)).map_err(InsertError::System)
}

/// 读目标窗口里选中的文字，只在用户按下反向翻译快捷键时调用。
pub fn read_selection(t: &Target) -> Option<String> {
    if t.password || t.elevated {
        return None;
    }
    if let Some(s) = uia::selected_text() {
        return Some(s);
    }
    if is_terminal(&t.class) || !wait_released(Duration::from_millis(1200)) || !is_foreground(t) {
        return None;
    }
    // 对方不支持无障碍接口：模拟一次复制，再把剪贴板还原。
    clipboard::settle_pending();
    let saved = clipboard::Snapshot::take().ok()?;
    let before = unsafe { GetClipboardSequenceNumber() };
    chord(VK_CONTROL, VK_C).ok()?;
    let end = Instant::now() + Duration::from_millis(500);
    while unsafe { GetClipboardSequenceNumber() } == before {
        if Instant::now() > end {
            return None;
        }
        sleep(Duration::from_millis(10));
    }
    // 有的程序分几步写剪贴板，等它写完。
    let mut last = unsafe { GetClipboardSequenceNumber() };
    loop {
        sleep(Duration::from_millis(40));
        let now = unsafe { GetClipboardSequenceNumber() };
        if now == last || Instant::now() > end {
            break;
        }
        last = now;
    }
    let text = clipboard::read_text();
    if unsafe { GetClipboardSequenceNumber() } == last {
        saved.restore();
    }
    text.filter(|s| !s.trim().is_empty())
}
