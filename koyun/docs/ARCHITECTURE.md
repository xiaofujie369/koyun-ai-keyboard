# 架构

```
Koyun 输入法（水杉的 koyun 版本）
  TSF DLL（在每个程序里，C++）
    tsf/Koyun/DraftInput.cpp      “译”开着时，把要上屏的字留在草稿里；每个窗口各一份；处理 Enter、Esc、退格
        │ Aux 管道：草稿、光标位置        ▲ worker 管道：译文、开关状态
        ▼                                │
  Server（候选、词库，C++ + Rust）
    src/koyun/TranslateFloat.cpp  打字位置下面的浮窗：停顿后翻译，两行对照，取反色；快捷键
        │ 从自己的目录加载
        ▼
  koyun_translate.dll（koyun/translate/crates/ime）
  crates/core/                    提示词、词典保护、AI 客户端、设置与历史（无平台依赖）
        ▲
KoyunTranslate.exe（koyun/translate）  设置窗口，只在打开时运行（Tauri）
  src/ src-tauri/ crates/platform/
```

**翻译在输入法里怎么做。** TIP 里所有上屏路径最后都经过 `Composition.cpp` 的几个函数，在那里转进草稿，应用就收不到原文，焦点和光标也不动。译文带着草稿的版本号回来，版本对不上就丢掉，所以迟到的旧译文不会填进去。“译”关着时这些函数按原样执行。

**怎样保证只填译文、不误发。** 有草稿时 Enter 归输入法，按住不放的重复 Enter 也不交给应用；草稿空了，Enter 才照常交给应用。输入法从不自己发送 Enter。

**切换焦点。** 焦点一变，TIP 把当前草稿按输入框存起来，换上新输入框自己的草稿，重新量光标位置后告诉 Server；新输入框没有草稿就让浮窗收起。

**设置怎么生效。** 翻译设置是 `%APPDATA%\Koyun\Translate\settings.json`，设置窗口存好后给 Server 的浮窗发一条消息，Server 重读并重新注册快捷键。打字设置由上游的 `msime_host_api` 读写（带版本号，冲突会重试），我们只写界面。

**与上游的关系。** 第一个提交是原样导入的水杉 `windows-v0.9.0`。`koyun` 版本有自己的 CLSID、管道、目录、注册表键和计划任务，可以与水杉同时安装。合并上游新版本：在导入提交上更新源码，再把 Koyun 的提交变基过去，运行 `koyun/tools/check_privacy.py` 和 `scripts/test-editions.py`。
