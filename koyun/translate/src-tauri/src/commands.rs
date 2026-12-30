use crate::{os, panel, voice, App};
use koyun_core::{
    provider::{origin, Endpoint, Error},
    settings::{InsertMode, Route, Settings, Term, VoiceEngine, LANGUAGES, TONES},
    store::HistoryItem,
    translate::{self, Kind, Message},
};
use koyun_platform::Outcome;
use serde::{Deserialize, Serialize};
use std::{sync::atomic::{AtomicBool, Ordering}, time::{SystemTime, UNIX_EPOCH}};
use tauri::{ipc::Channel, AppHandle, Emitter, LogicalSize, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use tokio_util::sync::CancellationToken;

type Res<T> = Result<T, String>;

#[derive(Serialize)]
pub struct Boot {
    settings: Settings,
    keys: Vec<String>,
    languages: Vec<(String, String)>,
    tones: Vec<(String, String)>,
    hotkey_errors: Vec<String>,
    version: &'static str,
}

/// 只允许设置窗口改动配置和密钥。
fn only_settings(w: &WebviewWindow) -> Res<()> {
    if w.label() == "settings" { Ok(()) } else { Err("不允许的操作".into()) }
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
        hotkey_errors: st.hotkey_errors.lock().unwrap().clone(),
        version: env!("CARGO_PKG_VERSION"),
    }
}

/// 设置窗口正在等界面保存。第二次点关闭就不再等，直接关。
pub static CLOSING: AtomicBool = AtomicBool::new(false);

#[tauri::command(async)]
pub fn close_settings(w: WebviewWindow) -> Res<()> {
    only_settings(&w)?;
    w.destroy().map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn save_settings(app: AppHandle, w: WebviewWindow, st: State<App>, mut settings: Settings) -> Res<()> {
    only_settings(&w)?;
    settings.validate()?;
    let old = st.settings.lock().unwrap().clone();
    settings.panel_position = old.panel_position.filter(|_| settings.panel_position.is_some());
    st.store.save_settings(&settings).map_err(|e| format!("保存失败：{e}"))?;
    CLOSING.store(false, Ordering::Relaxed);
    let rebind = old.hotkeys != settings.hotkeys || old.paused != settings.paused;
    *st.settings.lock().unwrap() = settings.clone();
    for p in old.providers.iter().filter(|p| settings.provider(&p.id).is_none()) {
        os::key_delete(&p.id)?;
    }
    if rebind {
        panel::register_hotkeys(&app);
    }
    let _ = app.emit("settings", ());
    Ok(())
}

#[tauri::command(async)]
pub fn set_key(app: AppHandle, w: WebviewWindow, st: State<App>, provider: String, key: String) -> Res<()> {
    only_settings(&w)?;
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
    let _ = app.emit("settings", ());
    Ok(())
}

#[tauri::command(async)]
pub fn delete_key(app: AppHandle, w: WebviewWindow, provider: String) -> Res<()> {
    only_settings(&w)?;
    os::key_delete(&provider)?;
    let _ = app.emit("settings", ());
    Ok(())
}

fn endpoint(s: &Settings, r: &Route) -> Result<Endpoint, Error> {
    if !r.is_set() {
        return Err(Error::NotConfigured);
    }
    let p = s.provider(&r.provider).ok_or(Error::NotConfigured)?;
    let key = os::key_get(&p.id, &origin(&p.base_url)).ok_or(Error::NoKey)?;
    Ok(Endpoint::new(p, key, &r.model))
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
    let p = translate::build(Kind::Translate, "你好，很高兴认识你。", "en", "natural", "", &[]);
    let t = std::time::Instant::now();
    let out = st.api.chat(&ep, &p.messages, &CancellationToken::new(), |_| {}).await.map_err(|e| e.to_string())?;
    Ok(format!("{:.1} 秒：{}", t.elapsed().as_secs_f32(), translate::clean(&out, "你好").chars().take(80).collect::<String>()))
}

#[derive(Deserialize)]
pub struct Request {
    id: String,
    kind: Kind,
    text: String,
    target_lang: String,
    tone: String,
    #[serde(default)]
    premium: bool,
}

#[derive(Clone, Serialize)]
pub struct Translation {
    text: String,
    model: String,
    /// 没能保住的专有名词、网址等。
    missing: Vec<String>,
}

struct Job<'a>(&'a App, String);
impl<'a> Job<'a> {
    fn start(app: &'a App, id: &str) -> (Self, CancellationToken) {
        let token = CancellationToken::new();
        if let Some(old) = app.jobs.lock().unwrap().insert(id.to_owned(), token.clone()) {
            old.cancel();
        }
        (Self(app, id.to_owned()), token)
    }
}
impl Drop for Job<'_> {
    fn drop(&mut self) {
        self.0.jobs.lock().unwrap().remove(&self.1);
    }
}

