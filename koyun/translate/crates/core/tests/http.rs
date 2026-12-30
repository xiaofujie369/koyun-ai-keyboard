//! 用真实的 TCP 连接和 HTTP 报文测客户端，服务端按脚本回应。
use koyun_core::{provider::*, translate::Message};
use std::{sync::{Arc, Mutex}, time::Duration};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpListener};
use tokio_util::sync::CancellationToken;

type Log = Arc<Mutex<Vec<String>>>;

/// 每个连接按顺序用掉一个脚本；脚本里 (延迟毫秒, 字节) 依次写出后断开。
async fn server(scripts: Vec<Vec<(u64, Vec<u8>)>>) -> (Endpoint, Log) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let log: Log = Default::default();
    let out = log.clone();
    tokio::spawn(async move {
        for script in scripts {
            let (mut s, _) = l.accept().await.unwrap();
            let mut req = vec![];
            let mut buf = [0; 65536];
            loop {
                let n = s.read(&mut buf).await.unwrap();
                req.extend_from_slice(&buf[..n]);
                let t = String::from_utf8_lossy(&req).into_owned();
                if let Some(h) = t.find("\r\n\r\n") {
                    let len = t.to_lowercase().lines().find_map(|l| l.strip_prefix("content-length: ").and_then(|v| v.trim().parse::<usize>().ok())).unwrap_or(0);
                    if req.len() >= h + 4 + len || n == 0 {
                        break;
                    }
                }
            }
            out.lock().unwrap().push(String::from_utf8_lossy(&req).into_owned());
            for (d, b) in script {
                tokio::time::sleep(Duration::from_millis(d)).await;
                if s.write_all(&b).await.is_err() {
                    break;
                }
                let _ = s.flush().await;
            }
        }
    });
    (Endpoint { base_url: format!("http://127.0.0.1:{port}/v1"), key: "k-123456".into(), model: "m".into(), temperature: Some(0.2), max_tokens: None, timeout: Duration::from_millis(800) }, log)
}
fn head(status: &str, kind: &str) -> Vec<u8> {
    format!("HTTP/1.1 {status}\r\ncontent-type: {kind}\r\nconnection: close\r\n\r\n").into_bytes()
}
fn plain(status: &str, body: &str) -> Vec<(u64, Vec<u8>)> {
    vec![(0, [head(status, "application/json"), body.as_bytes().to_vec()].concat())]
}
fn delta(t: &str) -> Vec<u8> {
    format!("data: {}\n\n", serde_json::json!({"choices":[{"delta":{"content":t}}]})).into_bytes()
}
fn sse(parts: Vec<(u64, Vec<u8>)>) -> Vec<(u64, Vec<u8>)> {
    [vec![(0, head("200 OK", "text/event-stream"))], parts].concat()
}
fn done() -> (u64, Vec<u8>) {
    (0, b"data: [DONE]\n\n".to_vec())
}
fn api() -> Api {
    Api::with_backoff([Duration::from_millis(10); 2])
}
fn msg() -> Vec<Message> {
    vec![Message { role: "user", content: "你好".into() }]
}
async fn chat(ep: &Endpoint) -> (Result<String, Error>, Vec<String>) {
    let mut seen = vec![];
    let r = api().chat(ep, &msg(), &CancellationToken::new(), |t| seen.push(t.to_owned())).await;
    (r, seen)
}

#[tokio::test]
async fn streams_split_utf8_and_sends_the_right_request() {
    let d = delta("你好 world");
    let cut = d.iter().position(|b| *b >= 0x80).unwrap() + 1;
    let (ep, log) = server(vec![sse(vec![(0, d[..cut].to_vec()), (30, d[cut..].to_vec()), (0, delta("!")), done()])]).await;
    let (r, seen) = chat(&ep).await;
    assert_eq!(r.unwrap(), "你好 world!");
    assert_eq!(seen, ["你好 world", "你好 world!"]);
    let req = log.lock().unwrap()[0].clone();
    assert!(req.starts_with("POST /v1/chat/completions ") && req.contains("authorization: Bearer k-123456"));
    assert!(req.contains("\"temperature\":0.2,") || req.contains("\"temperature\":0.2}"), "{req}");
    assert!(!req.contains("max_tokens"));
}

#[tokio::test]
async fn retries_before_output_only() {
    let ok = sse(vec![(0, delta("ok")), done()]);
    let (ep, log) = server(vec![plain("503 X", "{}"), plain("429 X", "{}"), ok]).await;
    assert_eq!(chat(&ep).await.0.unwrap(), "ok");
    assert_eq!(log.lock().unwrap().len(), 3);
    // 已经出字后断开：不重试，也不当成完整译文。
    let (ep, log) = server(vec![sse(vec![(0, delta("half"))]), sse(vec![(0, delta("x")), done()])]).await;
    let (r, seen) = chat(&ep).await;
    assert_eq!((r, seen.len(), log.lock().unwrap().len()), (Err(Error::Interrupted), 1, 1));
}

