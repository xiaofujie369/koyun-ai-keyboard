//! 从设置到译文的完整一次：选模型、备用模型、占位符没保住时再译一次。面板和输入法共用。
use crate::{
    provider::{origin, Api, Endpoint, Error},
    settings::{Route, Settings},
    translate::{self, Kind, Message},
};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio_util::sync::CancellationToken;

/// 按服务标识和来源取 API Key。
pub type Keys<'a> = &'a (dyn Fn(&str, &str) -> Option<String> + Send + Sync);

pub struct Job<'a> {
    pub kind: Kind,
    pub text: &'a str,
    pub target_lang: &'a str,
    pub tone: &'a str,
    pub premium: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Translation {
    pub text: String,
    pub model: String,
    /// 没能保住的专有名词、网址等。
    pub missing: Vec<String>,
}

pub fn endpoint(s: &Settings, r: &Route, keys: Keys) -> Result<Endpoint, Error> {
    if !r.is_set() {
        return Err(Error::NotConfigured);
    }
    let p = s.provider(&r.provider).ok_or(Error::NotConfigured)?;
    let key = keys(&p.id, &origin(&p.base_url)).ok_or(Error::NoKey)?;
    Ok(Endpoint::new(p, key, &r.model))
}

/// `on_text` 每次收到到目前为止的译文，已经还原占位符、去掉思考过程。
pub async fn run(api: &Api, s: &Settings, keys: Keys<'_>, job: Job<'_>, cancel: &CancellationToken, on_text: impl Fn(String)) -> Result<Translation, Error> {
    let r = &s.routes;
    let route = match job.kind {
        Kind::Polish if r.writing.is_set() => &r.writing,
        _ if job.premium && r.premium.is_set() => &r.premium,
        _ => &r.translate,
    };
    let mut ep = endpoint(s, route, keys)?;
    let mut p = translate::build(job.kind, job.text, job.target_lang, job.tone, &s.custom_prompt, &s.glossary);
    let mut round = 0;
    loop {
        let shown = AtomicBool::new(false);
        let mut emit = |full: &str| {
            let t = translate::strip_think(full);
            if !t.is_empty() {
                shown.store(true, Ordering::Relaxed);
                on_text(p.protected.restore(t).0);
            }
        };
        let mut out = api.chat(&ep, &p.messages, cancel, &mut emit).await;
        if matches!(out, Err(ref e) if *e != Error::Cancelled) && !shown.load(Ordering::Relaxed) && route != &r.fallback {
            if let Ok(f) = endpoint(s, &r.fallback, keys) {
                ep = f;
                out = api.chat(&ep, &p.messages, cancel, &mut emit).await;
            }
        }
        let cleaned = translate::clean(&out?, job.text);
        if cleaned.is_empty() {
            return Err(Error::Empty);
        }
        let (text, missing) = p.protected.restore(&cleaned);
        if missing.is_empty() || round == 1 {
            return Ok(Translation { text, model: ep.model, missing });
        }
        // 丢了占位符：指出来再译一次，仍然丢失就提示用户。
        round += 1;
        p.messages.push(Message { role: "assistant", content: cleaned });
        p.messages.push(Message { role: "user", content: "Some ⟦…⟧ tokens are missing. Output the full result again with every token in place, and nothing else.".into() });
    }
}