#[tauri::command]
pub async fn translate(st: State<'_, App>, req: Request, on_text: Channel<String>) -> Res<Translation> {
    let text = req.text.trim();
    if text.is_empty() {
        return Err("没有要翻译的文字".into());
    }
    if text.chars().count() > translate::MAX_INPUT_CHARS {
        return Err(format!("一次最多翻译 {} 字", translate::MAX_INPUT_CHARS));
    }
    let s = st.settings.lock().unwrap().clone();
    let r = &s.routes;
    let route = match req.kind {
        Kind::Polish if r.writing.is_set() => &r.writing,
        _ if req.premium && r.premium.is_set() => &r.premium,
        _ => &r.translate,
    };
    let mut ep = endpoint(&s, route).map_err(|e| e.to_string())?;
    let mut p = translate::build(req.kind, text, &req.target_lang, &req.tone, &s.custom_prompt, &s.glossary);
    let (_job, cancel) = Job::start(&st, &req.id);
    let mut result = None;
    for round in 0..2 {
        let shown = std::sync::atomic::AtomicBool::new(false);
        let mut emit = |full: &str| {
            let t = translate::strip_think(full);
            if !t.is_empty() {
                shown.store(true, std::sync::atomic::Ordering::Relaxed);
                let _ = on_text.send(p.protected.restore(t).0);
            }
        };
        let mut out = st.api.chat(&ep, &p.messages, &cancel, &mut emit).await;
        if matches!(out, Err(ref e) if *e != Error::Cancelled) && !shown.load(std::sync::atomic::Ordering::Relaxed) && route != &r.fallback {
            if let Ok(f) = endpoint(&s, &r.fallback) {
                ep = f;
                out = st.api.chat(&ep, &p.messages, &cancel, &mut emit).await;
            }
        }
        let out = out.map_err(|e| e.to_string())?;
        let cleaned = translate::clean(&out, text);
        if cleaned.is_empty() {
            return Err(Error::Empty.to_string());
        }
        let (t, missing) = p.protected.restore(&cleaned);
        let ok = missing.is_empty();
        result = Some(Translation { text: t, model: ep.model.clone(), missing });
        if ok || round == 1 {
            break;
        }
        // 丢了占位符：指出来再译一次，仍然丢失就提示用户。
        p.messages.push(Message { role: "assistant", content: cleaned });
        p.messages.push(Message { role: "user", content: "Some ⟦…⟧ tokens are missing. Output the full result again with every token in place, and nothing else.".into() });
    }
    result.ok_or_else(|| Error::Empty.to_string())
}

#[tauri::command]
pub fn cancel(st: State<App>, id: String) {
    if let Some(t) = st.jobs.lock().unwrap().get(&id) {
        t.cancel();
    }
}

#[derive(Serialize)]
pub struct Inserted {
    confirmed: bool,
}

