#!/usr/bin/env python3
"""启动真实服务走一遍：计数、去重、反馈、限流、后台鉴权、转义。"""
import base64, json, os, pathlib, socket, subprocess, sys, tempfile, time, urllib.error, urllib.request
tmp = pathlib.Path(tempfile.mkdtemp()); (tmp / "files").mkdir()
with socket.socket() as s: s.bind(("127.0.0.1", 0)); port = s.getsockname()[1]
p = subprocess.Popen([sys.executable, pathlib.Path(__file__).with_name("server.py")], env={**os.environ, "KB_DATA": str(tmp), "KB_ADMIN_PASSWORD": "test-password-123", "KB_PORT": str(port)})
class Stay(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *_): return None
opener = urllib.request.build_opener(Stay)
def go(path, body=None, ip="1.1.1.1", **h):
    r = urllib.request.Request(f"http://127.0.0.1:{port}{path}", body, {"User-Agent": "Mozilla/5.0", "X-Real-IP": ip, **{k.replace("_", "-"): v for k, v in h.items()}})
    try: a = opener.open(r, timeout=5)
    except urllib.error.HTTPError as e: a = e
    return a.status, a.read().decode(), a.headers
fb = lambda ip="1.1.1.1", h={}, **d: go("/feedback", json.dumps({"kind": "bug", "text": "粘贴没反应", **d}).encode(), ip, **h)
auth = {"Authorization": "Basic " + base64.b64encode(b"x:test-password-123").decode()}
try:
    for _ in range(50):
        try: go("/healthz"); break
        except OSError: time.sleep(.1)
    assert "安装包还在编译" in go("/")[1] and go("/download")[0] == 404
    for v in ("0.9.0", "0.10.0"): (tmp / "files" / f"KoyunKeyboard_Setup_v{v}.exe").write_bytes(b"MZ" * 9)
    (tmp / "files/guide").mkdir(); (tmp / "files/guide/1-login.webp").write_bytes(b"RIFF")
    assert "从拿到密钥" in go("/guide")[1] and go("/files/guide/1-login.webp")[0] == 200 and go("/files/guide/none.webp")[0] == 404 and go("/files/guide/..%2f..%2fsite.db")[0] == 404
    assert "版本 0.10.0" in go("/")[1] and "{{" not in go("/")[1]
    s, _, h = go("/download"); assert s == 302 and h["Location"] == "/files/KoyunKeyboard_Setup_v0.10.0.exe"
    go("/download"); go("/download", ip="2.2.2.2"); go("/download", User_Agent="Googlebot")
    assert go(h["Location"])[1] == "MZ" * 9 and go("/files/../site.db")[0] == 404
    assert fb(text="<script>alert(1)</script>", contact='"><img src=x>')[0] == 200
    assert fb(text="短")[0] == 400 and fb(kind="x")[0] == 400 and fb(text="长" * 4001)[0] == 400 and go("/feedback", b"[]")[0] == 400
    assert fb(website="spam", text="广告广告广告")[0] == 200 and fb(h={"Origin": "https://evil.example"})[0] == 403
    assert [fb(ip="3.3.3.3")[0] for _ in range(6)] == [200] * 5 + [429]
    assert go("/admin")[0] == 401 and go("/admin/state", b"id=1&state=done")[0] == 401
    s, b, _ = go("/admin", **auth); assert s == 200 and "<b>3</b>网站下载次数" in b and "<b>2</b>按天去重" in b and "<b>6</b>未处理反馈" in b and "<script>alert" not in b and "<img" not in b and "广告" not in b
    assert go("/admin/state", b"id=1&state=done", **auth)[0] == 303 and "<b>5</b>未处理反馈" in go("/admin", **auth)[1]
    bad = {"Authorization": "Basic " + base64.b64encode(b"x:no").decode()}
    assert [go("/admin", ip="9.9.9.9", **bad)[0] for _ in range(11)] == [401] * 10 + [429]
    raw = b"".join(f.read_bytes() for f in tmp.glob("site.db*")); assert b"1.1.1.1" not in raw and b"3.3.3.3" not in raw
    print("ALL OK")
finally: p.terminate()