#[tokio::test]
async fn reports_errors_plainly() {
    for (script, want) in [
        (plain("401 X", "{}"), Error::Auth(401)),
        (plain("404 X", r#"{"error":{"message":"no model"}}"#), Error::NotFound("：no model".into())),
        (plain("400 X", r#"{"error":{"message":"bad"}}"#), Error::Rejected(400, "：bad".into())),
        (vec![(0, b"HTTP/1.1 302 X\r\nlocation: https://evil.example/\r\nconnection: close\r\ncontent-length: 0\r\n\r\n".to_vec())], Error::Redirect),
        (vec![(0, [head("200 OK", "text/html"), b"<html>".to_vec()].concat())], Error::BadResponse),
        (sse(vec![done()]), Error::Empty),
        (sse(vec![(0, delta("a")), (0, br#"data: {"choices":[{"delta":{},"finish_reason":"length"}]}"#.to_vec()), (0, b"\n\n".to_vec())]), Error::Truncated),
    ] {
        let (ep, log) = server(vec![script]).await;
        assert_eq!(chat(&ep).await.0, Err(want));
        assert_eq!(log.lock().unwrap().len(), 1, "不该重试");
    }
}

#[tokio::test]
async fn non_stream_reply_works() {
    let (ep, _) = server(vec![plain("200 OK", r#"{"choices":[{"message":{"content":"Hi"},"finish_reason":"stop"}]}"#)]).await;
    assert_eq!(chat(&ep).await.0.unwrap(), "Hi");
}

#[tokio::test]
async fn stalls_time_out_and_dead_ports_fail() {
    let (ep, _) = server(vec![sse(vec![(0, delta("a")), (3000, delta("b"))])]).await;
    assert_eq!(chat(&ep).await.0, Err(Error::Interrupted));
    let mut dead = ep.clone();
    dead.base_url = "http://127.0.0.1:1/v1".into();
    dead.timeout = Duration::from_secs(20); // Windows 连不上时会自己重试约 2 秒
    assert_eq!(chat(&dead).await.0, Err(Error::Connect));
}

#[tokio::test]
async fn cancel_is_immediate() {
    let (ep, _) = server(vec![sse(vec![(0, delta("a")), (700, delta("b")), done()])]).await;
    let c = CancellationToken::new();
    let c2 = c.clone();
    tokio::spawn(async move { tokio::time::sleep(Duration::from_millis(100)).await; c2.cancel() });
    let t = std::time::Instant::now();
    assert_eq!(api().chat(&ep, &msg(), &c, |_| {}).await, Err(Error::Cancelled));
    assert!(t.elapsed() < Duration::from_millis(400));
}

#[tokio::test]
async fn models_and_speech() {
    let (ep, _) = server(vec![plain("200 OK", r#"{"data":[{"id":"b"},{"id":"a"},{"id":"b"}]}"#)]).await;
    assert_eq!(api().models(&ep).await.unwrap(), ["a", "b"]);
    let (ep, log) = server(vec![plain("200 OK", r#"{"text":" 你好 "}"#)]).await;
    let wav = koyun_core::audio::to_wav(&[0.1; 1600], 1, 16_000);
    assert_eq!(api().transcribe(&ep, wav, &CancellationToken::new()).await.unwrap(), "你好");
    let req = log.lock().unwrap()[0].clone();
    assert!(req.contains("/v1/audio/transcriptions") && req.contains("filename=\"speech.wav\"") && req.contains("RIFF"));
}

#[tokio::test]
async fn longest_input_and_a_long_answer_arrive_whole() {
    use koyun_core::translate::{build, Kind, MAX_INPUT_CHARS};
    let text = "样品周四寄出。大概五天能到".chars().cycle().take(MAX_INPUT_CHARS).collect::<String>();
    let parts: Vec<_> = (0..1200).map(|_| (0, delta("The quick brown fox. "))).chain([done()]).collect();
    let (ep, log) = server(vec![sse(parts)]).await;
    let p = build(Kind::Translate, &text, "en", "natural", "", &[]);
    let out = api().chat(&ep, &p.messages, &CancellationToken::new(), |_| {}).await.unwrap();
    assert_eq!(out.trim(), "The quick brown fox. ".repeat(1200).trim());
    assert!(log.lock().unwrap()[0].contains(&text), "8000 字原文要完整发出");
}
