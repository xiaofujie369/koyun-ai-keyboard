use crate::settings::Settings;
use serde::{Deserialize, Serialize};
use std::{fs, io, path::{Path, PathBuf}};

const MAX_HISTORY: usize = 1000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HistoryItem {
    pub id: u64,
    /// Unix 毫秒。
    pub time: u64,
    pub source: String,
    pub translation: String,
    pub target_lang: String,
    pub app: String,
    #[serde(default)]
    pub favorite: bool,
}

pub struct Store {
    dir: PathBuf,
}

/// 先写临时文件再改名，断电也不会留下半个文件。
fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, data)?;
    fs::rename(&tmp, path)
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let bytes = fs::read(path).ok()?;
    let value = serde_json::from_slice(&bytes).ok();
    if value.is_none() {
        // 坏文件留作备份，不直接覆盖掉。
        let _ = fs::rename(path, path.with_extension("broken.json"));
    }
    value
}

impl Store {
    pub fn open(dir: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }
    fn settings_path(&self) -> PathBuf {
        self.dir.join("settings.json")
    }
    fn history_path(&self) -> PathBuf {
        self.dir.join("history.json")
    }
    pub fn load_settings(&self) -> Settings {
        let mut s: Settings = read(&self.settings_path()).unwrap_or_default();
        if let Err(_e) = s.validate() {
            // 手改坏的服务地址或快捷键：保留其他设置。
            s.providers.retain(|p| crate::provider::normalize_base_url(&p.base_url).is_ok());
            s.hotkeys = Default::default();
            let _ = s.validate();
        }
        s
    }
    pub fn save_settings(&self, s: &Settings) -> io::Result<()> {
        write_atomic(&self.settings_path(), &serde_json::to_vec_pretty(s)?)
    }
    pub fn history(&self) -> Vec<HistoryItem> {
        read(&self.history_path()).unwrap_or_default()
    }
    pub fn save_history(&self, items: &[HistoryItem]) -> io::Result<()> {
        if items.is_empty() {
            return match fs::remove_file(self.history_path()) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        write_atomic(&self.history_path(), &serde_json::to_vec(items)?)
    }
    /// 新的在前；超出上限时先丢最旧的非收藏项。
    pub fn add_history(&self, mut item: HistoryItem) -> io::Result<()> {
        let mut all = self.history();
        item.id = all.iter().map(|i| i.id).max().unwrap_or(0) + 1;
        all.insert(0, item);
        while all.iter().filter(|i| !i.favorite).count() > MAX_HISTORY {
            let last = all.iter().rposition(|i| !i.favorite).unwrap();
            all.remove(last);
        }
        self.save_history(&all)
    }
    pub fn clear_all(&self) -> io::Result<()> {
        for name in ["settings.json", "history.json", "settings.broken.json", "history.broken.json"] {
            match fs::remove_file(self.dir.join(name)) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        Ok(())
    }
}

/// 带 BOM 的 UTF-8 CSV，Excel 直接打开不乱码；以公式符号开头的格子加前缀，防止被当成公式执行。
pub fn to_csv(header: &[&str], rows: &[Vec<String>]) -> Vec<u8> {
    let cell = |s: &str| {
        let guard = if s.starts_with(['=', '+', '-', '@', '\t']) { "'" } else { "" };
        format!("\"{guard}{}\"", s.replace('"', "\"\""))
    };
    let mut out = String::from("\u{feff}");
    out.push_str(&header.join(","));
    for r in rows {
        out.push_str("\r\n");
        out.push_str(&r.iter().map(|c| cell(c)).collect::<Vec<_>>().join(","));
    }
    out.push_str("\r\n");
    out.into_bytes()
}

/// 接受逗号或制表符分隔的 UTF-8 文件。
pub fn from_csv(bytes: &[u8]) -> Result<Vec<Vec<String>>, String> {
    if bytes.len() > 4 * 1024 * 1024 {
        return Err("文件太大".into());
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "请把文件另存为 UTF-8 编码的 CSV")?.trim_start_matches('\u{feff}');
    let sep = if text.lines().next().is_some_and(|l| l.contains('\t')) { '\t' } else { ',' };
    let (mut rows, mut row, mut cell, mut quoted) = (vec![], vec![], String::new(), false);
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' if quoted && it.peek() == Some(&'"') => {
                it.next();
                cell.push('"');
            }
            '"' if quoted || cell.is_empty() => quoted = !quoted,
            c if c == sep && !quoted => row.push(std::mem::take(&mut cell)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    for r in &mut rows {
        for c in r.iter_mut() {
            if c.starts_with("'") && c[1..].starts_with(['=', '+', '-', '@', '\t']) {
                c.remove(0);
            }
        }
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_round_trip() {
        let rows = vec![vec!["a,\"b\"\n换行".to_string(), "=1+1".into()], vec!["@tom".into(), String::new()]];
        let mut back = from_csv(&to_csv(&["source", "target"], &rows)).unwrap();
        assert_eq!(back.remove(0), ["source", "target"]);
        assert_eq!(back, rows);
        assert_eq!(from_csv("椅子\tchair\n桌子\ttable".as_bytes()).unwrap()[1], ["桌子", "table"]);
        assert!(from_csv(&[0xff, 0xfe]).is_err());
    }

    fn store(name: &str) -> Store {
        let d = std::env::temp_dir().join(format!("koyun-store-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        Store::open(d).unwrap()
    }
    fn item(n: u64, favorite: bool) -> HistoryItem {
        HistoryItem { id: 0, time: n, source: n.to_string(), translation: String::new(), target_lang: "en".into(), app: String::new(), favorite }
    }

    #[test]
    fn broken_file_is_kept_aside() {
        let s = store("broken");
        fs::write(s.settings_path(), "{oops").unwrap();
        assert_eq!(s.load_settings(), Settings::default());
        assert!(s.dir.join("settings.broken.json").exists());
    }

    #[test]
    fn history_caps_but_keeps_favorites() {
        let s = store("cap");
        let mut all: Vec<_> = (0..MAX_HISTORY as u64).map(|n| HistoryItem { id: n + 1, ..item(n, false) }).collect();
        all.push(HistoryItem { id: 5000, ..item(9, true) });
        s.save_history(&all).unwrap();
        s.add_history(item(7, false)).unwrap();
        let h = s.history();
        assert_eq!((h.len(), h[0].id, h.last().unwrap().favorite), (MAX_HISTORY + 1, 5001, true));
        s.clear_all().unwrap();
        assert!(s.history().is_empty() && !s.history_path().exists());
    }
}
