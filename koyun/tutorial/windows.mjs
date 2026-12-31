// 录教程最后一段：真 Windows、装好的 Koyun 输入法、真键盘事件，在 Edge 全屏的示意聊天页里打字。译文由本机服务返回，是之前真实中转站译出来的原句。
// 用法：node windows.mjs selftest.exe 输出目录（GitHub 的 windows.yml，-f tutorial=true）
import http from "node:http"; import { spawn, execFileSync } from "node:child_process"; import path from "node:path"; import fs from "node:fs"; import { createRequire } from "node:module";
const { chromium } = createRequire(path.resolve("package.json"))("playwright-core");
const helper = path.resolve(process.argv[2]), O = path.resolve(process.argv[3]); fs.mkdirSync(O, { recursive: true });
const wait = (ms) => new Promise((r) => setTimeout(r, ms)), act = (w) => execFileSync(helper, ["--do", w], { encoding: "utf8" }).trim();
const ps = (c) => { try { return execFileSync("powershell", ["-NoProfile", "-Command", c], { encoding: "utf8" }); } catch (e) { return e.message; } };
const until = async (f, what, ms = 15000) => { const end = Date.now() + ms; for (;;) { if (await f()) return; if (Date.now() > end) throw new Error(`等不到：${what}`); await wait(80); } };
const say = { "样品周四寄出，大概五天能到。": "The samples ship on Thursday and should arrive in about five days." }, seen = [];
const server = http.createServer((q, r) => { let b = ""; q.on("data", (c) => (b += c)); q.on("end", async () => {
  const t = JSON.parse(b).messages.at(-1).content; seen.push(t); const out = Object.entries(say).find(([k]) => t.includes(k))?.[1] ?? "…"; await wait(700);
  r.writeHead(200, { "content-type": "text/event-stream" }); for (const p of out.match(/\S+\s*/g)) { r.write(`data: ${JSON.stringify({ choices: [{ delta: { content: p } }] })}\n\n`); await wait(45); } r.end("data: [DONE]\n\n"); }); }).listen(0, "127.0.0.1");
