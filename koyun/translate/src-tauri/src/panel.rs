use crate::{os, App};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

#[derive(Clone, Serialize)]
struct Open {
    app: String,
    voice: bool,
    password: bool,
    elevated: bool,
    disabled: bool,
    target_lang: String,
    tone: String,
}

#[derive(Clone, Serialize)]
struct OpenReverse {
    text: String,
    /// 用户亲手选中的才直接翻译；剪贴板里可能是密码，先给用户看。
    auto: bool,
    /// 用户在应用规则里停用了这个程序。
    disabled: Option<String>,
    lang: String,
}

pub fn create(app: &AppHandle, label: &str, w: f64, h: f64) -> tauri::Result<WebviewWindow> {
    WebviewWindowBuilder::new(app, label, WebviewUrl::App(format!("index.html?view={label}").into()))
        .title("Koyun 翻译")
        .inner_size(w, h)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .visible(false)
        .build()
}

pub fn show(w: &WebviewWindow) {
    let _ = w.show();
    let _ = w.set_focus();
}

/// 放在光标下方；放不下就放上方，始终在同一块屏幕里。
fn place(w: &WebviewWindow, anchor: Option<(i32, i32, i32, i32)>, saved: Option<(i32, i32)>) {
    let Ok(size) = w.outer_size() else { return };
    let (sw, sh) = (size.width as i32, size.height as i32);
    let monitors = w.available_monitors().unwrap_or_default();
    let area = |x: i32, y: i32| monitors.iter().map(|m| *m.work_area()).find(|a| x >= a.position.x && x < a.position.x + a.size.width as i32 && y >= a.position.y && y < a.position.y + a.size.height as i32);
    let pos = if let Some((x, y)) = saved.filter(|p| area(p.0 + 40, p.1 + 20).is_some()) {
        (x, y)
    } else if let Some((l, t, r, b)) = anchor {
        let caret = b - t < 120 && r - l < 60;
        let (x, y) = if caret { (l - 24, b + 10) } else { ((l + r - sw) / 2, b - sh - 90) };
        let Some(a) = area((l + r) / 2, (t + b) / 2).or_else(|| area(l, t)) else { let _ = w.center(); return };
        let (left, top) = (a.position.x, a.position.y);
        let (right, bottom) = (left + a.size.width as i32, top + a.size.height as i32);
        // 翻译后面板会变高，预留一些。
        let y = if caret && y + sh + 120 > bottom { t - sh - 10 } else { y };
        (x.clamp(left + 8, (right - sw - 8).max(left + 8)), y.clamp(top + 8, (bottom - sh - 8).max(top + 8)))
    } else {
        let _ = w.center();
        return;
    };
    let _ = w.set_position(PhysicalPosition::new(pos.0, pos.1));
}

/// 会等对方程序回答，不能放在界面线程。
fn background(app: &AppHandle, f: impl FnOnce(&AppHandle) + Send + 'static) {
    let app = app.clone();
    std::thread::spawn(move || f(&app));
}

pub fn open_input(app: &AppHandle, voice: bool) {
    let Some(w) = app.get_webview_window("input") else { return };
    if !voice && w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false) {
        let _ = w.hide();
        return;
    }
    background(app, move |app| {
        let st = app.state::<App>();
        // 前台是我们自己时沿用上一个目标；在桌面或任务栏时清掉，免得填给上一个聊天对象。
        let now = os::capture();
        if now.is_some() || !os::foreground_is_ours() {
            *st.target.lock().unwrap() = now;
        }
        let t = st.target.lock().unwrap().clone();
        let s = st.settings.lock().unwrap().clone();
        let e = s.for_app(t.as_ref().map_or("", |t| &t.exe));
        if !w.is_visible().unwrap_or(false) {
            place(&w, t.as_ref().and_then(os::anchor), s.panel_position);
        }
        let _ = w.emit_to("input", "open", Open { app: t.as_ref().map_or(String::new(), |t| t.exe.clone()), voice, password: t.as_ref().is_some_and(|t| t.password), elevated: t.as_ref().is_some_and(|t| t.elevated), disabled: e.disabled, target_lang: e.target_lang, tone: e.tone });
        show(&w);
    });
}

