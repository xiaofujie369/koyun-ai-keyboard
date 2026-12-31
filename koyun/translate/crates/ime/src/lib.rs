//! `koyun_translate.dll`：输入法的 Server 用它翻译浮窗里的句子。设置、API Key 和翻译面板是同一份。
use koyun_core::{provider::{Api, Error}, run, settings::{Settings, LANGUAGES}, store::{HistoryItem, Store}, translate::Kind};
use std::{ffi::c_void, panic::{catch_unwind, AssertUnwindSafe}, path::PathBuf, slice, sync::{atomic::{AtomicI32, Ordering}, OnceLock}, time::{Duration, SystemTime, UNIX_EPOCH}};
use tokio_util::sync::CancellationToken;

/// 返回值。
pub const DONE: i32 = 0;
pub const FAILED: i32 = 1;
/// 还没填服务、模型或 API Key：要去设置里填。
pub const NEEDS_SETUP: i32 = 2;
pub const CANCELLED: i32 = 3;
/// 用户在应用规则里停用了这个程序。
pub const APP_DISABLED: i32 = 4;

/// 回调里文字的种类。
pub const PARTIAL: i32 = 0;
pub const RESULT: i32 = 1;
pub const MESSAGE: i32 = 2;
/// 目标语言的中文名，翻译开始前给一次。
pub const LANGUAGE: i32 = 3;

/// 文字是 UTF-16，不以零结尾，只在回调期间有效。在调用 `koyun_translate` 的线程上回调。
pub type Sink = unsafe extern "C" fn(context: *mut c_void, kind: i32, text: *const u16, length: usize);

fn store() -> Option<Store> {
    let dir = std::env::var_os("KOYUN_TRANSLATE_DIR").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Koyun").join("Translate")))?;
    Store::open(dir).ok()
}

#[cfg(windows)]
fn key(id: &str, origin: &str) -> Option<String> {
    koyun_platform::cred::get(id, origin)
}
#[cfg(not(windows))]
fn key(_: &str, _: &str) -> Option<String> {
    std::env::var("KOYUN_KEY").ok()
}

/// 连接留着复用，第二句起省掉握手。
fn shared() -> Option<&'static (tokio::runtime::Runtime, Api)> {
    static SHARED: OnceLock<Option<(tokio::runtime::Runtime, Api)>> = OnceLock::new();
    SHARED.get_or_init(|| Some((tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().ok()?, Api::default()))).as_ref()
}

fn translate(settings: &Settings, exe: &str, text: &str, cancel: &AtomicI32, emit: &dyn Fn(i32, &str)) -> i32 {
    let rule = settings.for_app(exe);
    if rule.disabled {
        emit(MESSAGE, &format!("你在应用规则里停用了 {exe}"));
        return APP_DISABLED;
    }
    emit(LANGUAGE, LANGUAGES.iter().find(|l| l.0 == rule.target_lang).map_or("", |l| l.2));
    let Some((rt, api)) = shared() else {
        emit(MESSAGE, "翻译组件启动失败，请重启电脑再试");
        return FAILED;
    };
    let token = CancellationToken::new();
    let job = run::Job { kind: Kind::Translate, text, target_lang: &rule.target_lang, tone: &rule.tone, premium: false };
    let result = rt.block_on(async {
        let work = run::run(api, settings, &key, job, &token, |t| emit(PARTIAL, &t));
        tokio::pin!(work);
        loop {
            tokio::select! {
                r = &mut work => break r,
                _ = tokio::time::sleep(Duration::from_millis(30)) => if cancel.load(Ordering::Relaxed) != 0 { token.cancel() },
            }
        }
    });
    match result {
        Ok(t) => {
            // 聊天框里换行可能就是发送，译文并成一行。
            emit(RESULT, &t.text.split_whitespace().collect::<Vec<_>>().join(" "));
            DONE
        }
        Err(Error::Cancelled) => CANCELLED,
        Err(e) => {
            emit(MESSAGE, &e.to_string());
            if matches!(e, Error::NotConfigured | Error::NoKey) { NEEDS_SETUP } else { FAILED }
        }
    }
}

unsafe fn utf16(p: *const u16, n: usize) -> String {
    if p.is_null() || n == 0 { String::new() } else { String::from_utf16_lossy(slice::from_raw_parts(p, n)) }
}

/// 阻塞到译完、出错或 `cancel` 变成非零。
///
/// # Safety
/// 指针要么为空且长度为 0，要么指向相应长度的 UTF-16；`cancel` 在返回前有效。
#[no_mangle]
pub unsafe extern "C" fn koyun_translate(exe: *const u16, exe_len: usize, text: *const u16, text_len: usize, cancel: *const AtomicI32, sink: Sink, context: *mut c_void) -> i32 {
    if cancel.is_null() {
        return FAILED;
    }
    let (exe, text) = (utf16(exe, exe_len), utf16(text, text_len));
    let emit = |kind: i32, t: &str| {
        let w: Vec<u16> = t.encode_utf16().collect();
        sink(context, kind, w.as_ptr(), w.len());
    };
    catch_unwind(AssertUnwindSafe(|| {
        let Some(store) = store() else {
            emit(MESSAGE, "打不开设置文件夹");
            return FAILED;
        };
        translate(&store.load_settings(), &exe, text.trim(), &*cancel, &emit)
    }))
    .unwrap_or_else(|_| {
        emit(MESSAGE, "翻译组件出错，请重试");
        FAILED
    })
}

/// 译文填进应用之后调用；用户没打开历史时什么也不记。
///
/// # Safety
/// 同 [`koyun_translate`]。
#[no_mangle]
pub unsafe extern "C" fn koyun_remember(exe: *const u16, exe_len: usize, source: *const u16, source_len: usize, translation: *const u16, translation_len: usize) {
    let (app, source, translation) = (utf16(exe, exe_len), utf16(source, source_len), utf16(translation, translation_len));
    let _ = catch_unwind(|| {
        let Some(store) = store() else { return };
        let s = store.load_settings();
        if s.history_enabled {
            let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
            let target_lang = s.for_app(&app).target_lang;
            let _ = store.add_history(HistoryItem { id: 0, time, source, translation, target_lang, app, favorite: false });
        }
    });
}