await new Promise((r) => server.once("listening", r)); const origin = `http://127.0.0.1:${server.address().port}`, data = path.join(process.env.APPDATA, "Koyun", "Translate");
fs.mkdirSync(data, { recursive: true }); fs.writeFileSync(path.join(data, "settings.json"), JSON.stringify({ providers: [{ id: "e2e", name: "demo", base_url: `${origin}/v1` }], routes: { translate: { provider: "e2e", model: "demo" } } })); act(`key-set ${origin} k-demo`);
console.log(ps(`$l = New-WinUserLanguageList zh-Hans-CN; $l[0].InputMethodTips.Clear(); $l[0].InputMethodTips.Add('0804:{83E8945E-9AC1-5783-A762-999755F96AC3}{27FA6526-217F-5FA0-9589-6A4449031C6F}'); Set-WinUserLanguageList $l -Force; Set-DisplayResolution -Width 1280 -Height 720 -Force; Stop-Process -Name msime-client-settings -Force -ErrorAction SilentlyContinue; exit 0`));
const page = `<!doctype html><meta charset="utf-8"><title>KoyunWebTest</title>${fs.readFileSync(path.join(import.meta.dirname, "stage.html"), "utf8").match(/<style>[\s\S]*?<\/style>/)[0]}<style>#chat{left:290px;top:30px;width:700px;height:400px}#msg{font:18px/1.5 "Microsoft YaHei",sans-serif}#key{top:auto;bottom:60px;right:60px}</style>
<div id="chat"><header>Maria（示意聊天窗口）</header><div id="log"><span class="t">Hi! When can you ship the samples?</span></div><div id="bar"><textarea id="msg" placeholder="输入消息"></textarea><button id="send">发送</button></div></div><div id="key" hidden></div><div id="demo">真实输入法录屏；聊天窗口是示意</div>
<script>send.onclick=()=>{const s=document.createElement("span");s.className="m";s.textContent=msg.value;log.append(s);msg.value=""};msg.onkeydown=e=>{if(e.key==="Enter"&&!e.isComposing&&!e.shiftKey){e.preventDefault();send.onclick()}}</script>`;
const edge = await chromium.launch({ channel: "msedge", headless: false, args: ["--window-position=0,0", "--window-size=1280,720"] }), ctx = await edge.newContext({ viewport: null }), w = await ctx.newPage();
await w.setContent(page); await w.click("#msg"); await wait(4000);
const keys = (t) => w.evaluate((t) => { const k = document.getElementById("key"); k.hidden = !t; k.textContent = t ?? ""; }, t), msg = () => w.locator("#msg").inputValue(), up = () => /^-?\d+ /.test(act("float"));
/** 一个键一个键打，像人一样。 */
const type = async (t, ms = 130) => { for (const k of t.match(/\+?\{\w+\}|./g)) { act(`web-type ${k}`); await wait(ms); } };
// 先不录，走一遍：输入法和词库要热起来，也确认打出来的字没错。
// 第一半句按哪种断法能打出“寄出”，由试打决定，录的时候照样打。
const heads = [["yangpin", "zhousijichu"], ["yangpinzhousijichu"], ["yangpin", "zhousi", "jichuqu", "{BACK}"]]; let head = 0;
const sentence = async (ms) => { for (const s of [...heads[head].flatMap((x) => (x[0] === "{" ? [x] : [x, "{SPACE}"])), ",", "dagai", "{SPACE}", "wutian", "{SPACE}", "nengdao", "{SPACE}", "."]) await type(s, ms); };
const snap = (n) => ps(`Add-Type -AssemblyName System.Windows.Forms,System.Drawing; $i=New-Object Drawing.Bitmap 1280,720; [Drawing.Graphics]::FromImage($i).CopyFromScreen(0,0,0,0,$i.Size); $i.Save('${O}\\${n}.png')`);
const clear = async () => { await w.fill("#msg", ""); await wait(300); };
await until(async () => { act("web-type {ESC}"); await clear(); await type("nihao"); await wait(400); act("web-type {SPACE}"); await wait(700); return (await msg()) === "你好"; }, "输入法启动", 90000); await clear();
const rehearse = async (n) => { for (;; head++) { act("web-input"); await wait(1500); await sentence(60); const good = await until(() => seen.at(-1)?.includes("样品周四寄出，大概五天能到。") && up(), n, 8000).then(() => true, () => false); console.log(n, head, good, seen.at(-1), act("float")); if (!good) snap(`wrong-${n}-${head}`); act("web-type {ESC}"); act("web-input"); await wait(2500); seen.length = 0; if (good) return; if (head + 1 >= heads.length) throw new Error(`${n}：试打的字不对`); } };
await rehearse("window");
const cdp = await ctx.newCDPSession(w), { windowId } = await cdp.send("Browser.getWindowForTarget"); await cdp.send("Browser.setWindowBounds", { windowId, bounds: { windowState: "fullscreen" } }); await wait(3000); await w.click("#msg"); await wait(6000);
await rehearse("fullscreen");
const rec = spawn("ffmpeg", ["-y", "-loglevel", "error", "-f", "gdigrab", "-draw_mouse", "0", "-framerate", "25", "-video_size", "1280x720", "-i", "desktop", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "14", "-pix_fmt", "yuv420p", path.join(O, "windows.mkv")], { stdio: ["pipe", "inherit", "inherit"] });
await until(() => fs.existsSync(path.join(O, "windows.mkv")), "开始录屏"); await wait(1500); const t0 = Date.now(), marks = [], len = JSON.parse(process.env.LEN ?? "{}");
const step = async (key, f) => { marks.push({ key, at: (Date.now() - t0) / 1000 }); console.log(key); await Promise.all([wait((len[key] ?? 8) * 1000 + 500), f()]); };
try {
  await step("open", async () => { await wait(1200); await keys("Win + 空格"); await wait(2600); await keys(); await wait(900); await keys("Ctrl + Alt + 空格"); act("web-input"); await wait(700); snap("11-open"); await wait(1500); await keys(); });
  await step("type", async () => { await sentence(110); await until(() => seen.at(-1)?.includes("五天能到。") && up(), "译文"); await wait(1900); snap("12-translated"); });
  await step("fill", async () => { await wait(1500); await keys("Enter"); act("web-type {ENTER}"); await until(async () => (await msg()).startsWith("The samples"), "填入译文"); await wait(500); snap("13-filled"); await keys(); await wait(2200); await keys("Enter"); act("web-type {ENTER}"); await wait(1200); await keys(); });
  await step("plain", async () => { await type("haode", 110); await type("{SPACE}"); await wait(900); await keys("Shift + Enter"); act("web-type +{ENTER}"); await until(async () => (await msg()) === "好的", "填入原文"); await wait(400); snap("15-plain"); await wait(1200); await keys("Ctrl + Alt + 空格"); act("web-input"); await wait(1800); await keys(); });
  await wait(400);
} finally { rec.stdin.write("q"); await new Promise((r) => rec.on("close", r)); fs.writeFileSync(path.join(O, "marks.json"), JSON.stringify(marks)); await edge.close(); server.close(); }
process.exit(0);