pub fn open_reverse(app: &AppHandle) {
    background(app, |app| {
        let t = os::capture();
        // 选区必须在我们拿走焦点之前读。没有选中文字时用剪贴板。
        // 密码框和用户停用的程序里，既不读选区也不读剪贴板。
        let off = t.as_ref().is_some_and(|t| app.state::<App>().settings.lock().unwrap().for_app(&t.exe).disabled);
        let blocked = off || t.as_ref().is_some_and(|t| t.password);
        let selected = t.as_ref().filter(|_| !blocked).and_then(os::read_selection);
        let auto = selected.is_some();
        let text = selected.or_else(|| if blocked { None } else { os::read_text() });
        show_reverse(app, text.unwrap_or_default(), auto, off.then(|| t.as_ref().map_or(String::new(), |t| t.exe.clone())), t.as_ref().and_then(os::anchor));
    });
}

pub fn open_reverse_clipboard(app: &AppHandle) {
    background(app, |app| show_reverse(app, os::read_text().unwrap_or_default(), true, None, None));
}

fn show_reverse(app: &AppHandle, text: String, auto: bool, disabled: Option<String>, anchor: Option<(i32, i32, i32, i32)>) {
    let Some(w) = app.get_webview_window("reverse") else { return };
    if !w.is_visible().unwrap_or(false) {
        place(&w, anchor, None);
    }
    let lang = app.state::<App>().settings.lock().unwrap().reverse_lang.clone();
    let _ = w.emit_to("reverse", "open", OpenReverse { text, auto, disabled, lang });
    show(&w);
}

pub fn open_settings(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("settings") {
        let _ = w.unminimize();
        show(&w);
        return;
    }
    crate::commands::CLOSING.store(false, std::sync::atomic::Ordering::Relaxed);
    // WebView2 不能在事件回调里同步建窗口，否则会死锁。
    background(app, |app| {
        let r = WebviewWindowBuilder::new(app, "settings", WebviewUrl::App("index.html?view=settings".into())).title("Koyun 翻译 · 设置").inner_size(860.0, 640.0).min_inner_size(700.0, 480.0).center().build();
        if let Ok(w) = r {
            show(&w);
        }
    });
}

pub fn toggle_pause(app: &AppHandle) {
    let st = app.state::<App>();
    {
        let mut s = st.settings.lock().unwrap();
        s.paused = !s.paused;
        let _ = st.store.save_settings(&s);
    }
    register_hotkeys(app);
    let _ = app.emit("settings", ());
}

/// 逐个注册，被占用的记下来给设置页显示，不影响其余的。
pub fn register_hotkeys(app: &AppHandle) {
    let st = app.state::<App>();
    let (keys, paused) = {
        let s = st.settings.lock().unwrap();
        (s.hotkeys.clone(), s.paused)
    };
    if let Some(item) = app.try_state::<crate::PauseItem>() {
        let _ = item.0.set_checked(paused);
    }
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    if paused {
        st.hotkey_errors.lock().unwrap().clear();
        return;
    }
    let mut errors = vec![];
    for (name, combo, action) in [("打字翻译开关", keys.input, 0u8), ("反向翻译", keys.reverse, 1), ("语音输入", keys.voice, 2)] {
        if combo.is_empty() {
            continue;
        }
        let Ok(shortcut) = combo.parse::<Shortcut>() else {
            errors.push(format!("{name}：看不懂 {combo}"));
            continue;
        };
        let r = gs.on_shortcut(shortcut, move |app, _, e| {
            if e.state() == ShortcutState::Pressed {
                match action {
                    0 => background(app, |app| {
                        // 正用着 Koyun 输入法就开关它的打字翻译；别的输入法或输入法没装时才弹窗口。
                        if !os::toggle_ime() {
                            open_input(app, false);
                        }
                    }),
                    1 => open_reverse(app),
                    _ => open_input(app, true),
                }
            }
        });
        if r.is_err() {
            errors.push(format!("{name}：{combo} 已被其他程序占用，请换一组"));
        }
    }
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_tooltip(Some(if errors.is_empty() { "Koyun 翻译" } else { "Koyun 翻译：有快捷键被占用，请到设置里更换" }));
    }
    *st.hotkey_errors.lock().unwrap() = errors;
}
