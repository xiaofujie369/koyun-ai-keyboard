#!/usr/bin/env python3
"""源码层面的隐私门禁：上游服务器只能剩在注释、测试和不可达常量里。"""
import pathlib, re, sys
R = pathlib.Path(__file__).resolve().parents[2]
bad = []
def need(path, text):
    if text not in (R / path).read_text("utf-8-sig"): bad.append(f"{path}: 缺少 {text!r}")
need("crates/client-services/src/account/client.rs", "if !allow_http_loopback {\n            return Err(AccountError::Unavailable);")
need("crates/client-providers/src/resource_packs.rs", "pub const PROJECT_MIRRORS: &[&str] = &[];")
need("platforms/windows/src/entrypoints/server_main.cpp", "false && !telemetry_directory.empty()")
need("platforms/windows/src/entrypoints/server_main.cpp", "false && production && !account.empty()")
need("platforms/windows/src/system/TelemetryConsent.h", "(void)preferences;\n  return false;")
allowed = {"crates/client-services/src/account.rs"}  # 常量本身；入口已拒绝
for base, exts in (("crates", {".rs"}), ("platforms/windows/src", {".cpp", ".h"}), ("platforms/windows/tsf", {".cpp", ".h"}), ("platforms/windows/settings", {".cpp", ".h"})):
    for f in (R / base).rglob("*"):
        rel = f.relative_to(R).as_posix()
        if f.suffix not in exts or "test" in rel or "win7" in rel or rel in allowed: continue
        body = f.read_text("utf-8-sig").split("#[cfg(test)]\nmod tests")[0]
        for n, line in enumerate(body.splitlines(), 1):
            code = re.sub(r'(?<!:)//.*', "", line)
            if "MACOS_VOICE" in body and "只在 macOS 使用" in line: continue
            if re.search(r"https?://([a-z0-9-]+\.)*msime\.app|github\.com/(repos/)?metasequoiaime/msime/(releases|issues)", code): bad.append(f"{rel}:{n}: {line.strip()[:140]}")
print("\n".join(bad) or "ok: 没有指向上游服务器的代码路径"); sys.exit(bool(bad))
