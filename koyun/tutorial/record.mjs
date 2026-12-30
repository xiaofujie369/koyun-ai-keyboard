// 录教程：真实中转站网页 + 真实面板界面 + 真实翻译。密钥只在内存里，录完就删。
// node record.mjs <工作目录>，需要 state.json（可选）、wav/（voice.py 生成）、Xvfb 和 ffmpeg。
import { createRequire } from "node:module"; import { execFileSync, spawn } from "node:child_process"; import fs from "node:fs"; import http from "node:http"; import path from "node:path"; import readline from "node:readline";
const { chromium } = createRequire(process.env.PLAYWRIGHT_FROM ?? import.meta.url)("playwright-core");
const here = import.meta.dirname, W = path.resolve(process.argv[2]), SITE = "https://gpt.koyun520.com", MAIL = process.env.DEMO_MAIL, app = path.join(here, "../translate");
const lines = JSON.parse(fs.readFileSync(path.join(here, "lines.json"), "utf8")), wait = (ms) => new Promise((r) => setTimeout(r, ms));
const dur = Object.fromEntries(lines.map(([k]) => [k, +execFileSync("ffprobe", ["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", `${W}/wav/${k}.wav`], { encoding: "utf8" })]));
const server = http.createServer((q, r) => { const u = new URL(q.url, "http://x").pathname, f = u === "/stage.html" ? path.join(here, "stage.html") : path.join(app, "dist", u); fs.readFile(f, (e, b) => { r.writeHead(e ? 404 : 200, { "content-type": { ".html": "text/html; charset=utf-8", ".js": "text/javascript", ".css": "text/css" }[path.extname(f)] ?? "" }); r.end(b); }); }).listen(0);
await wait(100); const local = `http://127.0.0.1:${server.address().port}/stage.html`;

// ---- 面板后台：设置在内存里，联网走产品自己的 Rust 代码
const bridge = spawn(path.join(app, "target/debug/examples/bridge"), { stdio: ["pipe", "pipe", "inherit"] }), waiting = new Map(); let seq = 0, KEY = "";
readline.createInterface({ input: bridge.stdout }).on("line", (l) => { const m = JSON.parse(l), w = waiting.get(m.id); if ("partial" in m) return w?.part?.(m.partial); waiting.delete(m.id); m.err ? w.no(m.err) : w.yes(m.ok); });
const ask = (req, part) => new Promise((yes, no) => { const id = `r${++seq}`; waiting.set(id, { yes, no, part }); bridge.stdin.write(`${JSON.stringify({ ...req, id, key: KEY })}\n`); });
const none = { provider: "", model: "" };
let S = { schema: 1, providers: [], routes: { translate: none, premium: none, writing: none, asr: none, fallback: none }, voice_engine: "local", voice_model: "", target_lang: "en", reverse_lang: "zh-CN", tone: "natural", custom_prompt: "", realtime: false, insert_mode: "paste", hotkeys: { input: "Ctrl+Alt+Space", reverse: "Ctrl+Alt+T", voice: "Ctrl+Alt+Y" }, paused: false, theme: "light", opacity: 100, history_enabled: false, app_rules: [], glossary: [], panel_position: null };
const endpoint = (r) => ({ url: S.providers.find((p) => p.id === r.provider)?.base_url, model: r.model });
async function backend({ frame, page }, cmd, a) {
  const all = (n, p) => Promise.all(page.frames().slice(1).map((f) => f.evaluate(([n, p]) => window.fire?.(n, p), [n, p]).catch(() => {})));
  const el = (id, f, v) => page.evaluate(([id, f, v]) => { const e = document.getElementById(id); if (f === "h") e.style.height = `${v}px`; else e.hidden = v; }, [id, f, v]);
  const view = new URL(frame.url()).searchParams.get("view");
  switch (cmd) {
    case "bootstrap": return { settings: S, keys: KEY ? S.providers.map((p) => p.id) : [], languages: [["en", "英语"], ["ja", "日语"], ["ru", "俄语"], ["zh-CN", "简体中文"]], tones: [["natural", "自然"], ["business", "商务"]], hotkey_errors: [], version: "0.1.0" };
    case "save_settings": S = a.settings; for (const p of S.providers) if (!/\/v1$/.test(p.base_url)) p.base_url = `${p.base_url.replace(/\/+$/, "")}/v1`; setTimeout(() => all("settings"), 50); return;
    case "set_key": KEY = a.key; setTimeout(() => all("settings"), 50); return;
    case "list_models": return ask({ cmd: "models", url: S.providers[0].base_url });
    case "test_model": { const t = Date.now(); const x = await ask({ cmd: "chat", ...endpoint({ provider: a.provider, model: a.model }), kind: "translate", text: "你好，很高兴认识你。", to: "en", tone: "natural" }); return `${((Date.now() - t) / 1000).toFixed(1)} 秒：${x}`; }
    case "translate": return { text: await ask({ cmd: "chat", ...endpoint(S.routes.translate), kind: a.req.kind, text: a.req.text, to: a.req.target_lang, tone: a.req.tone }, (t) => void frame.evaluate(([id, t]) => window.push(id, t), [a.channel, t]).catch(() => {})), model: S.routes.translate.model, missing: [] };
    case "insert": await el("input", "hidden", true); await page.evaluate((t) => { const m = document.getElementById("msg"); m.value = t; m.focus(); }, a.text); return { confirmed: true };
    case "resize": return el(view, "h", a.height);
    case "hide": return el(view, "hidden", true);
    default: return null;
  }
}
const inject = () => {
  const cbs = {}, ev = {}; let n = 0;
  window.fire = (name, payload) => (ev[name] ?? []).forEach((id) => cbs[id]?.({ event: name, id, payload })); const idx = {}; window.push = (id, message) => cbs[id]?.({ index: (idx[id] = (idx[id] ?? -1) + 1), message });
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__TAURI_INTERNALS__ = { metadata: { currentWindow: { label: "x" }, currentWebview: { label: "x", windowLabel: "x" } }, transformCallback(f) { const id = ++n; cbs[id] = f; return id; }, unregisterCallback(id) { delete cbs[id]; },
    invoke(cmd, a) { if (cmd === "plugin:event|listen") { (ev[a.event] ??= []).push(a.handler); return Promise.resolve(a.handler); } if (cmd.startsWith("plugin:")) return Promise.resolve(); return window.backend(cmd, { ...JSON.parse(JSON.stringify(a ?? {})), channel: a?.onText?.id }); } };
};
// ---- 画出来的鼠标
const cursor = () => { if (window.top !== window) return; const add = () => { if (document.getElementById("kbcur")) return; const c = document.createElement("div"); c.id = "kbcur"; c.innerHTML = '<svg width="30" height="34" viewBox="0 0 20 23"><path d="M2 1v17l4.5-4 3 7 3.2-1.4-3-6.8H16z" fill="#111" stroke="#fff" stroke-width="1.6"/></svg>'; Object.assign(c.style, { position: "fixed", left: "640px", top: "600px", zIndex: 2147483647, pointerEvents: "none", transition: "left .55s ease,top .55s ease" }); (document.body ?? document.documentElement).append(c); }; addEventListener("DOMContentLoaded", add); new MutationObserver(add).observe(document, { childList: true, subtree: true }); };