/// 用户确认后把译文填回原窗口。不发送消息。
#[tauri::command(async)]
pub fn insert(app: AppHandle, w: WebviewWindow, st: State<App>, source: String, text: String, target_lang: String, moved: bool, original: bool) -> Res<Inserted> {
    if w.label() != "input" {
        return Err("不允许的操作".into());
    }
    if text.trim().is_empty() {
        return Err("没有要填入的文字".into());
    }
    let t = st.target.lock().unwrap().clone().ok_or(koyun_platform::InsertError::NoTarget.to_string())?;
    let (rule, history) = {
        let s = st.settings.lock().unwrap();
        (s.for_app(&t.exe), s.history_enabled)
    };
    if rule.disabled {
        return Err(format!("你在应用规则里停用了 {}", t.exe));
    }
    if moved {
        remember_position(&w, &st);
    }
    let hide = w.clone();
    let r = os::insert(&t, &text, rule.insert_mode == InsertMode::Type, move || {
        let _ = hide.hide();
    });
    match r {
        Ok(Outcome::Confirmed) => {
            // 直接填原文不算翻译，不进历史。
            if history && !original {
                let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
                let _ = st.store.add_history(HistoryItem { id: 0, time, source, translation: text, target_lang, app: t.exe, favorite: false });
                let _ = app.emit("history", ());
            }
            Ok(Inserted { confirmed: true })
        }
        other => {
            // 没成功就带着译文回来，不让用户白译。
            panel::show(&w);
            other.map(|_| Inserted { confirmed: false }).map_err(|e| e.to_string())
        }
    }
}

/// 用户拖动过面板才记位置。
fn remember_position(w: &WebviewWindow, st: &App) {
    if let Ok(p) = w.outer_position() {
        let mut s = st.settings.lock().unwrap();
        s.panel_position = Some((p.x, p.y));
        let _ = st.store.save_settings(&s);
    }
}

#[tauri::command(async)]
pub fn copy(text: String) -> Res<()> {
    os::copy_text(&text)
}

#[tauri::command(async)]
pub fn hide(w: WebviewWindow, st: State<App>, moved: bool) {
    if w.label() == "input" {
        if moved {
            remember_position(&w, &st);
        }
        *st.recording.lock().unwrap() = None;
    }
    let _ = w.hide();
}

#[tauri::command]
pub fn resize(w: WebviewWindow, height: f64) {
    if w.label() != "settings" {
        let _ = w.set_size(LogicalSize::new(460.0, height.clamp(120.0, 720.0)));
    }
}

#[tauri::command]
pub fn open_settings(app: AppHandle) {
    panel::open_settings(&app);
}

fn voice_model(s: &Settings) -> &str {
    if s.voice_model.is_empty() { koyun_speech::default_model() } else { &s.voice_model }
}

/// 返回 false 表示要先下载识别模型。
#[tauri::command(async)]
pub fn voice_start(w: WebviewWindow, st: State<App>) -> Res<bool> {
    let s = st.settings.lock().unwrap().clone();
    // 先确认能识别再打开麦克风。
    let model = match s.voice_engine {
        VoiceEngine::Online => {
            endpoint(&s, &s.routes.asr).map_err(|e| match e {
                Error::NotConfigured => "还没有设置在线语音识别，请到“设置 → 语音”选择，或改用本机识别".into(),
                e => e.to_string(),
            })?;
            None
        }
        VoiceEngine::Local => {
            if !koyun_speech::available() {
                return Err("缺少本机识别组件，请重新安装 Koyun AI Keyboard".into());
            }
            let Some(dir) = koyun_speech::installed(&st.models, voice_model(&s)) else { return Ok(false) };
            Some(voice::LocalModel { dir, hotwords: s.glossary.iter().take(200).map(|t| t.source.clone()).collect() })
        }
    };
    let mut slot = st.recording.lock().unwrap();
    *slot = None;
    let (a, b, c) = (w.clone(), w.clone(), w.clone());
    *slot = Some(voice::Recording::start(
        model,
        move |l| { let _ = a.emit_to("input", "level", l); },
        move || { let _ = b.emit_to("input", "voice-full", ()); },
        move |t| { let _ = c.emit_to("input", "voice-partial", t); },
    )?);
    Ok(true)
}

