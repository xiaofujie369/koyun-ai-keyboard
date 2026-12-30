//! 开发和 CI 用：install <模型根目录> [模型]
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let id = a.get(2).map_or(koyun_speech::default_model(), String::as_str);
    let mut last = 0;
    koyun_speech::install(std::path::Path::new(&a[1]), id, &mut |p| {
        let pct = p.downloaded * 100 / p.total.max(1);
        if pct / 25 != last { last = pct / 25; println!("{} {pct}%", p.stage); }
    }, &Default::default()).unwrap();
    println!("{id} 已安装");
}