// 关掉浏览器自己的弹窗，免得挡住画面。
const profile = fs.mkdtempSync(`${W}/profile-`); fs.mkdirSync(`${profile}/Default`); fs.writeFileSync(`${profile}/Default/Preferences`, JSON.stringify({ translate: { enabled: false }, credentials_enable_service: false, profile: { password_manager_enabled: false } }));
const ctx = await chromium.launchPersistentContext(profile, { headless: false, viewport: { width: 1280, height: 720 }, locale: "zh-CN", colorScheme: "light", permissions: ["clipboard-read", "clipboard-write"], ignoreDefaultArgs: ["--enable-automation"], args: ["--disable-features=Translate", "--window-size=1280,900", "--window-position=0,0", "--hide-scrollbars", "--disable-infobars"] });
await ctx.exposeBinding("backend", backend); await ctx.addInitScript(inject); await ctx.addInitScript(cursor);
const p = ctx.pages()[0] ?? await ctx.newPage(); p.setDefaultTimeout(15000); let at = { x: 640, y: 400 };
const place = (x, y) => p.evaluate(([x, y]) => { const c = document.getElementById("kbcur"); if (c) { c.style.left = `${x}px`; c.style.top = `${y}px`; } }, [x, y]).catch(() => {});
async function go(l) { await l.scrollIntoViewIfNeeded(); const b = await l.boundingBox(); at = { x: b.x + Math.min(b.width / 2, 260), y: b.y + b.height / 2 }; await place(at.x, at.y); await wait(700); }
const click = async (l) => { await go(l); await p.evaluate(([x, y]) => { const r = document.createElement("div"); Object.assign(r.style, { position: "fixed", left: `${x - 22}px`, top: `${y - 22}px`, width: "44px", height: "44px", borderRadius: "50%", border: "4px solid #e4572e", zIndex: 2147483646, pointerEvents: "none" }); document.body.append(r); r.animate([{ transform: "scale(.4)", opacity: 1 }, { transform: "scale(1.3)", opacity: 0 }], 600).onfinish = () => r.remove(); }, [at.x, at.y]); await p.mouse.click(at.x, at.y); await wait(350); };
const type = async (text, ms = 45) => { for (const ch of text) { await p.keyboard.insertText(ch); await wait(ms); } };
const keys = (t) => p.evaluate((t) => { const k = document.getElementById("key"); k.hidden = !t; k.textContent = t ?? ""; }, t);
const snap = async (n) => { await p.evaluate(() => { const c = document.getElementById("kbcur"); if (c) c.style.visibility = "hidden"; }); await p.screenshot({ path: `${W}/img/${n}.png` }); await p.evaluate(() => { const c = document.getElementById("kbcur"); if (c) c.style.visibility = ""; }); };
const card = async (...a) => { await p.goto(local); await p.evaluate((a) => card(...a), a); };
fs.mkdirSync(`${W}/img`, { recursive: true });
await card("Koyun 翻译键盘", "新手教程：拿密钥、填密钥、开始翻译"); await wait(1500);

