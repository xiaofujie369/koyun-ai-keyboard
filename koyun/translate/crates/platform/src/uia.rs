//! UI Automation 查询放在独立线程并限时：对方程序卡住时不能拖住我们。
use std::{sync::mpsc, thread, time::Duration};
use windows::core::Interface;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Accessibility::*;

fn with_focused<T: Send + 'static>(wait: Duration, f: impl FnOnce(&IUIAutomationElement) -> Option<T> + Send + 'static) -> Option<T> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || unsafe {
        let init = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let r = (|| {
            let a: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
            f(&a.GetFocusedElement().ok()?)
        })();
        let _ = tx.send(r);
        if init {
            CoUninitialize();
        }
    });
    rx.recv_timeout(wait).ok().flatten()
}

/// 问不出来时为 None。
pub fn focused_is_password(pid: u32) -> Option<bool> {
    with_focused(Duration::from_millis(300), move |e| unsafe {
        // 焦点在别的进程里时这个答案不算数（浏览器的渲染进程例外，但它们由主进程代答）。
        (e.CurrentProcessId().ok()? as u32 == pid).then(|| e.CurrentIsPassword().ok().map(|b| b.as_bool())).flatten()
    })
}

pub fn selected_text() -> Option<String> {
    with_focused(Duration::from_millis(500), |e| unsafe {
        if e.CurrentIsPassword().ok()?.as_bool() {
            return None;
        }
        let p: IUIAutomationTextPattern = e.GetCurrentPattern(UIA_TextPatternId).ok()?.cast().ok()?;
        let ranges = p.GetSelection().ok()?;
        let mut out = String::new();
        for i in 0..ranges.Length().ok()? {
            out.push_str(&ranges.GetElement(i).ok()?.GetText(20_000).ok()?.to_string());
        }
        (!out.trim().is_empty()).then_some(out)
    })
}
