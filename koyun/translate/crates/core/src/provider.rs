//! OpenAI 兼容客户端：流式对话、模型列表、语音识别。
use crate::settings::Provider;
use crate::translate::Message;
use futures_util::StreamExt;
use reqwest::{header, multipart, Client, Response, StatusCode};
use serde_json::{json, Value};
use std::net::IpAddr;
use std::time::Duration;
use tokio_util::sync::CancellationToken;
use url::{Host, Url};

const MAX_BODY: usize = 4 * 1024 * 1024;

#[derive(Debug, thiserror::Error, Clone, PartialEq)]
pub enum Error {
    #[error("已取消")]
    Cancelled,
    #[error("还没有配置这个功能要用的 AI 服务和模型")]
    NotConfigured,
    #[error("这个服务还没有填写 API Key，或服务地址改过后需要重新填写")]
    NoKey,
    #[error("服务地址无效：{0}")]
    BadUrl(String),
    #[error("连接不上服务，请检查地址、网络或代理")]
    Connect,
    #[error("服务响应超时")]
    Timeout,
    #[error("API Key 无效或没有权限（{0}）")]
    Auth(u16),
    #[error("这个服务没有该模型或功能，请到设置里点开模型框重新选（404）{0}")]
    NotFound(String),
    #[error("请求太频繁或额度用完（429）{0}")]
    RateLimited(String),
    #[error("服务出错（{0}）{1}")]
    Server(u16, String),
    #[error("服务拒绝了请求（{0}）{1}")]
    Rejected(u16, String),
    #[error("服务要求跳转到别的地址，为保护 API Key 没有跟随，请直接填写最终地址")]
    Redirect,
    #[error("服务返回的内容看不懂。请检查地址，通常是 https://域名/v1，不是后台网页的地址")]
    BadResponse,
    #[error("模型没有返回内容")]
    Empty,
    #[error("译文传到一半连接断开，请重试")]
    Interrupted,
    #[error("译文因长度上限被截断，请调大“最大 tokens”或分段翻译")]
    Truncated,
}
impl Error {
    fn retryable(&self) -> bool {
        matches!(self, Self::Connect | Self::Timeout | Self::RateLimited(_) | Self::Server(..))
    }
}

fn is_local(host: &Host<&str>) -> bool {
    let ip = match host {
        Host::Domain(d) => return *d == "localhost" || d.ends_with(".localhost"),
        Host::Ipv4(i) => IpAddr::V4(*i),
        Host::Ipv6(i) => IpAddr::V6(*i),
    };
    match ip {
        IpAddr::V4(i) => i.is_loopback() || i.is_private(),
        IpAddr::V6(i) => i.is_loopback() || (i.segments()[0] & 0xfe00) == 0xfc00,
    }
}

/// 接受用户能粘贴出来的各种写法，统一成 `https://host/…/v1`。
pub fn normalize_base_url(raw: &str) -> Result<String, Error> {
    let raw = raw.replace('：', ":").replace('／', "/");
    let raw = raw.trim_matches(|c: char| c.is_whitespace() || "\"'“”‘’`<>，,。；;、".contains(c));
    let bad = |m: &str| Error::BadUrl(m.to_owned());
    // 不拦的话会被当成域名去解析，等于把 Key 发到网上。
    if raw.trim_start_matches("https://").to_ascii_lowercase().starts_with("sk-") {
        return Err(bad("这看起来是 API Key，请填到下面的 API Key 里"));
    }
    if raw.is_empty() {
        return Err(bad("不能为空"));
    }
    let full = if raw.contains("://") { raw.to_owned() } else { format!("https://{raw}") };
    let mut u = Url::parse(&full).map_err(|_| bad("格式不对"))?;
    let host = u.host().ok_or_else(|| bad("缺少域名"))?;
    match u.scheme() {
        "https" => {}
        "http" if is_local(&host) => {}
        "http" => return Err(bad("公网地址必须用 https，否则 API Key 会明文传输")),
        _ => return Err(bad("只支持 https")),
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Err(bad("地址里不能带用户名或密码"));
    }
    u.set_query(None);
    u.set_fragment(None);
    let mut path = u.path().trim_end_matches('/').to_owned();
    for tail in ["/chat/completions", "/audio/transcriptions", "/completions", "/responses", "/models"] {
        if let Some(p) = path.strip_suffix(tail) {
            path = p.trim_end_matches('/').to_owned();
            break;
        }
    }
    if path.is_empty() {
        path = "/v1".into();
    }
    u.set_path(&path);
    Ok(u.as_str().trim_end_matches('/').to_owned())
}

