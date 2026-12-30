#!/usr/bin/env python3
"""产品页、下载计数和问题反馈。只用标准库，放在反向代理后面，只监听本机。

不保存 IP：下载只按“日期 + 版本”累加，当日去重和限流用的 IP 摘要只在内存里，隔天作废。
环境变量：KB_DATA 数据目录，KB_FILES 安装包目录，KB_ADMIN_PASSWORD 后台密码（至少 12 位），KB_PORT。
"""
import base64, collections, hashlib, hmac, html, http.server, json, os, pathlib, re, secrets, shutil, sqlite3, threading, time, urllib.parse

HERE = pathlib.Path(__file__).resolve().parent
DATA = pathlib.Path(os.environ.get("KB_DATA", HERE / "data")); DATA.mkdir(parents=True, exist_ok=True)
FILES = pathlib.Path(os.environ.get("KB_FILES", DATA / "files")); FILES.mkdir(parents=True, exist_ok=True)
PASSWORD = os.environ.get("KB_ADMIN_PASSWORD", "")
if len(PASSWORD) < 12: raise SystemExit("请设置 KB_ADMIN_PASSWORD，至少 12 位")
REPO = "https://github.com/xiaofujie369/koyun-ai-keyboard"
KINDS = {"bug": "出错了", "app": "某个软件里填不进去", "voice": "语音识别", "ime": "打字和选词", "idea": "建议"}
STATES = {"new": "未处理", "doing": "处理中", "done": "已解决"}
LIMITS = {"text": 4000, "app": 80, "windows": 80, "version": 40, "contact": 120}

lock = threading.Lock()
db = sqlite3.connect(DATA / "site.db", check_same_thread=False)
db.executescript("""pragma journal_mode=wal;
create table if not exists downloads(day text, version text, total integer not null, uniq integer not null, primary key(day, version));
create table if not exists feedback(id integer primary key, time integer not null, kind text not null, text text not null, app text, windows text, version text, contact text, state text not null default 'new');""")

salt, today, seen, hits = secrets.token_bytes(16), "", set(), collections.defaultdict(list)
def visitor(ip):
    """当天有效的匿名标记。每天换盐并清空，不落盘。须持锁调用。"""
    global salt, today
    day = time.strftime("%Y-%m-%d")
    if day != today: today, salt = day, secrets.token_bytes(16); seen.clear(); hits.clear()
    return hashlib.sha256(salt + ip.encode()).digest()[:12]

def latest():
    """目录里版本号最大的安装包；还没有发布时返回 None。"""
    found = [(tuple(map(int, m[1].split("."))), m[1], p) for p in FILES.glob("KoyunKeyboard_Setup_v*.exe") if (m := re.fullmatch(r"KoyunKeyboard_Setup_v(\d+\.\d+\.\d+)\.exe", p.name))]
    if not found: return None
    _, version, p = max(found)
    digest = p.with_name(p.name + ".sha256")
    return version, p, digest.read_text().split()[0] if digest.exists() else ""

def page():
    body, r = (HERE / "index.html").read_text("utf-8"), latest()
    if r:
        version, p, digest = r
        button = '<a class="get" href="/download" rel="nofollow">下载 Windows 版</a>'
        facts = f"版本 {version} 测试版，{p.stat().st_size / 1e6:.0f} MB，Windows 10 / 11 64 位"
        check = f"<p>SHA-256：<code>{html.escape(digest)}</code></p>" if digest else ""
    else:
        button, facts, check = '<a class="get" href="#feedback">安装包还在编译，稍后开放</a>', "Windows 10 / 11 64 位", ""
    kinds = "".join(f'<option value="{k}">{v}</option>' for k, v in KINDS.items())
    for k, v in {"button": button, "facts": facts, "check": check, "kinds": kinds, "version": r[0] if r else ""}.items(): body = body.replace("{{%s}}" % k, v)
    return body

