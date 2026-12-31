// 真 Windows 上的全流程：真实面板程序、真实 WebView2、真实全局快捷键、真实 Edit 窗口；AI 服务是本机的 HTTP 服务。
// 用法：node tests/e2e-windows.mjs KoyunTranslate.exe selftest.exe
import http from "node:http"; import { spawn, execFileSync } from "node:child_process"; import path from "node:path"; import fs from "node:fs";
import { chromium } from "playwright-core";
const [app, helper] = process.argv.slice(2).map((p) => path.resolve(p));
const data = path.join(process.env.APPDATA, "Koyun", "Translate");
let failed = 0; const check = (ok, what, got = "") => { console.log(ok ? "ok  " : "FAIL", what, ok ? "" : JSON.stringify(got)); if (!ok) failed++; };
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (f, what, ms = 15000) => { const end = Date.now() + ms; for (;;) { try { const v = await f(); if (v) return v; } catch {} if (Date.now() > end) throw new Error(`等不到：${what}`); await wait(100); } };
const act = (what) => execFileSync(helper, ["--do", what], { encoding: "utf8" }).trimEnd();

const seen = [];
const server = http.createServer((q, r) => {
  let b = ""; q.on("data", (c) => (b += c)); q.on("end", async () => {
    seen.push({ url: q.url, auth: q.headers.authorization, body: b });
    if (q.headers.authorization !== "Bearer k-e2e-secret") { r.writeHead(401, { "content-type": "application/json" }); return r.end("{}"); }
    if (q.url === "/v1/models") { r.writeHead(200, { "content-type": "application/json" }); return r.end(JSON.stringify({ data: [{ id: "fast" }] })); }
    const { messages } = JSON.parse(b); const user = messages.at(-1).content;
    const token = /⟦K0⟧/.exec(user)?.[0] ?? "";
    const reply = messages[0].content.includes("into Simplified Chinese") ? "你今天能发货吗？" : `Hello 👋, it ships today.\nSee ${token} — thanks!`;
    r.writeHead(200, { "content-type": "text/event-stream" });
    for (const part of reply.match(/[\s\S]{1,7}/gu)) { r.write(`data: ${JSON.stringify({ choices: [{ delta: { content: part } }] })}\n\n`); await wait(15); }
    r.end("data: [DONE]\n\n");
  });
}).listen(0, "127.0.0.1");
await new Promise((r) => server.once("listening", r));
const base = `http://127.0.0.1:${server.address().port}`;