// 只录网页部分，不录标签栏和地址栏。
const shot = execFileSync("ffmpeg", ["-loglevel", "error", "-f", "x11grab", "-draw_mouse", "0", "-video_size", "1280x900", "-i", process.env.DISPLAY, "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"], { maxBuffer: 1e7 });
const green = (y) => { const i = (y * 1280 + 640) * 3; return Math.abs(shot[i] - 0x1d) + Math.abs(shot[i + 1] - 0x6b) + Math.abs(shot[i + 2] - 0x4a) < 12; };
let top = 0; while (top < 180 && !green(top)) top++; if (!green(top) || !green(top + 719) || green(top + 725)) throw new Error(`找不到网页边界 ${top}`); console.log("网页从第几行开始", top);
const rec = spawn("ffmpeg", ["-y", "-loglevel", "error", "-f", "x11grab", "-draw_mouse", "0", "-framerate", "25", "-video_size", "1280x720", "-i", `${process.env.DISPLAY}+0,${top}`, "-c:v", "libx264", "-preset", "ultrafast", "-crf", "14", `${W}/raw.mkv`], { stdio: ["pipe", "inherit", "inherit"] });
await wait(1200); const t0 = Date.now() - 1000, marks = [];
/** 开始念一句，同时做动作；念完且做完才进下一句。 */
async function step(key, act = async () => {}) { marks.push({ key, at: (Date.now() - t0) / 1000 }); console.log(key); await Promise.all([wait(dur[key] * 1000 + 500), act()]); }

await step("intro");
await p.goto(`${SITE}/login`); await p.getByPlaceholder("请输入邮箱").waitFor(); let asked = 0;
await step("mail", async () => { await click(p.getByPlaceholder("请输入邮箱")); await type(MAIL, 60); asked = Date.now() / 1000; await snap("1-login"); await click(p.getByRole("button", { name: "发送验证码" })); });
await step("code", async () => { const c = execFileSync("python3", ["-I", `${W}/code.py`, String(asked)], { encoding: "utf8" }).trim(); const box = p.getByPlaceholder("6 位验证码"); await box.evaluate((e) => { e.style.filter = "blur(6px)"; }); await click(box); await type(c, 120); await click(p.getByRole("button", { name: "登录", exact: true })); await p.waitForURL(/dashboard/); });
await wait(1500);
await step("money", async () => { await snap("2-balance"); await go(p.getByText("$10.00").first().or(p.locator("header").getByText(/^\$/).first()).first()); await wait(1500); await go(p.getByRole("link", { name: "充值/订阅" })); });
const add = p.getByRole("button", { name: "创建密钥" }).first();
// 上次录制留下的演示密钥先删掉（同一个演示账号自己的）。
await step("keys", async () => { await click(p.getByRole("link", { name: "API 密钥" }).first()); await add.waitFor(); await wait(900); await snap("3-keys"); await click(add); });
const d = p.getByRole("dialog").last();
await step("vendor", async () => { await click(d.getByPlaceholder("我的 API 密钥")); await type("翻译键盘", 120); await wait(1200); await click(d.getByText("OpenAI", { exact: true })); await wait(300); await snap("4-vendor"); });
await step("group", async () => { await click(d.getByText("选择分组").last()); await wait(500); await snap("5-group"); await click(p.locator("[role=option]").first()); });
await step("quota", async () => { await click(d.getByPlaceholder("输入 USD 额度限制")); await type("2"); });
await step("create", async () => { await click(d.getByRole("button", { name: "创建", exact: true })); await p.getByTitle("复制到剪贴板").first().waitFor(); });
await step("copy", async () => { await wait(600); await go(p.getByTitle("复制到剪贴板").first()); await snap("6-copy"); await click(p.getByTitle("复制到剪贴板").first()); });
const copied = (await p.evaluate(() => navigator.clipboard.readText())).trim(); if (!/^sk-\S{20,}$/.test(copied)) throw new Error("没有复制到密钥"); await ctx.storageState({ path: `${W}/state.json` });

