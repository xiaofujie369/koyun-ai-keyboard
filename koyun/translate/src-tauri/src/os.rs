//! 和 Windows、输入法服务打交道的部分；在 Linux 上只为能编译和检查。
use serde_json::Value;

#[cfg(windows)]
mod imp {
    use super::Value;
    pub use koyun_platform::cred::{delete as key_delete, get as key_get, set as key_set};
    use std::{ffi::{c_char, CStr}, path::PathBuf};
    use windows::{core::{s, w, GUID, HSTRING, PCSTR, PCWSTR}, Win32::{Foundation::*, System::{LibraryLoader::*, Registry::*}, UI::WindowsAndMessaging::*}};

    /// shared/contracts/editions.json 里 koyun 版本的文本服务和语言配置。
    const CLSID: GUID = GUID::from_u128(0x83E8945E_9AC1_5783_A762_999755F96AC3);
    const PROFILE: GUID = GUID::from_u128(0x27FA6526_217F_5FA0_9589_6A4449031C6F);
    const TIP: PCWSTR = w!("0804:{83E8945E-9AC1-5783-A762-999755F96AC3}{27FA6526-217F-5FA0-9589-6A4449031C6F}");

    pub fn message(text: &str) {
        unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Koyun 输入法"), MB_OK | MB_ICONINFORMATION) };
    }

    /// 告诉输入法服务设置变了（platforms/windows/src/koyun/TranslateFloat.cpp 的 kReload）。返回快捷键是否可用；服务没在运行时下次启动会自己读。
    pub fn reload() -> bool {
        unsafe {
            let Ok(h) = FindWindowW(w!("KoyunTranslateFloat"), PCWSTR::null()) else { return true };
            let mut answer = 0usize;
            SendMessageTimeoutW(h, WM_APP + 3, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1500, Some(&mut answer)).0 == 0 || answer != 2
        }
    }

    unsafe fn input_dll(name: PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
        GetProcAddress(LoadLibraryExW(w!("input.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?, name)
    }

    #[repr(C)]
    #[derive(Clone)]
    struct Layout { kind: u32, lang: u16, clsid: GUID, profile: GUID, category: GUID, substitute: u32, flags: u32, id: [u16; 260] }

    /// "ready"、"not_default"、"missing"；系统答不上来时是 "unknown"。
    pub fn ime_state() -> &'static str {
        type Enum = unsafe extern "system" fn(PCWSTR, PCWSTR, PCWSTR, *mut Layout, u32) -> u32;
        unsafe {
            let Some(f) = input_dll(s!("EnumEnabledLayoutOrTip")) else { return "unknown" };
            let f: Enum = std::mem::transmute(f);
            let none = PCWSTR::null();
            let n = f(none, none, none, std::ptr::null_mut(), 0);
            let mut all = vec![std::mem::zeroed::<Layout>(); n as usize];
            let n = f(none, none, none, all.as_mut_ptr(), n).min(n) as usize;
            if n == 0 { return "unknown" }
            // 只装了这一个输入法时，系统不标默认，但用的就是它。
            let only = all[..n].iter().filter(|l| l.flags & 2 == 0).count() == 1;
            match all[..n].iter().find(|l| l.clsid == CLSID && l.profile == PROFILE) {
                Some(l) if l.flags & 2 != 0 => "missing",
                Some(l) if l.flags & 1 != 0 || only => "ready",
                Some(_) => "not_default",
                None => "missing",
            }
        }
    }

    type Set = unsafe extern "system" fn(PCWSTR, u32) -> i32;
    /// 加进当前用户的键盘列表。安装器用原用户身份带 `--repair-input-method` 调用。
    pub fn add_ime() -> bool {
        unsafe { input_dll(s!("InstallLayoutOrTip")).is_some_and(|f| std::mem::transmute::<_, Set>(f)(TIP, 0) != 0) }
    }
    pub fn default_ime() -> bool {
        add_ime() && unsafe { input_dll(s!("SetDefaultLayoutOrTip")).is_some_and(|f| std::mem::transmute::<_, Set>(f)(TIP, 0) != 0) }
    }

    fn data_dir() -> Option<String> {
        let mut b = [0u16; 1024];
        let mut n = size_of_val(&b) as u32;
        unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, w!("Software\\Koyun\\KoyunKeyboard"), w!("DataDir"), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr().cast()), Some(&mut n)) }.ok().ok()?;
        Some(String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)]))
    }

    /// 打字设置由输入法自己的库读写：它负责校验、加锁和版本号，正在运行的输入法会马上跟上。
    fn host(function: PCSTR, request: &[u8]) -> Result<Value, String> {
        type Call = unsafe extern "C" fn(*const u8, usize) -> *mut c_char;
        let lost = || "找不到输入法组件，请重新安装 Koyun 输入法".to_string();
        unsafe {
            let dll: PathBuf = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("msime_host_api_koyun.dll");
            let m = LoadLibraryExW(&HSTRING::from(dll.as_path()), None, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|_| lost())?;
            let call: Call = std::mem::transmute(GetProcAddress(m, function).ok_or_else(lost)?);
            let free: unsafe extern "C" fn(*mut c_char) = std::mem::transmute(GetProcAddress(m, s!("msime_client_string_free")).ok_or_else(lost)?);
            let p = call(request.as_ptr(), request.len());
            if p.is_null() { return Err(lost()) }
            let text = CStr::from_ptr(p).to_string_lossy().into_owned();
            free(p);
            let mut v: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
            if v["ok"] == true { Ok(v["value"].take()) } else { Err(v["error"].as_str().unwrap_or("输入法没有接受这个设置").to_owned()) }
        }
    }
    pub fn typing_load() -> Result<Value, String> {
        host(s!("msime_client_load_preferences"), data_dir().ok_or("还没有安装 Koyun 输入法")?.as_bytes())
    }
    pub fn typing_save(patch: &Value) -> Result<(), String> {
        let dir = data_dir().ok_or("还没有安装 Koyun 输入法")?;
        // 托盘菜单可能同时在改：版本对不上就重读一次再写。
        let mut last = String::new();
        for _ in 0..3 {
            let revision = typing_load()?["revision"].clone();
            match host(s!("msime_client_preferences_patch"), serde_json::json!({ "preferences_directory": dir, "expected_revision": revision, "patch": patch }).to_string().as_bytes()) {
                Ok(_) => return Ok(()),
                Err(e) if e == "conflict" => last = "设置刚被别处改过，请再试一次".into(),
                Err(e) => return Err(e),
            }
        }
        Err(last)
    }
}

#[cfg(not(windows))]
mod imp {
    use super::Value;
    const NO: &str = "只支持 Windows";
    pub fn message(t: &str) { eprintln!("{t}") }
    pub fn reload() -> bool { true }
    pub fn ime_state() -> &'static str { "unknown" }
    pub fn add_ime() -> bool { false }
    pub fn default_ime() -> bool { false }
    pub fn key_delete(_: &str) -> Result<(), String> { Err(NO.into()) }
    pub fn key_get(_: &str, _: &str) -> Option<String> { None }
    pub fn key_set(_: &str, _: &str, _: &str) -> Result<(), String> { Err(NO.into()) }
    pub fn typing_load() -> Result<Value, String> { Err(NO.into()) }
    pub fn typing_save(_: &Value) -> Result<(), String> { Err(NO.into()) }
}
pub use imp::*;
