#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod commands;
mod os;
mod panel;
mod voice;

use koyun_core::{provider::Api, settings::Settings, store::Store};
use koyun_platform::Target;
use std::{collections::HashMap, sync::Mutex};
use tauri::{menu::{CheckMenuItem, Menu, MenuItem}, tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent}, Emitter, Manager, WindowEvent};
use tokio_util::sync::CancellationToken;

pub struct App {
    pub store: Store,
    pub settings: Mutex<Settings>,
    pub api: Api,
    /// 最近一次按快捷键时的目标窗口。
    pub target: Mutex<Option<Target>>,
    pub jobs: Mutex<HashMap<String, CancellationToken>>,
    pub recording: Mutex<Option<voice::Recording>>,
    /// 识别模型目录，与输入法共用。
    pub models: std::path::PathBuf,
    pub model_cancel: Mutex<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub hotkey_errors: Mutex<Vec<String>>,
}

/// 托盘里的“暂停翻译快捷键”，设置页改动时同步勾选。
pub struct PauseItem(pub CheckMenuItem<tauri::Wry>);

fn main() {
    if tauri::webview_version().is_err() {
        os::message("Koyun 翻译面板需要 Microsoft Edge WebView2 运行时。\n\n请在浏览器打开 https://go.microsoft.com/fwlink/p/?LinkId=2124703 安装后重试。输入法本身不受影响。");
        return;
    }
    let background = std::env::args().any(|a| a == "--background");
    tauri::Builder::default()
        // 必须最先注册：第二个实例只负责叫醒第一个。
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if args.iter().any(|a| a == "--settings") {
                panel::open_settings(app);
            } else if !args.iter().any(|a| a == "--background") {
                panel::open_input(app, false);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(move |app| {
            let store = Store::open(app.path().config_dir()?.join("Koyun").join("Translate"))?;
            let settings = store.load_settings();
            let first_run = settings.providers.is_empty();
            app.manage(App {
                store,
                settings: Mutex::new(settings),
                api: Api::default(),
                target: Mutex::default(),
                jobs: Mutex::default(),
                recording: Mutex::default(),
                models: app.path().config_dir()?.join("com.koyun.keyboard.shell").join("voice-models"),
                model_cancel: Mutex::default(),
                hotkey_errors: Mutex::default(),
            });
            // 模型占几百 MB 内存，五分钟不用就释放。
            std::thread::spawn(|| loop {
                std::thread::sleep(std::time::Duration::from_secs(60));
                koyun_speech::release_idle(300);
            });
            let h = app.handle();
            panel::create(h, "input", 460.0, 236.0)?;
            panel::create(h, "reverse", 460.0, 236.0)?;
            let pause = CheckMenuItem::with_id(h, "pause", "暂停翻译快捷键", true, false, None::<&str>)?;
            app.manage(PauseItem(pause.clone()));

            let menu = Menu::new(h)?;
            for (id, label) in [("input", "翻译输入"), ("clip", "翻译剪贴板文字")] {
                menu.append(&MenuItem::with_id(h, id, label, true, None::<&str>)?)?;
            }
            menu.append(&pause)?;
            for (id, label) in [("settings", "设置…"), ("quit", "退出")] {
                menu.append(&MenuItem::with_id(h, id, label, true, None::<&str>)?)?;
            }
            TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().cloned().ok_or("缺少图标")?)
                .tooltip("Koyun 翻译")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, e| match e.id().as_ref() {
                    "input" => panel::open_input(app, false),
                    "clip" => panel::open_reverse_clipboard(app),
                    "pause" => panel::toggle_pause(app),
                    "settings" => panel::open_settings(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, e| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                        panel::open_input(tray.app_handle(), false);
                    }
                })
                .build(app)?;
            panel::register_hotkeys(h);
            if !background {
                if first_run || std::env::args().any(|a| a == "--settings") { panel::open_settings(h) } else { panel::open_input(h, false) }
            }
            Ok(())
        })
        .on_window_event(|w, e| {
            if let WindowEvent::CloseRequested { api, .. } = e {
                if w.label() != "settings" {
                    api.prevent_close();
                    let _ = w.hide();
                } else if !commands::CLOSING.swap(true, std::sync::atomic::Ordering::Relaxed) {
                    // 先让界面把没保存的修改存下来。
                    api.prevent_close();
                    let _ = w.emit_to("settings", "closing", ());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::bootstrap,
            commands::save_settings,
            commands::close_settings,
            commands::set_key,
            commands::delete_key,
            commands::list_models,
            commands::test_model,
            commands::translate,
            commands::cancel,
            commands::insert,
            commands::copy,
            commands::voice_start,
            commands::voice_stop,
            commands::voice_cancel,
            commands::voice_models,
            commands::voice_model_install,
            commands::voice_model_cancel,
            commands::voice_model_remove,
            commands::history,
            commands::history_favorite,
            commands::history_delete,
            commands::history_clear,
            commands::history_export,
            commands::glossary_export,
            commands::glossary_import,
            commands::clear_all_data,
            commands::hide,
            commands::resize,
            commands::open_settings,
        ])
        .build(tauri::generate_context!())
        .expect("启动失败")
        .run(|_, e| {
            // 关掉设置窗口不等于退出。
            if let tauri::RunEvent::ExitRequested { api, code: None, .. } = e {
                api.prevent_exit();
            }
        });
}
