# 产品页

产品介绍、下载计数、问题反馈，只用 Python 标准库。`python3 test.py` 会启动真实服务测一遍。

```
KB_DATA=/var/lib/koyun-kb KB_ADMIN_PASSWORD=<至少 12 位> KB_PORT=18995 python3 server.py
```

- 安装包放进 `$KB_DATA/files/KoyunKeyboard_Setup_vX.Y.Z.exe`（旁边放同名 `.sha256`），页面自动显示最大的版本；没有安装包时显示“稍后开放”。
- 前面放 nginx：`/` 反代到本机端口并设置 `X-Real-IP`，`/files/` 直接发 `$KB_DATA/files/`（支持断点续传）。
- 后台在 `/admin`，用户名随意。能看网站和 GitHub 的下载次数，处理反馈。
- 不保存 IP。
