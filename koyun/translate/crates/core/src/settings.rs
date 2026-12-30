use serde::{Deserialize, Serialize};

/// 代码、给模型看的英文名、界面显示名。
pub const LANGUAGES: &[(&str, &str, &str)] = &[
    ("en", "English", "英语"),
    ("zh-CN", "Simplified Chinese", "简体中文"),
    ("zh-TW", "Traditional Chinese", "繁体中文"),
    ("ja", "Japanese", "日语"),
    ("ko", "Korean", "韩语"),
    ("fr", "French", "法语"),
    ("de", "German", "德语"),
    ("es", "Spanish", "西班牙语"),
    ("ru", "Russian", "俄语"),
    ("ar", "Arabic", "阿拉伯语"),
    ("pt", "Portuguese", "葡萄牙语"),
    ("vi", "Vietnamese", "越南语"),
    ("th", "Thai", "泰语"),
    ("id", "Indonesian", "印尼语"),
];

pub const TONES: &[(&str, &str, &str)] = &[
    ("natural", "自然", "Sound like a native speaker writing naturally."),
    ("casual", "日常聊天", "Casual chat between friends: relaxed and short, contractions are fine."),
    ("business", "商务", "Professional business communication: clear, courteous and concise."),
    ("polite", "礼貌", "Extra polite and considerate, without being stiff."),
    ("concise", "简洁", "As short as possible while keeping every fact."),
    ("formal", "正式", "Formal written register, suitable for official documents."),
    ("literal", "忠实原文", "Stay as close to the wording and structure of the source as grammar allows."),
];

