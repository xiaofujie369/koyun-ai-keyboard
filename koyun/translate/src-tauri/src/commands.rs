use crate::{os, App};
use koyun_core::{
    provider::{origin, Endpoint, Error},
    run,
    settings::{Route, Settings, Term, LANGUAGES, TONES},
    store::HistoryItem,
    translate,
};
use serde::Serialize;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use tokio_util::sync::CancellationToken;

type Res<T> = Result<T, String>;

#[derive(Serialize)]
pub struct Boot {
    settings: Settings,
    keys: Vec<String>,
    languages: Vec<(String, String)>,
    tones: Vec<(String, String)>,
    hotkey_ok: bool,
    /// ready、not_default、missing 或 unknown。
    ime: &'static str,
    version: &'static str,
}

fn keys(s: &Settings) -> Vec<String> {
    s.providers.iter().filter(|p| os::key_get(&p.id, &origin(&p.base_url)).is_some()).map(|p| p.id.clone()).collect()
}

#[tauri::command(async)]
pub fn bootstrap(st: State<App>) -> Boot {
    let settings = st.settings.lock().unwrap().clone();
    Boot {
        keys: keys(&settings),
        settings,
        languages: LANGUAGES.iter().map(|l| (l.0.into(), l.2.into())).collect(),
        tones: TONES.iter().map(|t| (t.0.into(), t.1.into())).collect(),
        hotkey_ok: os::reload(),
        ime: os::ime_state(),
        version: env!("CARGO_PKG_VERSION"),
    }
}

#[tauri::command(async)]
pub fn close_settings(w: WebviewWindow) -> Res<()> {
    w.destroy().map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn save_settings(st: State<App>, mut settings: Settings) -> Res<()> {
    settings.validate()?;
    let old = st.settings.lock().unwrap().clone();
    st.store.save_settings(&settings).map_err(|e| format!("保存失败：{e}"))?;
    st.closing.store(false, Ordering::Relaxed);
    *st.settings.lock().unwrap() = settings.clone();
    for p in old.providers.iter().filter(|p| settings.provider(&p.id).is_none()) {
        os::key_delete(&p.id)?;
    }
    os::reload();
    Ok(())
}

#[tauri::command(async)]
pub fn set_key(st: State<App>, provider: String, key: String) -> Res<()> {
    let base = st.settings.lock().unwrap().provider(&provider).ok_or("请先保存服务地址")?.base_url.clone();
    let key = key.trim_matches(|c: char| c.is_whitespace() || "\"'“”`，,;；".contains(c));
    let key = key.strip_prefix("Bearer ").unwrap_or(key).trim();
    if key.contains("://") {
        return Err("这看起来是网址，请填到上面的服务地址里".into());
    }
    if key.is_empty() || key.chars().any(|c| c.is_control() || c.is_whitespace() || !c.is_ascii()) {
        return Err("API Key 为空或含有空格、中文等无效字符".into());
    }
    os::key_set(&provider, &origin(&base), key)?;
    Ok(())
}

#[tauri::command(async)]
pub fn delete_key(provider: String) -> Res<()> {
    os::key_delete(&provider)?;
    Ok(())
}

fn endpoint(s: &Settings, r: &Route) -> Result<Endpoint, Error> {
    run::endpoint(s, r, &os::key_get)
}

#[tauri::command]
pub async fn list_models(st: State<'_, App>, provider: String) -> Res<Vec<String>> {
    let s = st.settings.lock().unwrap().clone();
    let ep = endpoint(&s, &Route { provider, model: "-".into() }).map_err(|e| e.to_string())?;
    st.api.models(&ep).await.map_err(|e| e.to_string())
}

/// 真实发送一次极短的翻译，返回耗时和译文。
#[tauri::command]
pub async fn test_model(st: State<'_, App>, provider: String, model: String) -> Res<String> {
    let s = st.settings.lock().unwrap().clone();
    let ep = endpoint(&s, &Route { provider, model }).map_err(|e| e.to_string())?;
    let p = translate::build("你好，很高兴认识你。", "en", "natural", "", &[]);
    let t = std::time::Instant::now();
    let out = st.api.chat(&ep, &p.messages, &CancellationToken::new(), |_| {}).await.map_err(|e| e.to_string())?;
    Ok(format!("{:.1} 秒：{}", t.elapsed().as_secs_f32(), translate::clean(&out, "你好").chars().take(80).collect::<String>()))
}

#[tauri::command(async)]
pub fn history(st: State<App>) -> Res<Vec<HistoryItem>> {
    Ok(st.store.history())
}

/// 输入法自己的打字设置，整份交给界面；存的时候只交改动的几项。
#[tauri::command(async)]
pub fn typing_load() -> Res<serde_json::Value> {
    os::typing_load().map(|mut v| v["preferences"].take())
}

#[tauri::command(async)]
pub fn typing_save(patch: serde_json::Value) -> Res<()> {
    os::typing_save(&patch)
}

#[tauri::command(async)]
pub fn default_ime() -> Res<&'static str> {
    if os::default_ime() { Ok(os::ime_state()) } else { Err("Windows 没有接受。请到 Windows 设置 → 时间和语言 → 输入 → 高级键盘设置里选 Koyun 输入法".into()) }
}

