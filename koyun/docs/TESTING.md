# 测试情况

## 自动测试

| 范围 | 环境 | 内容 |
|---|---|---|
| `koyun-core` | Linux、Windows | 地址整理、SSE 任意切分、重试、取消、断流、截断、Key 不外泄、占位符、CSV、录音重采样 |
| `crates/speech/tests/recognize.rs` | 真模型、真录音、真运行库（Linux 和 Windows CI） | 中英混说能识别出文字，有中间结果，缺模型时报错不崩溃 |
| `tests/ui.mjs` | Chromium，替换进程间调用 | 输入法选词、过期译文、迟到结果、密码框、语音、反向翻译、设置 |
| `selftest.exe` | Wine、Windows | 真实窗口里的粘贴、逐字输入、剪贴板恢复、选区、密码框、凭据 |
| `tests/e2e-windows.mjs` | Windows | 真实面板从配置到填入的全流程，AI 服务是本机 HTTP 服务 |
| `install-smoke.ps1` | Windows Server 2025 | 静默安装、注册、TIP 激活、卸载干净 |
| `check_privacy.py` | Linux | 源码里没有连接上游服务器的路径 |

每次提交的结果见 [Actions](https://github.com/xiaofujie369/koyun-ai-keyboard/actions)。

## 没有验证

自动测试覆盖不到下面这些，需要真机：

- [ ] 输入法在 Windows 10 / 11 上实际打字：全拼、双拼、五笔、候选窗位置
- [ ] 微信、QQ、企业微信、钉钉、飞书、Telegram、WhatsApp、Discord、Slack、Teams、Line
- [ ] Chrome / Edge / Firefox 网页输入框，Word、Excel、Outlook
- [ ] 真实的 Sub2API 或 OpenAI 服务，以及译文质量
- [ ] 真实麦克风（识别本身已用真录音测过）
- [ ] 在线语音识别服务
- [ ] 多显示器、不同缩放比例、深色模式
- [ ] 与其他安全软件、剪贴板管理器共存

报告问题请附：Windows 版本、目标程序和版本、填入方式、面板上的提示。不要附 API Key 和聊天内容。