pub fn language_name(code: &str) -> &str {
    LANGUAGES.iter().find(|l| l.0 == code).map_or(code, |l| l.1)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub base_url: String,
    /// 为空时不发送，由服务端决定。部分推理模型不接受这个参数。
    pub temperature: Option<f32>,
    pub max_tokens: Option<u32>,
    pub timeout_secs: u64,
}
impl Default for Provider {
    fn default() -> Self {
        Self { id: String::new(), name: String::new(), base_url: String::new(), temperature: None, max_tokens: None, timeout_secs: 60 }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Route {
    pub provider: String,
    pub model: String,
}
impl Route {
    pub fn is_set(&self) -> bool {
        !self.provider.is_empty() && !self.model.trim().is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Routes {
    pub translate: Route,
    pub premium: Route,
    pub writing: Route,
    pub asr: Route,
    /// 主模型在出字前失败时改用它。留空就不切换。
    pub fallback: Route,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InsertMode {
    #[default]
    Paste,
    Type,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppRule {
    /// 程序文件名，如 `WeChat.exe`，不分大小写。
    pub exe: String,
    pub target_lang: Option<String>,
    pub tone: Option<String>,
    pub insert_mode: Option<InsertMode>,
    pub disabled: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Term {
    pub source: String,
    /// 为空表示保持原样不翻译。
    pub target: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hotkeys {
    pub input: String,
    pub reverse: String,
    pub voice: String,
}
impl Default for Hotkeys {
    fn default() -> Self {
        Self { input: "Ctrl+Alt+Space".into(), reverse: "Ctrl+Alt+T".into(), voice: "Ctrl+Alt+Y".into() }
    }
}

/// 语音识别在哪里进行。默认在本机，录音不离开电脑。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VoiceEngine {
    #[default]
    Local,
    Online,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub schema: u32,
    pub providers: Vec<Provider>,
    pub routes: Routes,
    pub voice_engine: VoiceEngine,
    /// 本机识别模型，留空用默认的。
    pub voice_model: String,
    pub target_lang: String,
    pub reverse_lang: String,
    pub tone: String,
    pub custom_prompt: String,
    /// 停止输入后自动翻译。默认关闭：每次停顿都会发送一次请求。
    pub realtime: bool,
    pub insert_mode: InsertMode,
    pub hotkeys: Hotkeys,
    /// 暂停全部快捷键，托盘菜单可切换。
    pub paused: bool,
    pub theme: String,
    pub opacity: u8,
    pub history_enabled: bool,
    pub app_rules: Vec<AppRule>,
    pub glossary: Vec<Term>,
    pub panel_position: Option<(i32, i32)>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            schema: 1,
            providers: vec![],
            routes: Routes::default(),
            voice_engine: VoiceEngine::Local,
            voice_model: String::new(),
            target_lang: "en".into(),
            reverse_lang: "zh-CN".into(),
            tone: "natural".into(),
            custom_prompt: String::new(),
            realtime: false,
            insert_mode: InsertMode::Paste,
            hotkeys: Hotkeys::default(),
            paused: false,
            theme: "system".into(),
            opacity: 100,
            history_enabled: false,
            app_rules: vec![],
            glossary: vec![],
            panel_position: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Effective {
    pub target_lang: String,
    pub tone: String,
    pub insert_mode: InsertMode,
    pub disabled: bool,
}

impl Settings {
    /// 清理来自界面或磁盘的值，返回给用户看的第一处错误。
    pub fn validate(&mut self) -> Result<(), String> {
        self.schema = 1;
        self.opacity = self.opacity.clamp(40, 100);
        if !LANGUAGES.iter().any(|l| l.0 == self.target_lang) {
            self.target_lang = "en".into();
        }
        if !LANGUAGES.iter().any(|l| l.0 == self.reverse_lang) {
            self.reverse_lang = "zh-CN".into();
        }
        if !TONES.iter().any(|t| t.0 == self.tone) {
            self.tone = "natural".into();
        }
        if self.custom_prompt.chars().count() > 2000 {
            return Err("自定义提示词最多 2000 字".into());
        }
        let mut ids = std::collections::HashSet::new();
        for p in &mut self.providers {
            if p.id.is_empty() || !p.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') || !ids.insert(p.id.clone()) {
                return Err("服务标识无效或重复".into());
            }
            p.base_url = crate::provider::normalize_base_url(&p.base_url).map_err(|e| format!("{}：{e}", if p.name.is_empty() { "未命名服务" } else { &p.name }))?;
            p.timeout_secs = p.timeout_secs.clamp(5, 300);
        }
        for r in [&mut self.routes.translate, &mut self.routes.premium, &mut self.routes.writing, &mut self.routes.asr, &mut self.routes.fallback] {
            r.model = r.model.trim().to_owned();
            if !ids.contains(&r.provider) {
                r.provider.clear();
            }
        }
        self.glossary.retain(|t| !t.source.trim().is_empty());
        for t in &mut self.glossary {
            t.source = t.source.trim().to_owned();
            t.target = t.target.trim().to_owned();
        }
        self.app_rules.retain(|r| !r.exe.trim().is_empty());
        for r in &mut self.app_rules {
            r.exe = r.exe.trim().to_owned();
        }
        let h = &self.hotkeys;
        if [&h.input, &h.reverse, &h.voice].iter().enumerate().any(|(i, a)| !a.is_empty() && [&h.input, &h.reverse, &h.voice][i + 1..].contains(a)) {
            return Err("两个功能用了同一组快捷键".into());
        }
        Ok(())
    }

    pub fn for_app(&self, exe: &str) -> Effective {
        let rule = self.app_rules.iter().find(|r| r.exe.eq_ignore_ascii_case(exe));
        Effective {
            target_lang: rule.and_then(|r| r.target_lang.clone()).unwrap_or_else(|| self.target_lang.clone()),
            tone: rule.and_then(|r| r.tone.clone()).unwrap_or_else(|| self.tone.clone()),
            insert_mode: rule.and_then(|r| r.insert_mode).unwrap_or(self.insert_mode),
            disabled: rule.is_some_and(|r| r.disabled),
        }
    }

    pub fn provider(&self, id: &str) -> Option<&Provider> {
        self.providers.iter().find(|p| p.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_rule_overrides_only_what_it_sets() {
        let s = Settings {
            app_rules: vec![AppRule { exe: "WeChat.exe".into(), target_lang: Some("ja".into()), ..Default::default() }],
            ..Default::default()
        };
        let e = s.for_app("wechat.EXE");
        assert_eq!((e.target_lang.as_str(), e.tone.as_str(), e.disabled), ("ja", "natural", false));
        assert_eq!(s.for_app("Discord.exe").target_lang, "en");
    }

    #[test]
    fn validation_repairs_and_rejects() {
        let mut s = Settings { target_lang: "xx".into(), opacity: 3, ..Default::default() };
        s.routes.translate = Route { provider: "gone".into(), model: " m ".into() };
        s.validate().unwrap();
        assert_eq!((s.target_lang.as_str(), s.opacity, s.routes.translate.is_set()), ("en", 40, false));
        s.hotkeys.voice = s.hotkeys.input.clone();
        assert!(s.validate().is_err());
    }

    #[test]
    fn privacy_defaults() {
        let s = Settings::default();
        assert!(!s.history_enabled && !s.realtime && s.providers.is_empty());
    }

    #[test]
    fn old_or_partial_files_load() {
        let s: Settings = serde_json::from_str(r#"{"target_lang":"de","unknown":1}"#).unwrap();
        assert_eq!((s.target_lang.as_str(), s.hotkeys.input.as_str()), ("de", "Ctrl+Alt+Space"));
    }
}
