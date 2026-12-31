# 架构

```
Koyun 输入法（水杉的 koyun 版本）
  TSF DLL（在每个程序里，C++）
    tsf/Koyun/DraftInput.cpp      “译”开着时，把要上屏的字留在草稿里；处理 Enter、Esc、退格
        │ Aux 管道：草稿、光标位置        ▲ worker 管道：译文、开关状态
        ▼                                │
  Server（候选、词库，C++ + Rust）
    src/koyun/TranslateFloat.cpp  打字位置下面的浮窗：停顿后翻译，两行对照，取反色
        │ 从自己的目录加载
        ▼
  koyun_translate.dll（koyun/translate/crates/ime）
  crates/core/                    提示词、词典保护、AI 客户端、设置与历史（无平台依赖）
        ▲
KoyunTranslate.exe（koyun/translate）  设置窗口、看懂外语；别的输入法下的备用面板
  src/ src-tauri/ crates/platform/
```

**翻译在输入法里怎么做。** TIP 里所有上屏路径最后都经过 `Composition.cpp` 的几个函数，在那里转进草稿，应用就收不到原文，焦点和光标也不动。译文带着草稿的版本号回来，版本对不上就丢掉，所以迟到的旧译文不会填进去。“译”关着时这些函数按原样执行。

**怎样保证只填译文、不误发。** 有草稿时 Enter 归输入法，按住不放的重复 Enter 也不交给应用；草稿空了，Enter 才照常交给应用。输入法从不自己发送 Enter。

**面板的填入方式。** 按下快捷键时记住窗口、输入框和进程；确认后等按键松开，切回去，核对前台窗口和进程，再检查一次是不是密码框，然后粘贴。译文用延迟渲染放进剪贴板，目标程序真正读取时系统会通知我们，之后恢复原剪贴板；期间用户复制了别的内容就不恢复。

**与上游的关系。** 第一个提交是原样导入的水杉 `windows-v0.9.0`。`koyun` 版本有自己的 CLSID、管道、目录、注册表键和计划任务，可以与水杉同时安装。合并上游新版本：在导入提交上更新源码，再把 Koyun 的提交变基过去，运行 `koyun/tools/check_privacy.py` 和 `scripts/test-editions.py`。