await p.goto(local); await p.evaluate(() => { card(); document.getElementById("chat").hidden = true; document.getElementById("set").hidden = false; }); const s = p.frameLocator("#settings"); await s.locator("nav").waitFor();
await step("add", async () => { await click(s.getByRole("button", { name: "AI 服务" })); await wait(500); await click(s.getByRole("button", { name: "添加 Sub2API" })); });
await step("url", async () => { await click(s.getByLabel("服务地址")); await type("https://gptapi.koyun520.com", 50); });
await step("paste", async () => { await click(s.getByLabel(/API Key/)); await p.keyboard.insertText(copied); await wait(900); await snap("7-paste"); await click(s.getByRole("button", { name: "保存并读取模型" })); await s.getByText("连接正常").waitFor(); });
await step("model", async () => { await snap("8-ok"); await wait(1800); await click(s.getByRole("combobox", { name: "翻译模型", exact: true })); await s.locator("[role=listbox] [role=option]").first().waitFor(); await wait(900); await snap("9-model"); await click(s.locator("[role=listbox] [role=option]").first()); });
await step("test", async () => { await click(s.getByRole("button", { name: "测试翻译模型" })); await s.getByText(/\d 秒：/).waitFor(); await snap("10-test"); await wait(900); const save = s.getByRole("button", { name: "保存", exact: true }); if (await save.count()) await click(save); });

await p.evaluate(() => { document.getElementById("set").hidden = true; document.getElementById("chat").hidden = false; });
const show = (id, payload) => p.evaluate((id) => { document.getElementById(id).hidden = false; }, id).then(() => p.frames().find((f) => f.url().includes(`view=${id}`)).evaluate((x) => window.fire("open", x), payload));
const i = p.frameLocator("#input"), T = { app: "聊天软件.exe", voice: false, password: false, elevated: false, disabled: false, target_lang: "en", tone: "natural" };
await step("open", async () => { await click(p.locator("#msg")); await wait(1500); await keys("Ctrl + Alt + 空格"); await wait(500); await show("input", T); await i.getByLabel("原文", { exact: true }).click(); await wait(900); await snap("11-open"); await wait(900); await keys(); });
await step("type", async () => { await type("样品周四寄出，大概五天能到。", 130); await keys("Ctrl + Enter"); await p.keyboard.press("Control+Enter"); await i.getByRole("button", { name: "填入" }).waitFor(); await snap("12-translated"); await wait(900); await keys(); });
await step("fill", async () => { await wait(1500); await keys("Ctrl + Enter"); await p.keyboard.press("Control+Enter"); await wait(1200); await keys(); await snap("13-filled"); await wait(1500); await click(p.locator("#send")); });
await step("reply", async () => { await p.evaluate(() => { const x = document.createElement("span"); x.className = "t"; x.textContent = "Perfect! lmk if the ETA slips, otherwise we're good to go."; log.append(x); }); await wait(1200); await p.evaluate(() => { const r = document.createRange(); r.selectNodeContents(log.lastChild); getSelection().removeAllRanges(); getSelection().addRange(r); }); await wait(900); await keys("Ctrl + Alt + T"); await show("reverse", { text: "Perfect! lmk if the ETA slips, otherwise we're good to go.", auto: true, disabled: null, lang: "zh-CN" }); await p.frameLocator("#reverse").getByRole("button", { name: "复制译文" }).waitFor(); await snap("14-reverse"); await wait(2500); await keys(); });
await p.evaluate(() => { document.getElementById("reverse").hidden = true; getSelection().removeAllRanges(); });
await step("plain", async () => { await click(p.locator("#msg")); await show("input", T); await i.getByLabel("原文", { exact: true }).click(); await type("好的，收到", 130); await wait(500); await snap("15-plain"); await click(i.getByRole("button", { name: "填原文" })); });
await card("ime.shy521.com", "下载、图文教程、反馈问题都在这里"); await step("end"); await wait(600);
rec.stdin.write("q"); await new Promise((r) => rec.on("close", r)); fs.writeFileSync(`${W}/marks.json`, JSON.stringify(marks));

// 用完就删掉演示密钥。
await p.goto(`${SITE}/keys`); await p.getByTitle("复制到剪贴板").first().waitFor(); await p.locator("table").getByRole("button", { name: "删除" }).first().click(); await wait(600); await p.getByRole("dialog").last().getByRole("button", { name: /删除|确/ }).last().click(); await wait(1500); console.log("剩余密钥", await p.getByTitle("复制到剪贴板").count());
await ctx.close(); fs.rmSync(profile, { recursive: true }); bridge.kill(); server.close();