/// API Key 只对这个来源有效。
pub fn origin(base_url: &str) -> String {
    Url::parse(base_url).map(|u| u.origin().ascii_serialization()).unwrap_or_default()
}

/// 按字节攒行，汉字被切在两个数据块之间也不会坏。
#[derive(Default)]
pub struct Sse {
    buf: Vec<u8>,
}
impl Sse {
    pub fn feed(&mut self, chunk: &[u8]) -> Vec<String> {
        self.buf.extend_from_slice(chunk);
        let mut out = vec![];
        while let Some(i) = self.buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=i).collect();
            if let Some(d) = String::from_utf8_lossy(&line).trim_end().strip_prefix("data:") {
                out.push(d.trim_start().to_owned());
            }
        }
        out
    }
}

#[derive(Clone)]
pub struct Endpoint {
    pub base_url: String,
    pub key: String,
    pub model: String,
    pub temperature: Option<f32>,
    pub max_tokens: Option<u32>,
    pub timeout: Duration,
}
impl Endpoint {
    pub fn new(p: &Provider, key: String, model: &str) -> Self {
        Self { base_url: p.base_url.clone(), key, model: model.to_owned(), temperature: p.temperature, max_tokens: p.max_tokens, timeout: Duration::from_secs(p.timeout_secs) }
    }
}
/// 不实现会打印 Key 的 Debug。
impl std::fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Endpoint({}, {})", self.base_url, self.model)
    }
}

#[derive(Clone)]
pub struct Api {
    http: Client,
    backoff: [Duration; 2],
}
impl Default for Api {
    fn default() -> Self {
        Self::with_backoff([Duration::from_millis(500), Duration::from_millis(1500)])
    }
}

fn transport(e: reqwest::Error) -> Error {
    if e.is_timeout() { Error::Timeout } else { Error::Connect }
}

/// 服务端的错误说明给用户看，但去掉可能回显的 Key。
fn detail(body: &str, key: &str) -> String {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let m = v.pointer("/error/message").or_else(|| v.get("message")).or_else(|| v.get("error")).and_then(Value::as_str).unwrap_or("");
    if m.is_empty() {
        return String::new();
    }
    let m = if key.len() >= 6 { m.replace(key, "***") } else { m.to_owned() };
    let m = regex::Regex::new(r"sk-[A-Za-z0-9_*.-]{4,}").unwrap().replace_all(&m, "***").into_owned();
    format!("：{}", m.chars().take(200).collect::<String>())
}

async fn checked(r: Response, key: &str) -> Result<Response, Error> {
    let s = r.status();
    if s.is_success() {
        return Ok(r);
    }
    if s.is_redirection() {
        return Err(Error::Redirect);
    }
    let d = detail(&body(r).await.unwrap_or_default(), key);
    Err(match s {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Error::Auth(s.as_u16()),
        StatusCode::NOT_FOUND => Error::NotFound(d),
        StatusCode::TOO_MANY_REQUESTS => Error::RateLimited(d),
        s if s.is_server_error() => Error::Server(s.as_u16(), d),
        s => Error::Rejected(s.as_u16(), d),
    })
}

async fn body(r: Response) -> Result<String, Error> {
    let mut out = vec![];
    let mut s = r.bytes_stream();
    while let Some(c) = s.next().await {
        out.extend_from_slice(&c.map_err(transport)?);
        if out.len() > MAX_BODY {
            return Err(Error::BadResponse);
        }
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().filter_map(|p| p.get("text").and_then(Value::as_str)).collect(),
        _ => String::new(),
    }
}

