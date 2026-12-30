# Koyun AI Keyboard

产品页和反馈：https://ime.shy521.com

用自己的语言打字或说话，AI 翻译后只把**译文**放进聊天框。Windows 10 / 11，GPL-3.0。

一个安装包，两个部分：

| 部分 | 做什么 | 联网 |
|---|---|---|
| **Koyun 输入法** | 完整的中文输入法：全拼、双拼、五笔、注音等，切词、候选、词频学习都在本机 | 默认不联网发送输入内容 |
| **Koyun 翻译面板** | 按 `Ctrl+Alt+Space` 呼出，原文与译文上下对照，确认后只把译文填进原来的输入框 | 只在你翻译时，发给**你自己配置的** AI 服务 |

不注册账号，没有使用统计，没有 Koyun 服务器。面板**不会替你按发送键**。

## 使用

1. 在 [Releases](https://github.com/xiaofujie369/koyun-ai-keyboard/releases) 下载 `KoyunKeyboard_Setup_v*.exe` 安装。安装包目前没有代码签名，Windows 会提示“未知发布者”，请核对同名 `.sha256`。
2. 按 `Win+Space` 切换到“Koyun 输入法”。
3. 打开“Koyun 翻译输入 → 设置 → AI 服务”，填 Sub2API 或任何 OpenAI 兼容服务的地址、API Key 和模型，点“测试”。
4. 在任意聊天框里按 `Ctrl+Alt+Space`，输入，`Ctrl+Enter` 翻译，再按一次 `Ctrl+Enter` 填入。

更多：[API 配置](koyun/docs/API.md) · [使用说明](koyun/docs/USAGE.md) · [隐私](PRIVACY.md) · [架构](koyun/docs/ARCHITECTURE.md) · [测试情况](koyun/docs/TESTING.md) · [路线图](koyun/docs/ROADMAP.md)

## 来源

输入法部分基于 [水杉输入法 MSIME](https://github.com/metasequoiaime/msime)（GPL-3.0）修改，感谢原作者。原项目说明保留在 [docs/upstream](docs/upstream)，改动范围见 [NOTICE](NOTICE) 和提交历史。本项目与上游没有隶属关系，问题请提到本仓库。