#[tauri::command]
pub async fn voice_stop(st: State<'_, App>, id: String) -> Res<String> {
    let rec = st.recording.lock().unwrap().take().ok_or("没有在录音")?;
    let finished = rec.finish()?;
    let (_job, cancel) = Job::start(&st, &id);
    let text = match finished {
        voice::Finished::Text(mut local) => tokio::select! {
            r = local.text() => r?,
            _ = cancel.cancelled() => return Err(Error::Cancelled.to_string()),
        },
        voice::Finished::Wav(wav) => {
            let s = st.settings.lock().unwrap().clone();
            let ep = endpoint(&s, &s.routes.asr).map_err(|e| e.to_string())?;
            match st.api.transcribe(&ep, wav, &cancel).await {
                Err(Error::Empty) => String::new(),
                r => r.map_err(|e| e.to_string())?,
            }
        }
    };
    if text.is_empty() { Err("没有听出内容，请再说一次".into()) } else { Ok(text) }
}

#[derive(Serialize)]
pub struct VoiceModels {
    available: bool,
    selected: String,
    models: Vec<koyun_speech::LocalModelStatus>,
}

#[tauri::command(async)]
pub fn voice_models(st: State<App>) -> VoiceModels {
    let selected = voice_model(&st.settings.lock().unwrap()).to_owned();
    VoiceModels { available: koyun_speech::available(), selected, models: koyun_speech::models(&st.models) }
}

/// 下载只在用户点了之后开始。`files` 为真时改从用户选的文件安装。
#[tauri::command(async)]
pub fn voice_model_install(app: AppHandle, st: State<App>, id: String, files: bool, on_progress: Channel<koyun_speech::InstallProgress>) -> Res<bool> {
    let picked = if files {
        let Some(f) = app.dialog().file().add_filter("识别模型", &["bz2", "onnx"]).blocking_pick_files() else { return Ok(false) };
        f.into_iter().filter_map(|f| f.into_path().ok()).collect()
    } else {
        vec![]
    };
    let cancel = {
        let mut slot = st.model_cancel.lock().unwrap();
        *slot = Default::default();
        slot.clone()
    };
    let mut last = (String::new(), u64::MAX);
    let mut progress = |p: koyun_speech::InstallProgress| {
        let now = (p.stage.to_owned(), p.downloaded * 100 / p.total.max(1));
        if now != last {
            let _ = on_progress.send(p);
            last = now;
        }
    };
    if files { koyun_speech::import(&st.models, &id, &picked, &mut progress, &cancel) } else { koyun_speech::install(&st.models, &id, &mut progress, &cancel) }?;
    let _ = app.emit("models", ());
    Ok(true)
}

#[tauri::command]
pub fn voice_model_cancel(st: State<App>) {
    st.model_cancel.lock().unwrap().store(true, std::sync::atomic::Ordering::Relaxed);
}

#[tauri::command(async)]
pub fn voice_model_remove(app: AppHandle, w: WebviewWindow, st: State<App>, id: String) -> Res<()> {
    only_settings(&w)?;
    koyun_speech::release_idle(0);
    koyun_speech::remove(&st.models, &id)?;
    let _ = app.emit("models", ());
    Ok(())
}

#[tauri::command(async)]
pub fn voice_cancel(st: State<App>) {
    *st.recording.lock().unwrap() = None;
}

#[tauri::command(async)]
pub fn history(w: WebviewWindow, st: State<App>) -> Res<Vec<HistoryItem>> {
    only_settings(&w)?;
    Ok(st.store.history())
}

