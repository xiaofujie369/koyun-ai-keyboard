//! 录教程用：标准输入每行一个 {id,cmd,url,key,model,kind,text,to,tone}，标准输出逐行回 {id,partial} 或 {id,ok|err}。
use koyun_core::{provider::*, translate::{self, Kind}};
use std::{io::BufRead, time::Duration};
use tokio_util::sync::CancellationToken;

#[tokio::main]
async fn main() {
    let api = Api::default();
    for line in std::io::stdin().lock().lines() {
        let v: serde_json::Value = serde_json::from_str(&line.unwrap()).unwrap();
        let s = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
        let r = async {
            let ep = Endpoint { base_url: normalize_base_url(&s("url"))?, key: s("key"), model: s("model"), temperature: None, max_tokens: None, timeout: Duration::from_secs(60) };
            if s("cmd") == "models" {
                return Ok(serde_json::json!(api.models(&ep).await?));
            }
            let kind: Kind = serde_json::from_value(v["kind"].clone()).unwrap();
            let p = translate::build(kind, &s("text"), &s("to"), &s("tone"), "", &[]);
            let out = api.chat(&ep, &p.messages, &CancellationToken::new(), |t| println!("{}", serde_json::json!({"id": v["id"], "partial": p.protected.restore(t).0}))).await?;
            Ok::<_, Error>(serde_json::json!(p.protected.restore(&translate::clean(&out, &s("text"))).0))
        }.await;
        println!("{}", match r { Ok(x) => serde_json::json!({"id": v["id"], "ok": x}), Err(e) => serde_json::json!({"id": v["id"], "err": e.to_string()}) });
    }
}
