//! 真实窗口和真实按键，给输入法测试用；不带参数时自检凭据读写。
#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    if let Some(i) = std::env::args().position(|a| a == "--target") {
        return imp::target(&std::env::args().nth(i + 1).unwrap());
    }
    // 端到端测试用来摆布和读取目标窗口。
    if let Some(i) = std::env::args().position(|a| a == "--do") {
        return imp::act(&std::env::args().nth(i + 1).unwrap());
    }
    std::process::exit(imp::run());
}

#[cfg(windows)]
mod imp {
    use koyun_platform::*;
    use std::{process::{Child, Command}, thread::sleep, time::{Duration}};
    use windows::core::{w, GUID, HSTRING, PCWSTR};
    use windows::Win32::Foundation::*;
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    use windows::Win32::UI::WindowsAndMessaging::*;

    const IME_CLSID: GUID = GUID::from_u128(0x83E8945E_9AC1_5783_A762_999755F96AC3);
    const IME_PROFILE: GUID = GUID::from_u128(0x27FA6526_217F_5FA0_9589_6A4449031C6F);

    /// 一个只有编辑框的窗口，Enter 会插入换行，所以误发的 Enter 看得见。
    pub fn target(kind: &str) {
        unsafe extern "system" fn proc(h: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
            match m {
                WM_SETFOCUS => { if let Ok(e) = GetDlgItem(Some(h), 7) { let _ = SetFocus(Some(e)); } LRESULT(0) }
                WM_DESTROY => { PostQuitMessage(0); LRESULT(0) }
                // 深色聊天窗口：黑底白字。
                WM_CTLCOLOREDIT if GetPropW(h, w!("dark")).0 as usize == 1 => {
                    let dc = HDC(a.0 as *mut _);
                    SetTextColor(dc, COLORREF(0xF0F0F0));
                    SetBkColor(dc, COLORREF(0x202020));
                    LRESULT(GetStockObject(BLACK_BRUSH).0 as isize)
                }
                _ => DefWindowProcW(h, m, a, b),
            }
        }
        unsafe {
            let class = w!("KoyunSelfTest");
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: class, ..Default::default() });
            let title = HSTRING::from(format!("KoyunSelfTest-{kind}"));
            let top = CreateWindowExW(WINDOW_EX_STYLE(0), class, &title, WS_OVERLAPPEDWINDOW | WS_VISIBLE, 60, 60, 500, 300, None, None, None, None).unwrap();
            if kind.ends_with("dark") {
                SetPropW(top, w!("dark"), Some(HANDLE(1 as *mut _))).unwrap();
            }
            // ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN，或 ES_PASSWORD
            let style = WINDOW_STYLE(if kind == "password" { 0x20 } else { 0x4 | 0x40 | 0x1000 });
            let edit = CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), PCWSTR::null(), WS_CHILD | WS_VISIBLE | style, 0, 0, 480, if kind.starts_with("ime") { 130 } else { 260 }, Some(top), Some(HMENU(7 as *mut _)), None, None).unwrap();
            if kind.starts_with("ime") {
                // 同一个窗口里的第二个输入框。
                CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), PCWSTR::null(), WS_CHILD | WS_VISIBLE | WS_BORDER | style, 0, 132, 480, 120, Some(top), Some(HMENU(8 as *mut _)), None, None).unwrap();
            }
            let _ = SetForegroundWindow(top);
            let _ = SetFocus(Some(edit));
            if kind.starts_with("ime") {
                // 窗口拿到焦点、消息循环转起来以后再切换，和用户按 Win+空格 的时机一样。
                SetTimer(Some(top), 1, 700, None);
            }
            let (mut ticks, mut state) = (0, String::new());
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                if m.message == WM_TIMER && m.hwnd == top {
                    if ticks == 0 {
                        use_koyun_ime();
                    }
                    ticks += 1;
                    let now = text_service_state().unwrap_or_else(|e| e.to_string());
                    if now != state {
                        println!("第 {ticks} 次：{now}");
                        state = now;
                    }
                }
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }

    /// 本线程改用装好的 Koyun 输入法（GUID 见 shared/contracts/msime_edition.h）。
    unsafe fn use_koyun_ime() {
        use windows::Win32::{System::Com::*, UI::TextServices::*};
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let m: ITfInputProcessorProfileMgr = CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER).unwrap();
        let r = m.ActivateProfile(TF_PROFILETYPE_INPUTPROCESSOR, 0x0804, &IME_CLSID, &IME_PROFILE, HKL::default(), TF_IPPMF_FORSESSION | TF_IPPMF_ENABLEPROFILE | TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE);
        let mut now = TF_INPUTPROCESSORPROFILE::default();
        let got = m.GetActiveProfile(&GUID_TFCAT_TIP_KEYBOARD, &mut now);
        println!("启用输入法：{r:?}，当前 {got:?} {:?} 语言 {:#x}", now.clsid, now.langid);
    }

    /// 本线程的输入法状态：有没有焦点文档，键盘是开（中文）还是关（英文），有没有被停用。
    unsafe fn text_service_state() -> windows::core::Result<String> {
        use windows::{core::Interface, Win32::{System::Com::*, UI::TextServices::*}};
        let m: ITfThreadMgr = CoCreateInstance(&CLSID_TF_ThreadMgr, None, CLSCTX_INPROC_SERVER)?;
        let read = |c: &ITfCompartmentMgr, id| c.GetCompartment(id).and_then(|c| c.GetValue()).map(|v| (v.Anonymous.Anonymous.vt.0, v.Anonymous.Anonymous.Anonymous.lVal));
        let open = read(&m.cast()?, &GUID_COMPARTMENT_KEYBOARD_OPENCLOSE);
        let doc = m.GetFocus();
        let top = doc.as_ref().ok().and_then(|d| d.GetTop().ok());
        let off = top.as_ref().map(|c| -> windows::core::Result<_> {
            let c: ITfCompartmentMgr = c.cast()?;
            Ok((read(&c, &GUID_COMPARTMENT_KEYBOARD_DISABLED), read(&c, &GUID_COMPARTMENT_EMPTYCONTEXT)))
        });
        let mut worker = false;
        let mut h = HWND::default();
        while let Ok(next) = FindWindowExW(Some(HWND_MESSAGE), Some(h), w!("MetasequoiaIMEWorkerWnd.koyun"), None) {
            worker |= GetWindowThreadProcessId(next, None) == windows::Win32::System::Threading::GetCurrentThreadId();
            h = next;
        }
        let layout = GetKeyboardLayout(0).0 as usize;
        Ok(format!("输入法已激活 {worker} 布局 {layout:#x} 线程焦点 {:?} 焦点文档 {} 上下文 {} 键盘开 {open:?} 停用/空 {off:?}", m.IsThreadFocus(), doc.is_ok(), top.is_some()))
    }

    /// 真键盘事件：字母数字和标点按美式键盘，`{ENTER}` 这样的写特殊键，`+{ENTER}` 是 Shift+Enter。
    fn type_keys(text: &str) {
        let mut rest = text;
        while !rest.is_empty() {
            // `~{ENTER}`：手快的人，Shift 和 Enter 几乎同时按下又松开。
            let quick = rest.starts_with("~{");
            let mut shift = quick || rest.starts_with("+{");
            // `^v`：按着 Ctrl。
            let ctrl = rest.len() > 1 && rest.starts_with('^');
            if ctrl { rest = &rest[1..]; }
            if shift {
                rest = &rest[1..];
            }
            let (key, n) = if let Some(end) = rest.strip_prefix('{').and_then(|r| r.find('}')) {
                (match &rest[1..=end] { "ENTER" => VK_RETURN, "SPACE" => VK_SPACE, "ESC" => VK_ESCAPE, "BACK" => VK_BACK, "LEFT" => VK_LEFT, "SHIFT" => VK_SHIFT, "TAB" => VK_TAB, k => panic!("未知按键 {k}") }, end + 2)
            } else {
                let c = rest.chars().next().unwrap();
                shift |= "?!:()".contains(c);
                (match c { ' ' => VK_SPACE, ',' => VK_OEM_COMMA, '.' => VK_OEM_PERIOD, '?' => VK_OEM_2, ':' => VK_OEM_1, '!' => VK_1, '(' => VK_9, ')' => VK_0, c => VIRTUAL_KEY(c.to_ascii_uppercase() as u16) }, c.len_utf8())
            };
            // 人按 Shift 至少几十毫秒。
            if shift { press(VK_SHIFT, false); if !quick { sleep(Duration::from_millis(40)); } }
            if ctrl { press(VK_CONTROL, false); }
            tap(key);
            if ctrl { press(VK_CONTROL, true); }
            if shift { if !quick { sleep(Duration::from_millis(40)); } press(VK_SHIFT, true); }
            rest = &rest[n..];
            sleep(Duration::from_millis(25));
        }
    }

    /// 译文浮窗：看得见就打印 `左 上 右 下 中心亮度`。
    fn float() {
        unsafe {
            let Ok(h) = FindWindowW(w!("KoyunTranslateFloat"), PCWSTR::null()) else { return println!("没有浮窗") };
            let mut r = RECT::default();
            if !IsWindowVisible(h).as_bool() || GetWindowRect(h, &mut r).is_err() { return println!("隐藏"); }
            let dc = GetDC(None);
            // 左边留白处，没有字。
            let p = GetPixel(dc, r.left + 6, (r.top + r.bottom) / 2).0;
            ReleaseDC(None, dc);
            println!("{} {} {} {} {}", r.left, r.top, r.right, r.bottom, p & 0xFF);
        }
    }

    fn click(x: i32, y: i32) {
        mouse(x, y, &[MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP]);
    }
    fn mouse(x: i32, y: i32, events: &[MOUSE_EVENT_FLAGS]) {
        unsafe {
            let _ = SetCursorPos(x, y);
            sleep(Duration::from_millis(60));
            for &f in events {
                SendInput(&[INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: f, ..Default::default() } } }], size_of::<INPUT>() as i32);
                sleep(Duration::from_millis(50));
            }
        }
        sleep(Duration::from_millis(200));
    }

    /// 点浮窗里的一处：`source`、`target` 是那两行文字，`fill`、`original`、`cancel` 是下面的按钮。
    /// 后面可以跟 `x2` 连点两下、`right` 点右键、`drag 另一处` 按住拖过去再松开。
    fn click_float(what: &str) {
        let mut words = what.split(' ');
        let (what, how, to) = (words.next().unwrap(), words.next().unwrap_or(""), words.next().unwrap_or(""));
        unsafe {
            let h = FindWindowW(w!("KoyunTranslateFloat"), PCWSTR::null()).unwrap();
            let mut r = RECT::default();
            GetWindowRect(h, &mut r).unwrap();
            let (w, tall) = (r.right - r.left, r.bottom - r.top);
            let hit = |x: i32, y: i32| SendMessageW(h, WM_APP + 4, None, Some(LPARAM(((y << 16) | x) as isize))).0;
            let row = tall - 16 * tall / 96;
            let place = |what: &str| match what {
                "source" => (40, tall / 5),
                "target" => (40, tall / 2),
                _ => {
                    let want = match what { "fill" => 1, "original" => 2, "cancel" => 3, _ => panic!("没有这个按钮") };
                    let all: Vec<i32> = (0..w).filter(|x| hit(*x, row) == want).collect();
                    (all[all.len() / 2], row)
                }
            };
            let (x, y) = place(what);
            println!("{} {x},{y} / {w}x{tall}", hit(x, y));
            match how {
                "right" => mouse(r.left + x, r.top + y, &[MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP]),
                "drag" => {
                    let (x2, y2) = place(to);
                    mouse(r.left + x, r.top + y, &[MOUSEEVENTF_LEFTDOWN]);
                    mouse(r.left + x2, r.top + y2, &[MOUSEEVENTF_LEFTUP]);
                }
                "x2" => mouse(r.left + x, r.top + y, &[MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP]),
                _ => click(r.left + x, r.top + y),
            }
        }
    }

    fn chord(k: VIRTUAL_KEY) {
        press(VK_CONTROL, false);
        press(VK_MENU, false);
        tap(k);
        press(VK_MENU, true);
        press(VK_CONTROL, true);
    }

    fn focus(h: HWND) {
        for _ in 0..60 {
            if unsafe { GetForegroundWindow() } == h { break; }
            tap(VK_MENU);
            unsafe { let _ = SetForegroundWindow(h); }
            sleep(Duration::from_millis(50));
        }
        sleep(Duration::from_millis(200));
    }

    /// 标题里带 KoyunWebTest 的浏览器窗口。
    fn browser() -> HWND {
        unsafe extern "system" fn each(h: HWND, out: LPARAM) -> windows::core::BOOL {
            let mut b = [0u16; 256];
            let n = unsafe { GetWindowTextW(h, &mut b) } as usize;
            if unsafe { IsWindowVisible(h) }.as_bool() && String::from_utf16_lossy(&b[..n]).contains("KoyunWebTest") {
                unsafe { *(out.0 as *mut HWND) = h };
                return false.into();
            }
            true.into()
        }
        let mut h = HWND::default();
        unsafe { let _ = EnumWindows(Some(each), LPARAM(&mut h as *mut _ as isize)); }
        assert!(!h.is_invalid(), "没有浏览器窗口");
        h
    }

    pub fn act(what: &str) {
        if let Some(k) = what.strip_prefix("web-") {
            let h = browser();
            match k {
                "focused" => println!("{}", unsafe { GetForegroundWindow() } == h),
                "focus" => focus(h),
                "input" => { focus(h); chord(VK_SPACE) }
                _ if k.starts_with("type ") => { focus(h); type_keys(&k[5..]) }
                _ => panic!("未知动作"),
            }
            return;
        }
        if let Some(k) = what.strip_prefix("key-set ") {
            let (origin, key) = k.split_once(' ').unwrap();
            return cred::set("e2e", origin, key).unwrap();
        }
        if what == "float" {
            return float();
        }
        if let Some(p) = what.strip_prefix("click-float ") {
            return click_float(p);
        }
        if what == "reload" {
            // 设置窗口存好以后就是这样通知输入法服务的。
            let h = unsafe { FindWindowW(w!("KoyunTranslateFloat"), PCWSTR::null()) }.expect("输入法服务没在运行");
            return println!("{}", unsafe { SendMessageW(h, WM_APP + 3, None, None) }.0);
        }
        if what == "popup" {
            // 旧的翻译弹窗出来了没有。
            unsafe extern "system" fn each(h: HWND, out: LPARAM) -> windows::core::BOOL {
                let mut b = [0u16; 64];
                let n = unsafe { GetWindowTextW(h, &mut b) } as usize;
                if unsafe { IsWindowVisible(h) }.as_bool() && String::from_utf16_lossy(&b[..n]) == "Koyun 翻译" { unsafe { *(out.0 as *mut bool) = true } }
                true.into()
            }
            let mut seen = false;
            unsafe { let _ = EnumWindows(Some(each), LPARAM(&mut seen as *mut _ as isize)); }
            return println!("{seen}");
        }
        if what == "hotkey" {
            // 不管前台是谁，直接按开关翻译的快捷键。
            return chord(VK_SPACE);
        }
        // `b:` 开头的动作给第二个窗口。
        let (second, what) = what.strip_prefix("b:").map_or((false, what), |w| (true, w));
        let find = |t| unsafe { FindWindowW(None, t) }.ok();
        let top = if second { find(w!("KoyunSelfTest-ime-b")) } else { None }.or_else(|| find(w!("KoyunSelfTest-ime"))).or_else(|| find(w!("KoyunSelfTest-ime-dark"))).or_else(|| find(w!("KoyunSelfTest-edit"))).expect("没有目标窗口");
        let win = std::mem::ManuallyDrop::new(Win { child: Command::new("cmd").args(["/c", "exit"]).spawn().unwrap(), top, edit: unsafe { GetDlgItem(Some(top), 7) }.unwrap() });
        match what {
            _ if what.starts_with("type ") => { focus(win.top); type_keys(&what[5..]) }
            // 不先抢前台：人已经在这个窗口里了。
            _ if what.starts_with("keys ") => type_keys(&what[5..]),
            "focus" => focus(win.top),
            "click-1" | "click-2" => unsafe {
                let mut r = RECT::default();
                GetWindowRect(GetDlgItem(Some(win.top), if what == "click-1" { 7 } else { 8 }).unwrap(), &mut r).unwrap();
                click(r.left + 200, r.bottom - 20);
            },
            "read-2" => println!("{}", Win { child: Command::new("cmd").args(["/c", "exit"]).spawn().unwrap(), top: win.top, edit: unsafe { GetDlgItem(Some(win.top), 8) }.unwrap() }.text().replace("\r\n", "\n")),
            _ if what.starts_with("move ") => unsafe {
                let at: Vec<i32> = what[5..].split(' ').map(|n| n.parse().unwrap()).collect();
                let _ = SetWindowPos(win.top, None, at[0], at[1], 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            },
            "minimize" => unsafe { let _ = ShowWindow(win.top, SW_MINIMIZE); },
            "restore" => { unsafe { let _ = ShowWindow(win.top, SW_RESTORE); } focus(win.top) }
            "read" => println!("{}", win.text().replace("\r\n", "\n")),
            "focused" => println!("{}", unsafe { GetForegroundWindow() } == win.top),
            "hotkey-input" => { focus(win.top); chord(VK_SPACE) }
            _ => panic!("未知动作"),
        }
    }

    struct Win { child: Child, top: HWND, edit: HWND }
    impl Win {
        fn text(&self) -> String {
            unsafe {
                let n = SendMessageW(self.edit, WM_GETTEXTLENGTH, None, None).0 as usize;
                let mut b = vec![0u16; n + 1];
                let n = SendMessageW(self.edit, WM_GETTEXT, Some(WPARAM(b.len())), Some(LPARAM(b.as_mut_ptr() as isize))).0 as usize;
                String::from_utf16_lossy(&b[..n])
            }
        }
    }
    impl Drop for Win { fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); } }

    fn press(vk: VIRTUAL_KEY, up: bool) {
        let i = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } } };
        unsafe { SendInput(&[i], size_of::<INPUT>() as i32); }
    }
    fn tap(vk: VIRTUAL_KEY) { press(vk, false); press(vk, true); }

    pub fn run() -> i32 {
        let mut failed = 0;
        let mut check = |ok: bool, what: &str, got: String| {
            println!("{} {what}{}", if ok { "ok  " } else { "FAIL" }, if ok { String::new() } else { format!("  => {got}") });
            failed += i32::from(!ok);
        };
        let id = format!("selftest-{}", std::process::id());
        cred::set(&id, "https://a.com", "secret-值").unwrap();
        check(cred::get(&id, "https://a.com").as_deref() == Some("secret-值"), "凭据读写", format!("{:?}", cred::get(&id, "https://a.com")));
        check(cred::get(&id, "https://b.com").is_none(), "换了服务地址读不到旧 Key", String::new());
        cred::delete(&id).unwrap();
        check(cred::get(&id, "https://a.com").is_none() && cred::delete(&id).is_ok(), "凭据删除", String::new());

        println!("{}", if failed == 0 { "ALL OK".into() } else { format!("{failed} FAILED") });
        failed
    }
}