fn edit_history(st: &App, f: impl FnOnce(&mut Vec<HistoryItem>)) -> Res<()> {
    let mut all = st.store.history();
    f(&mut all);
    st.store.save_history(&all).map_err(|e| format!("保存失败：{e}"))
}

#[tauri::command(async)]
pub fn history_favorite(w: WebviewWindow, st: State<App>, id: u64, favorite: bool) -> Res<()> {
    only_settings(&w)?;
    edit_history(&st, |a| a.iter_mut().filter(|i| i.id == id).for_each(|i| i.favorite = favorite))
}

#[tauri::command(async)]
pub fn history_delete(w: WebviewWindow, st: State<App>, id: u64) -> Res<()> {
    only_settings(&w)?;
    edit_history(&st, |a| a.retain(|i| i.id != id))
}

#[tauri::command(async)]
pub fn history_clear(w: WebviewWindow, st: State<App>) -> Res<()> {
    only_settings(&w)?;
    edit_history(&st, |a| a.retain(|i| i.favorite))
}

fn save_as(app: &AppHandle, name: &str, body: &[u8]) -> Res<bool> {
    let Some(p) = app.dialog().file().set_file_name(name).add_filter("CSV", &["csv"]).blocking_save_file() else { return Ok(false) };
    let p = p.into_path().map_err(|e| e.to_string())?;
    std::fs::write(p, body).map_err(|e| format!("写入失败：{e}"))?;
    Ok(true)
}

#[tauri::command(async)]
pub fn history_export(app: AppHandle, w: WebviewWindow, st: State<App>) -> Res<bool> {
    only_settings(&w)?;
    let rows = st.store.history().into_iter().map(|i| vec![i.time.to_string(), i.app, i.target_lang, i.source, i.translation]).collect::<Vec<_>>();
    save_as(&app, "koyun-history.csv", &koyun_core::store::to_csv(&["time_ms", "app", "language", "source", "translation"], &rows))
}

#[tauri::command(async)]
pub fn glossary_export(app: AppHandle, w: WebviewWindow, st: State<App>) -> Res<bool> {
    only_settings(&w)?;
    let rows = st.settings.lock().unwrap().glossary.iter().map(|t| vec![t.source.clone(), t.target.clone()]).collect::<Vec<_>>();
    save_as(&app, "koyun-glossary.csv", &koyun_core::store::to_csv(&["source", "target"], &rows))
}

#[tauri::command(async)]
pub fn glossary_import(app: AppHandle, w: WebviewWindow) -> Res<Vec<Term>> {
    only_settings(&w)?;
    let Some(p) = app.dialog().file().add_filter("CSV", &["csv", "txt"]).blocking_pick_file() else { return Ok(vec![]) };
    let bytes = std::fs::read(p.into_path().map_err(|e| e.to_string())?).map_err(|e| format!("读取失败：{e}"))?;
    let rows = koyun_core::store::from_csv(&bytes)?;
    let terms: Vec<Term> = rows.into_iter().filter(|r| !(r[0] == "source" && r.get(1).is_some_and(|t| t == "target"))).filter(|r| !r[0].trim().is_empty()).map(|r| Term { source: r[0].trim().into(), target: r.get(1).map_or(String::new(), |t| t.trim().into()) }).collect();
    if terms.is_empty() { Err("文件里没有词条".into()) } else { Ok(terms) }
}

#[tauri::command(async)]
pub fn clear_all_data(app: AppHandle, w: WebviewWindow, st: State<App>) -> Res<()> {
    only_settings(&w)?;
    for p in st.settings.lock().unwrap().providers.iter() {
        os::key_delete(&p.id)?;
    }
    st.store.clear_all().map_err(|e| format!("清除失败：{e}"))?;
    *st.settings.lock().unwrap() = Settings::default();
    panel::register_hotkeys(&app);
    let _ = app.emit("settings", ());
    Ok(())
}
