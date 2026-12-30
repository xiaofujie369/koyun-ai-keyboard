//! 把网址、邮箱、代码、型号、@提及和用户词典里的词换成占位符，译完再换回来。
use crate::settings::Term;
use regex::Regex;
use std::sync::OnceLock;

#[derive(Clone, Debug)]
pub struct Protected {
    pub text: String,
    prefix: char,
    /// (原文, 译文里应出现的内容)
    items: Vec<(String, String)>,
}

fn patterns() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(concat!(
            r"`[^`\n]+`",
            r"|https?://[^\s<>，。！？；、）】」”]+",
            r"|(?-u:\b)[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}(?-u:\b)",
            r"|(?-u:\b)www\.[A-Za-z0-9-]+\.[^\s<>，。！？；、）】」”]+",
            r"|@[A-Za-z0-9_]{2,}",
            r"|(?-u:\b)[A-Z][A-Za-z]*-?\d{2,}[A-Za-z0-9-]*(?-u:\b)",
        ))
        .unwrap()
    })
}

fn word_edge(text: &str, start: usize, end: usize, term: &str) -> bool {
    let word = |c: char| c.is_ascii_alphanumeric();
    let before = text[..start].chars().next_back();
    let after = text[end..].chars().next();
    !(term.chars().next().is_some_and(word) && before.is_some_and(word)) && !(term.chars().next_back().is_some_and(word) && after.is_some_and(word))
}

/// 忽略 ASCII 大小写地找词，返回字节位置。
fn find_term(text: &str, term: &str) -> Vec<(usize, usize)> {
    let (hay, needle) = (text.as_bytes(), term.as_bytes());
    let mut out = vec![];
    let mut i = 0;
    while !needle.is_empty() && i + needle.len() <= hay.len() {
        let end = i + needle.len();
        if text.is_char_boundary(i) && text.is_char_boundary(end) && hay[i..end].eq_ignore_ascii_case(needle) && word_edge(text, i, end, term) {
            out.push((i, end));
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

pub fn protect(text: &str, glossary: &[Term]) -> Protected {
    let prefix = "KXQZ".chars().find(|p| !text.contains(&format!("⟦{p}"))).unwrap_or('Ж');
    // (开始, 结束, 译文)：先模式，后词典（长词优先），重叠的丢掉。
    let mut spans: Vec<(usize, usize, String)> = patterns()
        .find_iter(text)
        .map(|m| {
            let s = m.as_str();
            let s = if s.starts_with('`') { s } else { s.trim_end_matches(['.', ',', '!', '?', ';', ':', ')', '"', '\'']) };
            (m.start(), m.start() + s.len(), s.to_owned())
        })
        .collect();
    let mut terms: Vec<&Term> = glossary.iter().filter(|t| !t.source.is_empty()).collect();
    terms.sort_by_key(|t| std::cmp::Reverse(t.source.len()));
    for t in terms {
        for (a, b) in find_term(text, &t.source) {
            if spans.iter().all(|s| b <= s.0 || a >= s.1) {
                spans.push((a, b, if t.target.is_empty() { text[a..b].to_owned() } else { t.target.clone() }));
            }
        }
    }
    spans.sort_by_key(|s| s.0);
    let mut out = String::with_capacity(text.len());
    let mut items: Vec<(String, String)> = vec![];
    let mut at = 0;
    for (a, b, target) in spans {
        out.push_str(&text[at..a]);
        let item = (text[a..b].to_owned(), target);
        let index = items.iter().position(|i| *i == item).unwrap_or_else(|| {
            items.push(item);
            items.len() - 1
        });
        out.push_str(&format!("⟦{prefix}{index}⟧"));
        at = b;
    }
    out.push_str(&text[at..]);
    Protected { text: out, prefix, items }
}

impl Protected {
    /// 告诉模型每个占位符代表什么，好让它安排语序和冠词。
    pub fn legend(&self) -> String {
        self.items.iter().enumerate().map(|(i, (_, t))| format!("⟦{}{i}⟧ = {t}", self.prefix)).collect::<Vec<_>>().join("\n")
    }

    /// 换回占位符。第二个值是译文里没有出现的词；为空才算完整。
    pub fn restore(&self, translated: &str) -> (String, Vec<String>) {
        if self.items.is_empty() {
            return (translated.to_owned(), vec![]);
        }
        let re = Regex::new(&format!(r"[⟦\[【]\s*{}\s*(\d+)\s*[⟧\]】]", self.prefix)).unwrap();
        let mut seen = vec![false; self.items.len()];
        let text = re
            .replace_all(translated, |c: &regex::Captures| match c[1].parse::<usize>().ok().filter(|i| *i < self.items.len()) {
                Some(i) => {
                    seen[i] = true;
                    self.items[i].1.clone()
                }
                None => c[0].to_owned(),
            })
            .into_owned();
        // 模型有时直接写出原词，同样算保住了。
        let missing = self.items.iter().zip(&seen).filter(|((_, t), seen)| !**seen && !text.contains(t.as_str())).map(|((_, t), _)| t.clone()).collect();
        (text, missing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn term(s: &str, t: &str) -> Term {
        Term { source: s.into(), target: t.into() }
    }

    #[test]
    fn protects_links_mail_code_models_and_mentions() {
        let src = "看https://a.com/x?y=1。发到a.b@c.com，运行`npm i`，型号KL-2044给@tom_1";
        let p = protect(src, &[]);
        assert_eq!(p.text, "看⟦K0⟧。发到⟦K1⟧，运行⟦K2⟧，型号⟦K3⟧给⟦K4⟧");
        assert_eq!(p.restore(&p.text), (src.to_owned(), vec![]));
    }

    #[test]
    fn everyday_numbers_stay_translatable() {
        for s in ["下午3pm见", "10kg苹果", "买5pcs", "2nd floor", "A4 纸"] {
            assert_eq!(protect(s, &[]).text, s);
        }
    }

    #[test]
    fn glossary_longest_first_and_word_edges() {
        let g = [term("科云", "Koyun"), term("科云家具", "Koyun Furniture"), term("AI", "")];
        let p = protect("科云家具和科云都用AI，SAID 不算", &g);
        assert_eq!(p.text, "⟦K0⟧和⟦K1⟧都用⟦K2⟧，SAID 不算");
        assert_eq!(p.restore("⟦K0⟧ and [K1] use 【K2】").0, "Koyun Furniture and Koyun use AI");
    }

    #[test]
    fn reports_missing_and_ignores_unknown_indexes() {
        let p = protect("见 https://a.com", &[]);
        let (t, missing) = p.restore("see [K9]");
        assert_eq!((t.as_str(), missing.len()), ("see [K9]", 1));
        assert!(p.restore("see https://a.com").1.is_empty());
    }

    #[test]
    fn source_that_already_contains_a_placeholder() {
        let src = "⟦K0⟧ 是什么 https://a.com";
        let p = protect(src, &[]);
        assert_eq!(p.restore(&p.text).0, src);
    }
}
