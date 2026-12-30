//! 本机语音识别：录音不离开这台电脑。识别代码、模型清单和模型目录都与输入法共用。
use msime_client_providers::voice::local_models::{self, LocalModelError};
pub use msime_client_providers::voice::local_models::{InstallProgress, LocalModelStatus};
use std::{
    ffi::{c_char, c_int, c_uint, c_void, CStr, CString},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

type TextCallback = extern "C" fn(*mut c_void, *const c_char);
extern "C" {
    fn koyun_asr_available() -> c_int;
    fn koyun_asr_open(dir: *const c_char, hotwords: *const c_char, partial: TextCallback, error: TextCallback, ctx: *mut c_void) -> *mut c_void;
    fn koyun_asr_accept(s: *mut c_void, samples: *const f32, count: usize, error: TextCallback, ctx: *mut c_void) -> c_int;
    fn koyun_asr_finish(s: *mut c_void, text: TextCallback, error: TextCallback, ctx: *mut c_void) -> c_int;
    fn koyun_asr_free(s: *mut c_void);
    fn koyun_asr_release_idle(seconds: c_uint);
}

struct Context<'a> {
    partial: Box<dyn FnMut(&str) + 'a>,
    text: String,
    error: String,
}

fn text_of(p: *const c_char) -> String {
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}
extern "C" fn partial_text(ctx: *mut c_void, text: *const c_char) {
    let ctx = unsafe { &mut *ctx.cast::<Context>() };
    (ctx.partial)(&text_of(text));
}
extern "C" fn on_text(ctx: *mut c_void, text: *const c_char) {
    unsafe { &mut *ctx.cast::<Context>() }.text = text_of(text);
}
extern "C" fn on_error(ctx: *mut c_void, text: *const c_char) {
    unsafe { &mut *ctx.cast::<Context>() }.error = text_of(text);
}

/// 一次听写。必须在同一个线程里创建、送入和结束。
pub struct Session<'a> {
    raw: *mut c_void,
    // C++ 一侧保存着它的地址，所以放在堆上且只通过裸指针访问。
    ctx: *mut Context<'a>,
}

impl<'a> Session<'a> {
    /// 载入模型，首次约需一两秒。`on_partial` 收到的是到目前为止的整段文字。
    pub fn open(model_dir: &Path, hotwords: &[String], on_partial: impl FnMut(&str) + 'a) -> Result<Self, String> {
        let dir = CString::new(model_dir.to_string_lossy().as_bytes()).map_err(|_| "模型目录无效")?;
        let words = CString::new(hotwords.join("\n").replace('\0', "")).unwrap_or_default();
        let ctx = Box::into_raw(Box::new(Context { partial: Box::new(on_partial), text: String::new(), error: String::new() }));
        let raw = unsafe { koyun_asr_open(dir.as_ptr(), words.as_ptr(), partial_text, on_error, ctx.cast()) };
        let s = Self { raw, ctx };
        if raw.is_null() { Err(s.error()) } else { Ok(s) }
    }

    fn error(&self) -> String {
        format!("本机语音识别出错：{}", unsafe { &(*self.ctx).error })
    }

    /// 16 kHz 单声道。
    pub fn accept(&mut self, samples: &[f32]) -> Result<(), String> {
        let ok = unsafe { koyun_asr_accept(self.raw, samples.as_ptr(), samples.len(), on_error, self.ctx.cast()) };
        if ok == 1 { Ok(()) } else { Err(self.error()) }
    }

    pub fn finish(self) -> Result<String, String> {
        let ok = unsafe { koyun_asr_finish(self.raw, on_text, on_error, self.ctx.cast()) };
        if ok == 1 { Ok(unsafe { &(*self.ctx).text }.trim().to_owned()) } else { Err(self.error()) }
    }
}
impl Drop for Session<'_> {
    fn drop(&mut self) {
        unsafe {
            if !self.raw.is_null() {
                koyun_asr_free(self.raw);
            }
            drop(Box::from_raw(self.ctx));
        }
    }
}

/// 随安装包附带的识别运行库是否能载入。
pub fn available() -> bool {
    unsafe { koyun_asr_available() == 1 }
}

/// 模型占几百 MB 内存，闲置后释放。
pub fn release_idle(seconds: u32) {
    unsafe { koyun_asr_release_idle(seconds) }
}

pub fn models(root: &Path) -> Vec<LocalModelStatus> {
    local_models::list(root)
}
pub fn default_model() -> &'static str {
    local_models::default_model_id()
}
/// 已安装时返回模型目录。
pub fn installed(root: &Path, id: &str) -> Option<PathBuf> {
    local_models::installed_manifest(root, id).map(|_| root.join(id))
}
pub fn install(root: &Path, id: &str, progress: &mut dyn FnMut(InstallProgress), cancel: &AtomicBool) -> Result<(), String> {
    std::fs::create_dir_all(root).map_err(|e| format!("建不了模型目录：{e}"))?;
    local_models::install(root, id, "", progress, cancel).map(drop).map_err(explain)
}
pub fn import(root: &Path, id: &str, files: &[PathBuf], progress: &mut dyn FnMut(InstallProgress), cancel: &AtomicBool) -> Result<(), String> {
    std::fs::create_dir_all(root).map_err(|e| format!("建不了模型目录：{e}"))?;
    local_models::import(root, id, files, progress, cancel).map(drop).map_err(explain)
}
pub fn remove(root: &Path, id: &str) -> Result<(), String> {
    local_models::remove(root, id).map_err(explain)
}

fn explain(e: LocalModelError) -> String {
    use LocalModelError::*;
    match e {
        Cancelled => "已取消".into(),
        InstallRunning => "输入法或另一个窗口正在下载模型，请等它完成".into(),
        Network(_) | HttpStatus(_) => "连不上 GitHub，模型没有下完。已下载的部分会保留，可以重试，或用浏览器下载后点“从文件安装”".into(),
        SizeMismatch(f) | ChecksumMismatch(f) | FormatMismatch(f) => format!("文件 {f} 不完整或被改过，请重新下载"),
        MissingImportFile(f) => format!("还缺文件 {f}，请一起选中"),
        UnreadableImportFile(f) => format!("读不了文件：{f}"),
        Io(e) => format!("读写模型文件失败：{e}"),
        e => format!("模型安装失败：{e}"),
    }
}
