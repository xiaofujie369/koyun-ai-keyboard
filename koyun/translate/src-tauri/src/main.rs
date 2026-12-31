//! Koyun 输入法的设置窗口。只在打开时运行，关掉就退出；打字和翻译都在输入法里。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod commands;
mod os;

use koyun_core::{provider::Api, settings::Settings, store::Store};
use std::sync::{atomic::{AtomicBool, Ordering}, Mutex};
use tauri::{Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

pub struct App {
    pub store: Store,
    pub settings: Mutex<Settings>,
    pub api: Api,
    /// 正在等界面保存。第二次点关闭就不再等，直接关。
    pub closing: AtomicBool,
}

fn main() {
    if std::env::args().any(|a| a == "--repair-input-method") {
        let ok = (0..3).any(|n| {
            std::thread::sleep(std::time::Duration::from_millis(250 * n));
            os::add_ime() && os::ime_state() != "missing"
        });
        std::process::exit(i32::from(!ok));
    }
    if tauri::webview_version().is_err() {
        os::message("设置窗口需要 Microsoft Edge WebView2 运行时。\n\n请在浏览器打开 https://go.microsoft.com/fwlink/p/?LinkId=2124703 安装后重试。打字不受影响。");
        return;
    }
    tauri::Builder::default()
        // 必须最先注册：第二个实例只负责叫醒第一个。
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(w) = app.get_webview_window("settings") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let store = Store::open(app.path().config_dir()?.join("Koyun").join("Translate"))?;
            let settings = Mutex::new(store.load_settings());
            app.manage(App { store, settings, api: Api::default(), closing: AtomicBool::new(false) });
            let w = WebviewWindowBuilder::new(app, "settings", WebviewUrl::App("index.html".into())).title("Koyun 输入法设置").inner_size(860.0, 640.0).min_inner_size(700.0, 480.0).center().build()?;
            let _ = w.set_focus();
            Ok(())
        })
        .on_window_event(|w, e| {
            if let WindowEvent::CloseRequested { api, .. } = e {
                if !w.state::<App>().closing.swap(true, Ordering::Relaxed) {
                    // 先让界面把没保存的修改存下来。
                    api.prevent_close();
                    let _ = w.emit("closing", ());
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
            commands::typing_load,
            commands::typing_save,
            commands::default_ime,
            commands::history,
            commands::history_favorite,
            commands::history_delete,
            commands::history_clear,
            commands::history_export,
            commands::glossary_export,
            commands::glossary_import,
            commands::clear_all_data,
        ])
        .run(tauri::generate_context!())
        .expect("启动失败");
}