def admin():
    e = lambda v: html.escape(str(v or ""))
    with lock:
        total, uniq = db.execute("select coalesce(sum(total),0), coalesce(sum(uniq),0) from downloads").fetchone()
        days = db.execute("select day, sum(total), sum(uniq) from downloads group by day order by day desc limit 30").fetchall()
        rows = db.execute("select id, time, kind, text, app, windows, version, contact, state from feedback order by state='done', id desc limit 500").fetchall()
        n = dict(db.execute("select state, count(*) from feedback group by state"))
    top = max([d[1] for d in days], default=1)
    bars = "".join(f"<tr><td>{d}<td class=n>{t}<td class=n>{u}<td class=b><i style='width:{t * 100 / top:.0f}%'></i>" for d, t, u in days) or "<tr><td colspan=4>还没有下载记录"
    items = "".join(f"""<article class={s}><header><b>{KINDS.get(k, k)}</b><span>{time.strftime('%m-%d %H:%M', time.localtime(t))}</span><span>{e(a)}</span><span>{e(w)}</span><span>{e(v)}</span><span>{e(c)}</span></header><p>{e(x)}</p>
<form method=post action=/admin/state><input type=hidden name=id value={i}><select name=state aria-label=状态>{''.join(f'<option value={q} {"selected" if q == s else ""}>{l}</option>' for q, l in STATES.items())}</select><button>更新</button></form></article>""" for i, t, k, x, a, w, v, c, s in rows) or "<p>还没有反馈。</p>"
    return f"""<!doctype html><html lang=zh-CN><meta charset=utf-8><meta name=viewport content="width=device-width"><meta name=robots content=noindex><title>Koyun 键盘后台</title><style>
:root{{color-scheme:light dark}}body{{font:15px/1.6 "Segoe UI","Microsoft YaHei",sans-serif;max-width:920px;margin:24px auto;padding:0 16px}}h1{{font-size:22px}}h2{{font-size:17px;margin-top:32px}}table{{border-collapse:collapse;width:100%}}td,th{{padding:4px 12px 4px 0;text-align:left;white-space:nowrap}}.n{{text-align:right}}.b{{width:60%}}.b i{{display:block;height:12px;background:#1d6b4a}}
.sum{{display:flex;gap:32px;flex-wrap:wrap}}.sum b{{display:block;font-size:30px;line-height:1.2}}article{{border-top:1px solid #8886;padding:12px 0}}article.done{{opacity:.55}}article header{{display:flex;gap:14px;flex-wrap:wrap;font-size:13px}}article p{{white-space:pre-wrap;overflow-wrap:anywhere;margin:6px 0}}</style>
<h1>Koyun 键盘后台</h1><div class=sum><div><b>{total}</b>网站下载次数</div><div><b>{uniq}</b>按天去重</div><div><b id=gh>…</b>GitHub 下载次数</div><div><b>{n.get('new', 0)}</b>未处理反馈</div></div>
<h2>反馈</h2>{items}<h2>最近 30 天下载</h2><table><tr><th>日期<th class=n>次数<th class=n>去重<th></tr>{bars}</table>
<script>fetch("https://api.github.com/repos/xiaofujie369/koyun-ai-keyboard/releases").then(r=>r.ok?r.json():Promise.reject()).then(l=>{{gh.textContent=l.flatMap(r=>r.assets).filter(a=>a.name.endsWith(".exe")).reduce((n,a)=>n+a.download_count,0)}},()=>{{gh.textContent="读不到"}})</script>"""

