//! 从 C 接口走一遍：真实的 HTTP 连接，设置从文件读。
#![cfg(not(windows))]
use koyun_translate::*;
use std::{ffi::c_void, io::{Read, Write}, net::TcpListener, sync::{atomic::{AtomicI32, Ordering}, Arc}, time::{Duration, Instant}};

unsafe extern "C" fn collect(c: *mut c_void, kind: i32, p: *const u16, n: usize) {
    (*(c as *mut Vec<(i32, String)>)).push((kind, String::from_utf16_lossy(std::slice::from_raw_parts(p, n))));
}
fn call(exe: &str, text: &str, cancel: &AtomicI32) -> (i32, Vec<(i32, String)>) {
    let (e, t): (Vec<u16>, Vec<u16>) = (exe.encode_utf16().collect(), text.encode_utf16().collect());
    let mut out: Vec<(i32, String)> = vec![];
    let r = unsafe { koyun_translate(e.as_ptr(), e.len(), t.as_ptr(), t.len(), cancel, collect, &mut out as *mut _ as *mut c_void) };
    (r, out)
}

#[test]
fn translates_cancels_and_explains() {
    let dir = std::env::temp_dir().join(format!("koyun-ime-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("KOYUN_TRANSLATE_DIR", &dir);
    std::env::set_var("KOYUN_KEY", "k-123456");
    let go = AtomicI32::new(0);

    let (r, out) = call("WeChat.exe", "你好", &go);
    assert_eq!(r, NEEDS_SETUP);
    assert!(out.iter().any(|m| m.0 == MESSAGE && m.1.contains("还没有配置")), "{out:?}");

    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let settings = serde_json::json!({
        "providers": [{"id": "p", "name": "p", "base_url": format!("http://{}/v1", l.local_addr().unwrap())}],
        "routes": {"translate": {"provider": "p", "model": "m"}},
        "history_enabled": true,
        "app_rules": [{"exe": "Discord.exe", "target_lang": "ja"}, {"exe": "KeePass.exe", "disabled": true}],
    });
    std::fs::write(dir.join("settings.json"), settings.to_string()).unwrap();
    std::thread::spawn(move || {
        for (i, s) in l.incoming().enumerate() {
            let mut s = s.unwrap();
            let mut buf = [0; 65536];
            let _ = s.read(&mut buf);
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"Hello\"}}]}\n\n");
            let _ = s.flush();
            if i == 1 {
                std::thread::sleep(Duration::from_secs(20));
            }
            let _ = s.write_all(b"data: {\"choices\":[{\"delta\":{\"content\":\"\\nthere\"}}]}\n\ndata: [DONE]\n\n");
        }
    });
    let (r, out) = call("discord.exe", "你好", &go);
    assert_eq!(r, DONE, "{out:?}");
    assert_eq!(out[0], (LANGUAGE, "日语".into()));
    assert!(out.contains(&(PARTIAL, "Hello".into())));
    assert_eq!(out.last().unwrap(), &(RESULT, "Hello there".into()));

    // 又打了字：正在传的这一句马上停下。
    let stop = Arc::new(AtomicI32::new(0));
    let later = stop.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        later.store(1, Ordering::Relaxed);
    });
    let t = Instant::now();
    assert_eq!(call("", "你好", &stop).0, CANCELLED);
    assert!(t.elapsed() < Duration::from_secs(2));

    assert_eq!(call("KeePass.exe", "你好", &go).0, APP_DISABLED);

    let w = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
    let (e, a, b) = (w("WeChat.exe"), w("你好"), w("Hello"));
    unsafe { koyun_remember(e.as_ptr(), e.len(), a.as_ptr(), a.len(), b.as_ptr(), b.len()) };
    assert!(std::fs::read_to_string(dir.join("history.json")).unwrap().contains("Hello"));
    let _ = std::fs::remove_dir_all(&dir);
}