fn edit_history(st: &App, f: impl FnOnce(&mut Vec<HistoryItem>)) -> Res<()> {
    let mut all = st.store.history();
    f(&mut all);
    st.store.save_history(&all).map_err(|e| format!("保存失败：{e}"))
}

#[tauri::command(async)]
pub fn history_favorite(st: State<App>, id: u64, favorite: bool) -> Res<()> {
    edit_history(&st, |a| a.iter_mut().filter(|i| i.id == id).for_each(|i| i.favorite = favorite))
}

#[tauri::command(async)]
pub fn history_delete(st: State<App>, id: u64) -> Res<()> {
    edit_history(&st, |a| a.retain(|i| i.id != id))
}

#[tauri::command(async)]
pub fn history_clear(st: State<App>) -> Res<()> {
    edit_history(&st, |a| a.retain(|i| i.favorite))
}

fn save_as(app: &AppHandle, name: &str, body: &[u8]) -> Res<bool> {
    let Some(p) = app.dialog().file().set_file_name(name).add_filter("CSV", &["csv"]).blocking_save_file() else { return Ok(false) };
    let p = p.into_path().map_err(|e| e.to_string())?;
    std::fs::write(p, body).map_err(|e| format!("写入失败：{e}"))?;
    Ok(true)
}

#[tauri::command(async)]
pub fn history_export(app: AppHandle, st: State<App>) -> Res<bool> {
    let rows = st.store.history().into_iter().map(|i| vec![i.time.to_string(), i.app, i.target_lang, i.source, i.translation]).collect::<Vec<_>>();
    save_as(&app, "koyun-history.csv", &koyun_core::store::to_csv(&["time_ms", "app", "language", "source", "translation"], &rows))
}

#[tauri::command(async)]
pub fn glossary_export(app: AppHandle, st: State<App>) -> Res<bool> {
    let rows = st.settings.lock().unwrap().glossary.iter().map(|t| vec![t.source.clone(), t.target.clone()]).collect::<Vec<_>>();
    save_as(&app, "koyun-glossary.csv", &koyun_core::store::to_csv(&["source", "target"], &rows))
}

#[tauri::command(async)]
pub fn glossary_import(app: AppHandle) -> Res<Vec<Term>> {
    let Some(p) = app.dialog().file().add_filter("CSV", &["csv", "txt"]).blocking_pick_file() else { return Ok(vec![]) };
    let bytes = std::fs::read(p.into_path().map_err(|e| e.to_string())?).map_err(|e| format!("读取失败：{e}"))?;
    let rows = koyun_core::store::from_csv(&bytes)?;
    let terms: Vec<Term> = rows.into_iter().filter(|r| !(r[0] == "source" && r.get(1).is_some_and(|t| t == "target"))).filter(|r| !r[0].trim().is_empty()).map(|r| Term { source: r[0].trim().into(), target: r.get(1).map_or(String::new(), |t| t.trim().into()) }).collect();
    if terms.is_empty() { Err("文件里没有词条".into()) } else { Ok(terms) }
}

#[tauri::command(async)]
pub fn clear_all_data(st: State<App>) -> Res<()> {
    for p in st.settings.lock().unwrap().providers.iter() {
        os::key_delete(&p.id)?;
    }
    st.store.clear_all().map_err(|e| format!("清除失败：{e}"))?;
    *st.settings.lock().unwrap() = Settings::default();
    os::reload();
    Ok(())
}