/** 出问题时看清现场：进程命令行、窗口、调试端口、截图。 */
const scene = async (name) => {
  const ps = (c) => { try { return execFileSync("powershell", ["-NoProfile", "-Command", c], { encoding: "utf8", timeout: 40000 }); } catch (e) { return e.message; } };
  console.log(`---- 现场 ${name}：面板退出码 ${exited}`);
  console.log(ps(`Get-CimInstance Win32_Process | Where-Object { $_.Name -match 'KoyunTranslate|msedgewebview2|selftest' } | ForEach-Object { "$($_.ProcessId) $($_.ParentProcessId) $($_.Name) $($_.CommandLine)" }; Get-Process KoyunTranslate -ErrorAction SilentlyContinue | Format-List Id,Responding,MainWindowTitle,CPU | Out-String; Get-NetTCPConnection -State Listen | Where-Object LocalPort -eq 9333 | Out-String`));
  console.log(await fetch("http://127.0.0.1:9333/json/list").then((r) => r.text()).catch((e) => `调试端口 ${e.cause?.code ?? e.message}`));
  ps(`Add-Type -AssemblyName System.Windows.Forms,System.Drawing; $b=[Windows.Forms.SystemInformation]::VirtualScreen; $i=New-Object Drawing.Bitmap $b.Width,$b.Height; [Drawing.Graphics]::FromImage($i).CopyFromScreen($b.Location,[Drawing.Point]::Empty,$b.Size); New-Item -Force -ItemType Directory shots | Out-Null; $i.Save("$PWD\\shots\\${name}.png")`);
};
const target = spawn(helper, ["--target", "edit"], { stdio: "inherit" });
// 管理员身份运行时 WebView2 不看环境变量，只认策略项。
const policy = "HKLM\\Software\\Policies\\Microsoft\\Edge\\WebView2\\AdditionalBrowserArguments"; execFileSync("reg", ["add", policy, "/v", path.basename(app), "/d", "--remote-debugging-port=9333", "/f"]);
const start = () => { const p = spawn(app, [], { stdio: "inherit" }); p.on("exit", (c) => { if (p === panel) exited = c; }); return p; };
let exited = null, panel = start();
/** 真的 Edge：普通输入框、富文本框（网页聊天软件用的那种）、密码框，以及选中外语看中文。 */
async function web(page, p) {
  const edge = await chromium.launch({ channel: "msedge", headless: false, args: ["--window-position=80,60", "--window-size=900,640"] });
  try {
    const w = await edge.newPage(); await w.goto("about:blank");
    await w.setContent(`<title>KoyunWebTest</title><p id=t>Can you ship it today?</p><textarea id=a rows=5 cols=50></textarea><div id=b contenteditable style="border:1px solid;min-height:80px;white-space:pre-wrap"></div><input id=c type=password><script>window.enters=0;addEventListener("keydown",e=>{if(e.key==="Enter")enters++},true)</script>`);
    const want = "Hello 👋, it ships today.\nSee https://example.com/订单?id=7 — thanks!";
    for (const [id, what, read] of [["#a", "普通输入框", (e) => e.value], ["#b", "富文本框", (e) => e.innerText]]) {
      await w.click(id); act("web-input"); await until(() => p.getByText("填入 msedge").isVisible(), "认出 Edge");
      await p.getByLabel("原文", { exact: true }).fill("你好，今天发货。看 https://example.com/订单?id=7 谢谢！"); await p.keyboard.press("Control+Enter"); await p.getByRole("button", { name: "填入" }).waitFor(); await p.keyboard.press("Control+Enter");
      const get = async () => (await w.locator(id).evaluate(read)).replace(/\r/g, "").replace(/\n+/g, "\n").trim();
      await until(get, "填进网页").catch(() => {}); await wait(300); check(await get() === want, `Edge ${what}：译文填入`, await get()); check(act("web-focused") === "true", `Edge ${what}：焦点回到网页`);
    }
    check(await w.evaluate(() => enters) === 0, "Edge：没有按过 Enter，不会误发送");
    await w.click("#c"); act("web-input"); await wait(1500); await p.keyboard.press("Control+Enter"); await wait(500); check(await w.locator("#c").inputValue() === "", "Edge 密码框：什么都没填"); check(await p.getByText(/密码/).isVisible(), "Edge 密码框：说明原因");
    await w.click("#a"); await w.evaluate(() => getSelection().selectAllChildren(t)); act("web-reverse"); const r = await page("reverse"); await r.getByText("你今天能发货吗？").waitFor({ timeout: 10000 }); check(true, "Edge：选中英文，按快捷键看到中文");
    await w.click("#b"); act("web-input"); await until(() => p.getByText("填入 msedge").isVisible(), "看完外语再呼出输入面板"); check(true, "Edge：看完外语，输入面板仍认得 Edge");
  } catch (e) { check(false, "Edge 测试中断", e.message); await scene("edge"); }
  finally { await edge.close(); }
}
let browser;
try {
  const attach = (ms) => until(() => chromium.connectOverCDP("http://127.0.0.1:9333", { timeout: 5000 }), "面板启动", ms);
  browser = await attach(40000);
  const page = (view) => until(() => browser.contexts().flatMap((c) => c.pages()).find((p) => p.url().includes(`view=${view}`)), `${view} 窗口`);
  const s = await page("settings"); check(true, "首次启动打开设置");
  await s.getByRole("button", { name: "AI 服务" }).click(); await s.getByRole("button", { name: "添加 Sub2API" }).click();
  await s.getByLabel("服务地址").fill(base); await s.getByLabel(/API Key/).fill("k-e2e-secret"); await s.getByRole("button", { name: "保存并读取模型" }).click();
  await s.getByText("读到 1 个模型").waitFor(); check(true, "真实请求读取模型列表");
  await s.getByRole("combobox", { name: "翻译模型", exact: true }).click(); await s.getByRole("option", { name: "fast" }).click(); await s.getByRole("button", { name: "隐私与历史" }).click(); await s.getByLabel(/保存翻译历史/).check(); await s.getByRole("button", { name: "保存", exact: true }).click(); await s.getByText("已保存", { exact: true }).waitFor();
  check(!fs.readdirSync(data).some((f) => fs.readFileSync(path.join(data, f), "utf8").includes("k-e2e-secret")), "磁盘上的设置里没有 Key");
  await s.getByRole("button", { name: "快捷键" }).click(); check(await s.getByRole("alert").count() === 0, "快捷键注册成功", await s.getByRole("alert").allInnerTexts());

  act("clipboard-set"); act("hotkey-input");
  const p = await page("input"); await until(() => p.getByText("填入 selftest").isVisible(), "快捷键呼出面板并认出目标程序"); check(true, "全局快捷键呼出面板并认出目标程序");
  check(act("focused") === "false", "面板拿到焦点");
  await p.getByLabel("原文", { exact: true }).fill("你好，今天发货。\n看 https://example.com/订单?id=7 谢谢！"); await p.keyboard.press("Control+Enter");
  await p.getByRole("button", { name: "填入" }).waitFor(); check(act("read") === "", "确认前目标窗口没有任何内容", act("read"));
  await p.keyboard.press("Control+Enter");
  const want = "Hello 👋, it ships today.\nSee https://example.com/订单?id=7 — thanks!";
  const got = await until(() => act("read"), "译文填入").catch(() => ""); check(got === want, "只有译文填进目标窗口，网址原样保留", got);
  check(act("focused") === "true", "焦点回到目标窗口"); await wait(800); check(act("clipboard-get") === "原来的剪贴板", "剪贴板恢复", act("clipboard-get"));
  check(seen.some((x) => x.url === "/v1/chat/completions" && x.body.includes("⟦K0⟧") && !x.body.includes("example.com/订单?id=7 谢谢")), "发给 AI 的原文里网址已换成占位符");
  await s.getByRole("button", { name: "隐私与历史" }).click(); await s.getByText("Hello 👋").waitFor(); check(true, "历史记录");
  const requests = seen.length; act("hotkey-input"); await until(() => act("focused") === "false", "再次呼出面板");
  await p.getByLabel("原文", { exact: true }).fill("这句不翻译"); await p.keyboard.press("Control+Shift+Enter");
  const plain = await until(() => act("read").endsWith("这句不翻译"), "原文填入").catch(() => false); check(plain && seen.length === requests, "直接填原文，没有联网", act("read"));
  await s.getByRole("button", { name: "常规" }).click(); await s.getByLabel("暂停翻译快捷键").check(); await s.getByRole("button", { name: "保存" }).click(); await wait(800);
  act("hotkey-input"); await wait(1000); check(act("focused") === "true", "暂停后快捷键不再呼出面板");
  await s.getByLabel("暂停翻译快捷键").uncheck(); await s.getByRole("button", { name: "保存" }).click(); await wait(800);
  act("hotkey-input"); await until(() => act("focused") === "false", "恢复快捷键"); check(true, "取消暂停后快捷键恢复");
  await web(page, p);
  spawn(app, []); await wait(1500); check(exited === null, "重复启动不会开第二个");
  await s.getByRole("button", { name: "隐私与历史" }).click(); await s.getByRole("button", { name: "清除全部数据" }).click(); await s.getByRole("button", { name: "确定，全部删除" }).click(); await s.getByText("已全部清除").waitFor();
  check(!fs.existsSync(path.join(data, "history.json")) && !execFileSync("cmdkey", ["/list"], { encoding: "utf8" }).includes("KoyunTranslate"), "清除数据后历史和 Key 都不在了");
} catch (e) { check(false, "流程中断", e.message); await scene("end"); }
finally { await browser?.close().catch(() => {}); panel.kill(); target.kill(); server.close(); execFileSync("reg", ["delete", policy, "/v", path.basename(app), "/f"]); }
console.log(failed ? `${failed} FAILED` : "ALL OK"); process.exit(failed ? 1 : 0);
