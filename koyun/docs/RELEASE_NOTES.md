测试版 0.2.2。支持 Windows 10 / 11 x64。装新版会直接覆盖旧版，设置、密钥和词库都保留。

**0.2.2 修好的**
- 用鼠标点浮窗下面的“填原文”，填进去的却是英文。现在“填译文”“填原文”“取消”是真按钮，指着时会高亮。

**0.2.1 修好的**
- 写到一半关掉翻译，中文会原样填进去，不再变成英文。
- 点原文那一行、按 `Shift+Enter` 都填原文，网速慢或手快时也一样。
- 切换窗口、输入框以后，浮窗跟着走；每个输入框各记各的，切回来那句还在。
- 按快捷键不会再弹出 0.1.0 的旧翻译窗口。

**改了的**
- 只有一个 Koyun 自己的设置窗口，打字和翻译都在里面，关掉就退出，不留在后台。
- 候选词默认横排。
- 去掉语音输入、“看懂外语”和用不到的组件，安装后小了很多。

安装包**没有代码签名**，Windows 会提示“未知发布者”，请核对同名 `.sha256`。翻译需要你自己的 OpenAI 兼容服务（例如 Sub2API）。

[使用说明](https://github.com/xiaofujie369/koyun-ai-keyboard/blob/main/koyun/docs/USAGE.md) · [隐私](https://github.com/xiaofujie369/koyun-ai-keyboard/blob/main/PRIVACY.md) · [还没验证的部分](https://github.com/xiaofujie369/koyun-ai-keyboard/blob/main/koyun/docs/TESTING.md)
