//! 平台层的薄封装，让其余代码在 Linux 上也能编译和检查。
use koyun_platform::{InsertError, Outcome, Target};

#[cfg(windows)]
mod imp {
    use super::*;
    pub use koyun_platform::{capture, foreground_is_ours, caret_or_window_rect as anchor, clipboard::{copy_text, read_text}, cred::{delete as key_delete, get as key_get, set as key_set}, insert, read_selection};
    pub fn message(text: &str) {
        use windows::{core::{w, HSTRING}, Win32::UI::WindowsAndMessaging::*};
        unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Koyun 翻译"), MB_OK | MB_ICONINFORMATION) };
    }
    const _: fn(&Target, &str, bool, fn()) -> Result<Outcome, InsertError> = |t, s, b, f| insert(t, s, b, f);
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    const NO: &str = "只支持 Windows";
    pub fn capture() -> Option<Target> { None }
    pub fn foreground_is_ours() -> bool { false }
    pub fn anchor(_: &Target) -> Option<(i32, i32, i32, i32)> { None }
    pub fn copy_text(_: &str) -> Result<(), String> { Err(NO.into()) }
    pub fn read_text() -> Option<String> { None }
    pub fn key_delete(_: &str) -> Result<(), String> { Err(NO.into()) }
    pub fn key_get(_: &str, _: &str) -> Option<String> { None }
    pub fn key_set(_: &str, _: &str, _: &str) -> Result<(), String> { Err(NO.into()) }
    pub fn insert(_: &Target, _: &str, _: bool, _: impl FnOnce()) -> Result<Outcome, InsertError> { Err(InsertError::NoTarget) }
    pub fn read_selection(_: &Target) -> Option<String> { None }
    pub fn message(t: &str) { eprintln!("{t}") }
}
pub use imp::*;
