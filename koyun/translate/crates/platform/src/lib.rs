//! 只在 Windows 上有意义的部分：记住目标窗口、把文字送回去、读选中文字、存 API Key。
use serde::Serialize;

#[cfg(windows)]
pub mod clipboard;
#[cfg(windows)]
pub mod cred;
#[cfg(windows)]
mod input;
#[cfg(windows)]
mod target;
#[cfg(windows)]
mod uia;

#[cfg(windows)]
pub use input::{insert, read_selection};
#[cfg(windows)]
pub use target::{capture, foreground_is_ours, caret_or_window_rect};

/// 按下快捷键那一刻的目标。只记窗口和程序名，不记标题和内容。
#[derive(Clone, Debug, Serialize)]
pub struct Target {
    pub hwnd: isize,
    pub focus: isize,
    pub pid: u32,
    pub exe: String,
    pub class: String,
    pub elevated: bool,
    pub password: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// 目标程序确实读走了译文。
    Confirmed,
    /// 按键已发出，但没有观察到目标读取。
    Unconfirmed,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum InsertError {
    #[error("没有要填入的窗口，请先点一下聊天输入框")]
    NoTarget,
    #[error("原来的窗口已经关闭")]
    TargetGone,
    #[error("没能切回原来的窗口")]
    FocusFailed,
    #[error("焦点在密码框里，不会填入")]
    Password,
    #[error("那个程序以管理员身份运行，Windows 不允许普通程序往里填字，请用“复制”后手动粘贴")]
    Elevated,
    #[error("多行文字填进命令行窗口会直接执行，请用“复制”后自己处理")]
    TerminalMultiline,
    #[error("译文超过 2000 字符，逐字输入太慢还可能丢字。请点“复制”后粘贴，或在设置里把填入方式改成“粘贴”")]
    TooLongToType,
    #[error("填入中途窗口被切换，已停止")]
    Interrupted,
    #[error("系统拒绝了操作：{0}")]
    System(String),
}

/// 终端窗口：Ctrl+C 是中断，换行等于执行。
pub fn is_terminal(class: &str) -> bool {
    ["ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS", "mintty", "PuTTY", "VirtualConsoleClass"].iter().any(|c| c.eq_ignore_ascii_case(class))
}