impl Api {
    pub fn with_backoff(backoff: [Duration; 2]) -> Self {
        let http = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .user_agent(concat!("KoyunKeyboard/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("HTTP 客户端");
        Self { http, backoff }
    }

    /// 流式对话。`on_text` 每次收到到目前为止的全文。只在出字之前重试。
    pub async fn chat(&self, ep: &Endpoint, messages: &[Message], cancel: &CancellationToken, mut on_text: impl FnMut(&str)) -> Result<String, Error> {
        let mut attempt = 0;
        loop {
            let mut started = false;
            let r = {
                let mut forward = |t: &str| {
                    started = true;
                    on_text(t)
                };
                tokio::select! {
                    _ = cancel.cancelled() => Err(Error::Cancelled),
                    r = self.chat_once(ep, messages, &mut forward) => r,
                }
            };
            match r {
                Err(e) if e.retryable() && !started && attempt < self.backoff.len() => {
                    tokio::select! {
                        _ = cancel.cancelled() => return Err(Error::Cancelled),
                        _ = tokio::time::sleep(self.backoff[attempt]) => {}
                    }
                    attempt += 1;
                }
                r => return r,
            }
        }
    }

    async fn chat_once(&self, ep: &Endpoint, messages: &[Message], on_text: &mut impl FnMut(&str)) -> Result<String, Error> {
        let mut req = json!({"model": ep.model, "messages": messages, "stream": true});
        if let Some(t) = ep.temperature {
            // f32 直接转会变成 0.20000000298。
            req["temperature"] = json!((t as f64 * 100.0).round() / 100.0);
        }
        if let Some(m) = ep.max_tokens {
            req["max_tokens"] = json!(m);
        }
        let send = self.http.post(format!("{}/chat/completions", ep.base_url)).bearer_auth(&ep.key).header(header::ACCEPT, "text/event-stream").json(&req).send();
        let r = tokio::time::timeout(ep.timeout, send).await.map_err(|_| Error::Timeout)?.map_err(transport)?;
        let r = checked(r, &ep.key).await?;
        let kind = r.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
        if kind.contains("json") && !kind.contains("event-stream") {
            let v: Value = serde_json::from_str(&body(r).await?).map_err(|_| Error::BadResponse)?;
            let c = v.pointer("/choices/0").ok_or(Error::BadResponse)?;
            let t = text_of(&c["message"]["content"]);
            if t.trim().is_empty() {
                return Err(Error::Empty);
            }
            on_text(&t);
            return if c["finish_reason"] == "length" { Err(Error::Truncated) } else { Ok(t) };
        }
        if kind.contains("html") {
            return Err(Error::BadResponse);
        }
        let (mut sse, mut full, mut finished, mut understood) = (Sse::default(), String::new(), false, false);
        let mut stream = r.bytes_stream();
        'read: loop {
            // 整段输出没有总时限，但两段数据之间不能卡太久。
            let chunk = match tokio::time::timeout(ep.timeout, stream.next()).await {
                Err(_) => return Err(if full.is_empty() { Error::Timeout } else { Error::Interrupted }),
                Ok(None) => break,
                Ok(Some(Err(_))) => return Err(if full.is_empty() { Error::Connect } else { Error::Interrupted }),
                Ok(Some(Ok(c))) => c,
            };
            for d in sse.feed(&chunk) {
                if d == "[DONE]" {
                    finished = true;
                    break 'read;
                }
                let Ok(v) = serde_json::from_str::<Value>(&d) else { continue };
                if v.get("error").is_some_and(|e| !e.is_null()) {
                    return Err(Error::Server(200, detail(&d, &ep.key)));
                }
                let Some(c) = v.pointer("/choices/0") else {
                    understood |= v.get("choices").is_some();
                    continue;
                };
                understood = true;
                let t = text_of(&c["delta"]["content"]);
                if !t.is_empty() {
                    full.push_str(&t);
                    if full.len() > MAX_BODY {
                        return Err(Error::BadResponse);
                    }
                    on_text(&full);
                }
                match c["finish_reason"].as_str() {
                    Some("length") => return Err(Error::Truncated),
                    Some(_) => finished = true,
                    None => {}
                }
            }
        }
        if full.trim().is_empty() {
            return Err(if understood || finished { Error::Empty } else { Error::BadResponse });
        }
        // 没有结束标记就断开的，内容可能不完整，不能当成完整译文。
        if finished { Ok(full) } else { Err(Error::Interrupted) }
    }

    pub async fn models(&self, ep: &Endpoint) -> Result<Vec<String>, Error> {
        let r = self.http.get(format!("{}/models", ep.base_url)).bearer_auth(&ep.key).timeout(ep.timeout).send().await.map_err(transport)?;
        let v: Value = serde_json::from_str(&body(checked(r, &ep.key).await?).await?).map_err(|_| Error::BadResponse)?;
        let list = v.get("data").and_then(Value::as_array).ok_or(Error::BadResponse)?;
        let mut ids: Vec<String> = list.iter().filter_map(|m| m.get("id").and_then(Value::as_str)).map(str::to_owned).collect();
        ids.sort();
        ids.dedup();
        Ok(ids)
    }

    pub async fn transcribe(&self, ep: &Endpoint, wav: Vec<u8>, cancel: &CancellationToken) -> Result<String, Error> {
        let file = multipart::Part::bytes(wav).file_name("speech.wav").mime_str("audio/wav").map_err(|_| Error::BadResponse)?;
        let form = multipart::Form::new().text("model", ep.model.clone()).text("response_format", "json").part("file", file);
        let work = async {
            let r = self.http.post(format!("{}/audio/transcriptions", ep.base_url)).bearer_auth(&ep.key).multipart(form).timeout(ep.timeout).send().await.map_err(transport)?;
            let v: Value = serde_json::from_str(&body(checked(r, &ep.key).await?).await?).map_err(|_| Error::BadResponse)?;
            let t = v.get("text").and_then(Value::as_str).ok_or(Error::BadResponse)?.trim().to_owned();
            if t.is_empty() { Err(Error::Empty) } else { Ok(t) }
        };
        tokio::select! { _ = cancel.cancelled() => Err(Error::Cancelled), r = work => r }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clumsy_addresses() {
        for a in ["\"https://a.com/v1\"", "https：//a.com/v1", "https://a.com/v1。", "a.com/v1，", "`a.com`", " https://a.com/v1/ \n"] {
            assert_eq!(normalize_base_url(a).unwrap(), "https://a.com/v1", "{a}");
        }
        for a in ["sk-abcdef0123456789abcdef", "https://sk-abcdef0123456789abcdef", " \"SK-abcdef\" "] {
            assert!(normalize_base_url(a).unwrap_err().to_string().contains("API Key"), "{a}");
        }
    }

    #[test]
    fn base_urls() {
        for (a, b) in [
            ("sub.example.com", "https://sub.example.com/v1"),
            (" https://a.com/ ", "https://a.com/v1"),
            ("https://a.com/v1/chat/completions", "https://a.com/v1"),
            ("https://a.com/openai/v1/?x=1#y", "https://a.com/openai/v1"),
            ("http://127.0.0.1:8080", "http://127.0.0.1:8080/v1"),
            ("http://192.168.1.5:3000/v1", "http://192.168.1.5:3000/v1"),
            ("http://localhost:11434", "http://localhost:11434/v1"),
        ] {
            assert_eq!(normalize_base_url(a).unwrap(), b, "{a}");
            assert_eq!(normalize_base_url(b).unwrap(), b);
        }
        for bad in ["", "http://a.com", "ftp://a.com", "https://u:p@a.com", "http://8.8.8.8/v1", "https://"] {
            assert!(normalize_base_url(bad).is_err(), "{bad}");
        }
        assert_ne!(origin("https://a.com/v1"), origin("https://a.com:8443/v1"));
    }

    #[test]
    fn sse_survives_any_split() {
        let raw = "data: {\"a\":\"你好\"}\r\n\n: ping\nevent: x\ndata:[DONE]\n".as_bytes();
        for cut in 0..raw.len() {
            let mut s = Sse::default();
            let mut got = s.feed(&raw[..cut]);
            got.extend(s.feed(&raw[cut..]));
            assert_eq!(got, ["{\"a\":\"你好\"}", "[DONE]"], "cut {cut}");
        }
    }

    #[test]
    fn key_never_leaks() {
        let d = detail(r#"{"error":{"message":"bad key secretkey1 and sk-abcdef123"}}"#, "secretkey1");
        assert!(!d.contains("secretkey1") && !d.contains("abcdef"), "{d}");
        let ep = Endpoint { base_url: "https://a/v1".into(), key: "topsecret".into(), model: "m".into(), temperature: None, max_tokens: None, timeout: Duration::from_secs(1) };
        assert!(!format!("{ep:?}").contains("topsecret"));
    }
}
