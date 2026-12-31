// 真 Windows 上的全流程：真实设置程序、真实 WebView2、真实凭据管理器；AI 服务是本机的 HTTP 服务。
// 用法：node tests/e2e-windows.mjs KoyunTranslate.exe
import http from "node:http"; import { spawn, execFileSync } from "node:child_process"; import path from "node:path"; import fs from "node:fs";
import { chromium } from "playwright-core";
const app = path.resolve(process.argv[2]);
const data = path.join(process.env.APPDATA, "Koyun", "Translate");
let failed = 0; const check = (ok, what, got = "") => { console.log(ok ? "ok  " : "FAIL", what, ok ? "" : JSON.stringify(got)); if (!ok) failed++; };
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (f, what, ms = 15000) => { const end = Date.now() + ms; for (;;) { try { const v = await f(); if (v) return v; } catch {} if (Date.now() > end) throw new Error(`等不到：${what}`); await wait(100); } };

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
// 管理员身份运行时 WebView2 不看环境变量，只认策略项。
const policy = "HKLM\\Software\\Policies\\Microsoft\\Edge\\WebView2\\AdditionalBrowserArguments"; execFileSync("reg", ["add", policy, "/v", path.basename(app), "/d", "--remote-debugging-port=9333", "/f"]);
const start = () => { const p = spawn(app, [], { stdio: "inherit" }); p.on("exit", (c) => { if (p === panel) exited = c; }); return p; };
let exited = null, panel = start();
let browser;
try {
  const attach = (ms) => until(() => chromium.connectOverCDP("http://127.0.0.1:9333", { timeout: 5000 }), "设置窗口启动", ms);
  browser = await attach(40000);
  const s = await until(() => browser.contexts().flatMap((c) => c.pages()).find((p) => p.url().includes("index.html") || p.url().startsWith("http://tauri")), "设置窗口"); check(true, "启动就是设置窗口");
  await s.getByRole("button", { name: "AI 服务" }).click(); await s.getByRole("button", { name: "添加 Sub2API" }).click();
  await s.getByLabel("服务地址").fill(base); await s.getByLabel(/API Key/).fill("k-e2e-secret"); await s.getByRole("button", { name: "保存并读取模型" }).click();
  await s.getByText("读到 1 个模型").waitFor(); check(true, "真实请求读取模型列表");
  await s.getByRole("combobox", { name: "翻译模型", exact: true }).click(); await s.getByRole("option", { name: "fast" }).click(); await s.getByRole("button", { name: "历史与隐私" }).click(); await s.getByLabel(/保存翻译历史/).check(); await s.getByRole("button", { name: "保存", exact: true }).click(); await s.getByText(/^已保存/).waitFor();
  check(!fs.readdirSync(data).some((f) => fs.readFileSync(path.join(data, f), "utf8").includes("k-e2e-secret")), "磁盘上的设置里没有 Key");
  await s.getByRole("button", { name: "翻译", exact: true }).click(); check(await s.getByRole("alert").count() === 0, "快捷键注册成功", await s.getByRole("alert").allInnerTexts());

  check(browser.contexts().flatMap((c) => c.pages()).length === 1, "只有一个窗口", browser.contexts().flatMap((c) => c.pages()).map((x) => x.url()));
  spawn(app, []); await wait(1500); check(exited === null, "重复启动不会开第二个");
  await s.getByRole("button", { name: "历史与隐私" }).click(); await s.getByRole("button", { name: "清除全部数据" }).click(); await s.getByRole("button", { name: "确定，全部删除" }).click(); await s.getByText("已全部清除").waitFor();
  check(!fs.existsSync(path.join(data, "history.json")) && !execFileSync("cmdkey", ["/list"], { encoding: "utf8" }).includes("KoyunTranslate"), "清除数据后历史和 Key 都不在了");
  await s.getByLabel("译成", { exact: true }).selectOption("ja").catch(async () => { await s.getByRole("button", { name: "翻译", exact: true }).click(); await s.getByLabel("译成", { exact: true }).selectOption("ja"); });
  execFileSync("powershell", ["-NoProfile", "-Command", "(Get-Process KoyunTranslate).CloseMainWindow()"]); await until(() => exited !== null, "关窗口就退出"); check(JSON.parse(fs.readFileSync(path.join(data, "settings.json"), "utf8")).target_lang === "ja", "关窗口：先存好修改，然后程序退出，不留在后台");
} catch (e) { check(false, "流程中断", e.message); await scene("end"); }
finally { await browser?.close().catch(() => {}); panel.kill(); server.close(); execFileSync("reg", ["delete", policy, "/v", path.basename(app), "/f"]); }
console.log(failed ? `${failed} FAILED` : "ALL OK"); process.exit(failed ? 1 : 0);
