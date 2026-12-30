//! API Key 存进 Windows 凭据管理器，由系统按用户加密。内容是 `来源\nKey`，服务地址换了来源就读不出来。
use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::ERROR_NOT_FOUND;
use windows::Win32::Security::Credentials::*;

fn name(id: &str) -> HSTRING {
    HSTRING::from(format!("KoyunTranslate/provider/{id}"))
}

pub fn set(id: &str, origin: &str, key: &str) -> Result<(), String> {
    let target = name(id);
    let mut blob = format!("{origin}\n{key}").into_bytes();
    if blob.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
        return Err("API Key 太长".into());
    }
    let cred = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(target.as_ptr() as *mut _),
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    let r = unsafe { CredWriteW(&cred, 0) }.map_err(|e| format!("保存 API Key 失败：{}", e.message()));
    blob.fill(0);
    r
}

pub fn get(id: &str, origin: &str) -> Option<String> {
    unsafe {
        let mut p = std::ptr::null_mut();
        CredReadW(&name(id), CRED_TYPE_GENERIC, None, &mut p).ok()?;
        let c = &*p;
        let text = if c.CredentialBlob.is_null() { String::new() } else { String::from_utf8_lossy(std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize)).into_owned() };
        CredFree(p as *const _);
        let (o, k) = text.split_once('\n')?;
        (o == origin && !k.is_empty()).then(|| k.to_owned())
    }
}

pub fn delete(id: &str) -> Result<(), String> {
    match unsafe { CredDeleteW(&name(id), CRED_TYPE_GENERIC, None) } {
        Err(e) if e.code() != ERROR_NOT_FOUND.to_hresult() => Err(format!("删除 API Key 失败：{}", e.message())),
        _ => Ok(()),
    }
}