class Handler(http.server.BaseHTTPRequestHandler):
    server_version, sys_version, protocol_version, timeout = "koyun", "", "HTTP/1.1", 30
    def log_message(self, *_): pass
    def ip(self): return self.headers.get("X-Real-IP") or self.client_address[0]
    def send(self, code, body, kind="text/html; charset=utf-8", **headers):
        b = body.encode() if isinstance(body, str) else body
        self.send_response(code)
        for k, v in {"Content-Type": kind, "Content-Length": len(b), "X-Content-Type-Options": "nosniff", "X-Frame-Options": "DENY", "Referrer-Policy": "same-origin", **{k.replace("_", "-"): v for k, v in headers.items()}}.items(): self.send_header(k, str(v))
        self.end_headers()
        if self.command != "HEAD": self.wfile.write(b)
    def allowed(self):
        """后台登录。每个来源 10 分钟最多错 10 次。"""
        with lock:
            who, now = b"a" + visitor(self.ip()), time.time()
            hits[who] = [t for t in hits[who] if t > now - 600]
            if len(hits[who]) >= 10: self.send(429, "尝试次数过多，请稍后再试", "text/plain; charset=utf-8"); return False
        auth = self.headers.get("Authorization", "")
        try: given = base64.b64decode(auth[6:]).decode().partition(":")[2] if auth.startswith("Basic ") else ""
        except ValueError: given = ""
        if hmac.compare_digest(given.encode(), PASSWORD.encode()): return True
        if auth:
            with lock: hits[who].append(now)
        self.send(401, "需要登录", "text/plain; charset=utf-8", WWW_Authenticate='Basic realm="koyun"'); return False
    def do_HEAD(self): self.do_GET()
    def do_GET(self):
        path = urllib.parse.urlsplit(self.path).path
        if path == "/": return self.send(200, page(), Cache_Control="no-cache", Content_Security_Policy="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; form-action 'self'; base-uri 'none'")
        if path == "/guide": return self.send(200, (HERE / "guide.html").read_text("utf-8"), Cache_Control="no-cache", Content_Security_Policy="default-src 'none'; style-src 'unsafe-inline'; img-src 'self' data:; media-src 'self'; base-uri 'none'")
        if path == "/healthz": return self.send(200, "ok", "text/plain")
        if path == "/robots.txt": return self.send(200, "User-agent: *\nDisallow: /download\nDisallow: /files/\nAllow: /files/guide/\nDisallow: /admin\n", "text/plain")
        if path == "/admin": return self.send(200, admin(), Cache_Control="no-store") if self.allowed() else None
        r = latest()
        if path == "/download" and r:
            if self.command == "GET" and not re.search(r"bot|spider|crawl|preview|curl|python|monitor", self.headers.get("User-Agent", "bot"), re.I):
                with lock:
                    who = (visitor(self.ip()), r[0]); fresh = who not in seen; seen.add(who)
                    db.execute("insert into downloads values(?,?,1,?) on conflict do update set total=total+1, uniq=uniq+excluded.uniq", (today, r[0], int(fresh))); db.commit()
            return self.send(302, "", Location=f"/files/{r[1].name}", Cache_Control="no-store")
        # 线上由 Caddy 直接发文件（支持断点续传），这里只在本地调试时用到。
        if r and path in (f"/files/{r[1].name}", f"/files/{r[1].name}.sha256"):
            with open(FILES / path[7:], "rb") as f:
                self.send_response(200); self.send_header("Content-Type", "application/octet-stream"); self.send_header("Content-Length", str(os.fstat(f.fileno()).st_size)); self.end_headers()
                if self.command != "HEAD": shutil.copyfileobj(f, self.wfile)
            return
        if (m := re.fullmatch(r"/files/(guide/[\w-]+\.(webp|mp4))", path)) and (FILES / m[1]).is_file(): return self.send(200, (FILES / m[1]).read_bytes(), {"webp": "image/webp", "mp4": "video/mp4"}[m[2]])
        self.send(404, "没有这个页面", "text/plain; charset=utf-8")
    def do_POST(self):
        try: size = int(self.headers.get("Content-Length", ""))
        except ValueError: size = -1
        if not 0 <= size <= 40_000: self.close_connection = True; return self.send(413, '{"error":"内容太长"}', "application/json")
        raw = self.rfile.read(size)
        # 浏览器会带 Origin；跨站提交一律拒绝。
        origin = self.headers.get("Origin")
        if origin and urllib.parse.urlsplit(origin).netloc != self.headers.get("Host"): return self.send(403, '{"error":"来源不对"}', "application/json")
        if self.path == "/feedback":
            say = lambda code, **o: self.send(code, json.dumps(o, ensure_ascii=False), "application/json")
            try: d = json.loads(raw); d = {k: str(d.get(k) or "").strip() for k in ("kind", "website", *LIMITS)}
            except (ValueError, AttributeError): return say(400, error="格式不对")
            if d["website"]: return say(200, ok=True)  # 蜜罐
            if d["kind"] not in KINDS or len(d["text"]) < 5: return say(400, error="请选择类型，并至少写 5 个字")
            if any(len(d[k]) > n for k, n in LIMITS.items()): return say(400, error="内容太长，请精简一些")
            with lock:
                who, now = b"f" + visitor(self.ip()), time.time()
                hits[who] = [t for t in hits[who] if t > now - 3600]
                if len(hits[who]) >= 5: return say(429, error="提交太频繁，请一小时后再试")
                hits[who].append(now)
                db.execute("insert into feedback(time,kind,text,app,windows,version,contact) values(?,?,?,?,?,?,?)", (int(now), d["kind"], d["text"], d["app"], d["windows"], d["version"], d["contact"])); db.commit()
            return say(200, ok=True)
        if self.path == "/admin/state":
            if not self.allowed(): return
            f = urllib.parse.parse_qs(raw.decode("utf-8", "replace")); state, i = f.get("state", [""])[0], f.get("id", [""])[0]
            if state in STATES and i.isdigit():
                with lock: db.execute("update feedback set state=? where id=?", (state, int(i))); db.commit()
            return self.send(303, "", Location="/admin")
        self.send(404, "没有这个页面", "text/plain; charset=utf-8")

if __name__ == "__main__":
    http.server.ThreadingHTTPServer(("127.0.0.1", int(os.environ.get("KB_PORT", "18995"))), Handler).serve_forever()
