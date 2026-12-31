// 装好安装包的真 Windows：真键盘事件打拼音，经真正的输入法、候选、浮窗，看编辑框里最后剩下什么。AI 服务是本机的 HTTP 服务。
// 用法：node tests/ime-windows.mjs selftest.exe
import http from "node:http"; import { spawn, execFileSync } from "node:child_process"; import path from "node:path"; import fs from "node:fs";
const helper = path.resolve(process.argv[2]); const data = path.join(process.env.APPDATA, "Koyun", "Translate"); const shots = path.resolve("shots");
let failed = 0; const check = (ok, what, got = "") => { console.log(ok ? "ok  " : "FAIL", what, ok ? "" : JSON.stringify(got)); if (!ok) failed++; };
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (f, ms = 8000) => { const end = Date.now() + ms; for (;;) { let v; try { v = await f(); } catch {} if (v || Date.now() > end) return v; await wait(60); } };
const act = (what) => execFileSync(helper, ["--do", what], { encoding: "utf8" }).replace(/\r?\n$/, "");
const ps = (c) => { try { return execFileSync("powershell", ["-NoProfile", "-Command", c], { encoding: "utf8", timeout: 90000 }); } catch (e) { return String(e.message); } };
const shot = (name) => ps(`Add-Type -AssemblyName System.Windows.Forms,System.Drawing; $b=[Windows.Forms.SystemInformation]::VirtualScreen; $i=New-Object Drawing.Bitmap $b.Width,$b.Height; [Drawing.Graphics]::FromImage($i).CopyFromScreen($b.Location,[Drawing.Point]::Empty,$b.Size); New-Item -Force -ItemType Directory '${shots}' | Out-Null; $i.Save('${shots}\\${name}.png')`);

const seen = []; let slow = 0, broken = false;
const server = http.createServer((q, r) => {
  let b = ""; q.on("data", (c) => (b += c)); q.on("end", async () => {
    const text = JSON.parse(b).messages.at(-1).content; seen.push({ text, auth: q.headers.authorization }); await wait(slow);
    if (broken) { r.writeHead(401, { "content-type": "application/json" }); return r.end("{}"); }
    r.writeHead(200, { "content-type": "text/event-stream" });
    for (const part of ["Hello", " there", text.includes("世界") ? ", world" : ""]) { r.write(`data: ${JSON.stringify({ choices: [{ delta: { content: part } }] })}\n\n`); await wait(20); }
    r.end("data: [DONE]\n\n");
  });
}).listen(0, "127.0.0.1");
await new Promise((r) => server.once("listening", r));
const origin = `http://127.0.0.1:${server.address().port}`;
fs.mkdirSync(data, { recursive: true });
fs.writeFileSync(path.join(data, "settings.json"), JSON.stringify({ providers: [{ id: "e2e", name: "e2e", base_url: `${origin}/v1` }], routes: { translate: { provider: "e2e", model: "fast" } } }));
act(`key-set ${origin} k-e2e-secret`);

// 和用户在 Windows 设置里把它设成默认输入法一样，新开的程序就用它。
console.log(ps(`$l = New-WinUserLanguageList zh-Hans-CN; $l[0].InputMethodTips.Clear(); $l[0].InputMethodTips.Add('0804:{83E8945E-9AC1-5783-A762-999755F96AC3}{27FA6526-217F-5FA0-9589-6A4449031C6F}'); Set-WinUserLanguageList $l -Force; Get-WinUserLanguageList | Out-String; exit 0`));
if (process.env.KOYUN_IME_PROBE) console.log(ps(`$d = (Get-ItemProperty 'HKLM:\\SOFTWARE\\Koyun\\KoyunKeyboard').DataDir; $f = "$d\\preferences.json"; for ($i = 0; $i -lt 60 -and -not (Test-Path $f); $i++) { Start-Sleep 1 }; Stop-Process -Name MetasequoiaImeServer,msime-client-settings -Force -ErrorAction SilentlyContinue; if (Test-Path $f) { $j = Get-Content $f -Raw -Encoding utf8 | ConvertFrom-Json; ($j | ConvertTo-Json -Depth 3).Substring(0, 600); $j.preferences | Add-Member -Force diagnostic_log ([pscustomobject]@{server=$true; tsf=$true}); $j.preferences | Add-Member -Force default_ime_mode chinese; [IO.File]::WriteAllText($f, ($j | ConvertTo-Json -Depth 50 -Compress)) } else { "没有 $f" }`));
const loaded = () => ps(`(Get-Process selftest).Modules.FileName -match 'MetasequoiaImeTsf'`).trim();

let target;
const open = async (kind) => { target?.kill(); await wait(400); target = spawn(helper, ["--target", kind], { stdio: "inherit" }); await until(() => { act("focus"); return act("focused") === "true"; }, 15000); await wait(1500); check(await until(loaded, 20000), "输入法已加载进目标程序", ps(`(Get-Process selftest).Modules.ModuleName -join ' '`)); await wait(6000); };
const text = () => act("read"); const visible = () => /^-?\d+ /.test(act("float"));
const clear = async () => { const n = text().length; for (let i = 0; i < n; i++) act("type {BACK}"); await until(() => !text()); };
const toggle = () => act("hotkey-input");
try {
  await open("ime");
  // 第一次用，输入法服务和词库要启动；等到能打出中文为止。
  if (process.env.KOYUN_IME_PROBE) {
    // 逐键看现场：编辑框里有什么、谁在前台。
    const see = (k) => console.log(`${k}: ${JSON.stringify(text())} focused=${act("focused")}`);
    for (let round = 0; round < 1; round++) { for (const k of ["n", "i", "h", "a", "o", "{SPACE}"]) { act(`type ${k}`); await wait(600); see(k); if ("no{SPACE}".includes(k)) shot(`probe-${round}-${k.replace(/\W/g, "")}`); } await wait(3000); see("停 3 秒"); act("type {ESC}"); await clear(); await wait(4000); }
  }
  const ready = await until(async () => { act("type nihao "); await wait(700); const t = text(); if (t === "你好") return true; act("type {ESC}"); await clear(); await wait(1500); }, 90000);
  check(ready, "翻译关着：和普通输入法一样直接上屏", text()); shot("1-plain"); if (!ready) throw new Error("输入法没有打出中文");
  check(!visible() && seen.length === 0, "翻译关着：没有浮窗，没有联网", act("float")); await clear();

  toggle(); await wait(1200);
  act("type nihao "); check(await until(visible), "打开翻译：打完字出现浮窗", act("float"));
  check(text() === "", "中文没有进输入框", text());
  await until(() => seen.length); await wait(700); shot("2-light"); check(seen.at(-1)?.text.includes("你好") && seen.at(-1).auth === "Bearer k-e2e-secret", "停顿后自动翻译", seen);
  const light = act("float").split(" ").map(Number); check(light[4] < 90, "白色窗口：浮窗是深色", light); check(light[1] < 130, "浮窗紧跟在打字位置下面", light);
  act("type {ENTER}"); check(await until(() => text() === "Hello there"), "Enter：只填进译文，没有换行", text());
  check(await until(() => !visible()), "填完浮窗收起");
  act("type {ENTER}"); check(await until(() => text() === "Hello there\n"), "再按 Enter 才交给应用（发送）", text()); await clear();

  slow = 1200; act("type nihao {ENTER}"); await wait(300); check(text() === "", "打完立刻按 Enter：先等译文，不会漏出 Enter", text());
  check(await until(() => text() === "Hello there"), "译文一到就填进去", text()); slow = 0; await clear();

  act("type nihao "); await until(visible); act("type shijie "); await wait(1800); act("type {ENTER}"); check(await until(() => text() === "Hello there, world"), "分两次打的字连成一句翻译", [text(), seen.at(-1)]); await clear();
  act("type nihao "); await until(visible); act("type +{ENTER}"); check(await until(() => text() === "你好"), "Shift+Enter：填原文", text()); await clear();
  act("type nihao "); await until(visible); act("type {ESC}"); check(await until(() => !visible()) && text() === "", "Esc：取消，什么都不填", text());
  act("type nihao "); await until(visible); act("type {BACK}"); await wait(300); act("type {BACK}"); check(await until(() => !visible()), "退格删的是草稿", act("float"));
  act("type nihao ,"); await wait(2500); shot("5-comma"); check(visible() && seen.at(-1)?.text.includes("你好，"), "句尾是标点：浮窗还在，照样翻译", [act("float"), seen.at(-1)]);
  act("type {ENTER}"); check(await until(() => text() === "Hello there"), "句尾是标点：Enter 填译文", text()); await clear(); act("type {ESC}"); await wait(300);
  for (const k of [".", "?", "!", ":", "(", ")"]) { act(`type nihao ${k}`); await wait(2000); check(visible() && /你好[^\s\w]/.test(seen.at(-1)?.text ?? ""), `句尾是 ${k}：照样翻译`, [act("float"), seen.at(-1)]); act("type {ESC}"); await wait(300); }
  act("type nihao ,"); await wait(500); act("type +{ENTER}"); check(await until(() => text() === "你好，"), "中文标点也进草稿", text()); await clear();

  broken = true; act("type nihao {ENTER}"); await wait(1500); shot("3-error"); check(text() === "" && visible(), "Key 错误：不填东西，浮窗说明原因", text());
  broken = false; act("type {ENTER}"); check(await until(() => text() === "Hello there"), "再按 Enter 重试成功", text()); await clear();

  await open("ime-dark"); act("type nihao "); await until(visible); await wait(1500); shot("4-dark"); const dark = act("float").split(" ").map(Number); check(dark[4] > 200, "黑色窗口：浮窗是浅色", dark);
  act("type {ENTER}"); check(await until(() => text() === "Hello there"), "换个窗口照样能用", text()); await clear();

  // 真的 Edge：网页聊天框的写法，Enter 发送、Shift+Enter 换行。
  const { chromium } = await import("playwright-core");
  const edge = await chromium.launch({ channel: "msedge", headless: false, args: ["--window-position=80,60", "--window-size=900,640"] });
  try {
    const w = await edge.newPage(); await w.setContent(`<title>KoyunWebTest</title><style>body{background:#111;color:#eee;padding-top:120px}textarea,div{width:500px;height:90px;background:#222;color:#eee;border:1px solid #555;margin:12px}</style><textarea id=a></textarea><div id=b contenteditable></div><script>window.sent=[];window.ups=0;for(const e of [a,b]){e.onkeydown=k=>{if(k.key==="Enter"&&!k.isComposing&&!k.shiftKey){k.preventDefault();sent.push(e.value??e.innerText);e.value!==undefined?e.value="":e.textContent=""}};e.onkeyup=k=>{if(k.key==="Enter")ups++}}</script>`);
    for (const [id, what] of [["#a", "普通输入框"], ["#b", "富文本框"]]) {
      const get = () => w.locator(id).evaluate((e) => e.value ?? e.innerText); await w.click(id); await wait(800);
      act("web-type nihao "); const up = await until(visible); await wait(1500); shot(`edge-${id.slice(1)}`); const at = act("float").split(" ").map(Number);
      check(up && (await get()).trim() === "", `Edge ${what}：浮窗出现，中文没进网页`, [act("float"), await get()]); check(at[4] > 200, `Edge ${what}：深色网页配浅色浮窗`, at);
      const top = await w.locator(id).evaluate((e) => screenY + outerHeight - innerHeight + e.getBoundingClientRect().top); check(at[1] > top && at[1] < top + 70, `Edge ${what}：浮窗在这个框的光标下面`, [at, top]);
      const before = await w.evaluate(() => [sent.length, ups]); act("web-type ,"); await wait(2000); check(visible() && seen.at(-1)?.text.includes("你好，"), `Edge ${what}：句尾是标点，照样翻译`, [act("float"), seen.at(-1)]);
      act("web-type {ENTER}"); await until(async () => (await get()).includes("Hello there")); await wait(500);
      check((await get()).trim() === "Hello there" && JSON.stringify(await w.evaluate(() => [sent.length, ups])) === JSON.stringify(before), `Edge ${what}：填进译文，网页没收到 Enter`, [await get(), before, await w.evaluate(() => [sent.length, ups])]);
      act("web-type {ENTER}"); check(await until(async () => (await w.evaluate(() => sent.at(-1)))?.trim() === "Hello there"), `Edge ${what}：再按 Enter 网页发送译文`, await w.evaluate(() => sent));
    }
  } finally { await edge.close(); }
  await open("ime");

  const n = seen.length; toggle(); await wait(1200); act("type nihao "); check(await until(() => text() === "你好") && !visible(), "关掉翻译：恢复直接上屏", text()); await wait(1200); check(seen.length === n, "关掉后不再联网");
  // 单独的标点会让 Server 断开重连一次：快打、慢打都不能丢字。
  for (const [name, keys] of [["一口气打完", ["nihao ,shijie .nihao ,shijie ."]], ["标点后停一下", ["nihao ,", "shijie .", "nihao ,", "shijie ."]]]) { await clear(); for (const k of keys) { act(`type ${k}`); await wait(1200); } check(await until(() => text() === "你好，世界。你好，世界。"), `关着翻译，${name}：标点前后不丢字`, text()); }
} catch (e) { check(false, "流程中断", e.message); }
finally {
  shot("end");
  if (failed) console.log(ps(`$d = (Get-ItemProperty 'HKLM:\\SOFTWARE\\Koyun\\KoyunKeyboard').DataDir; $d; Get-ChildItem $d | Format-Table Name,Length | Out-String; Get-Process | Where-Object { $_.Name -match 'Metasequoia|Koyun|msime' } | Format-Table Id,Name,SessionId | Out-String; Get-ChildItem -Recurse "$d\\logs" -ErrorAction SilentlyContinue | ForEach-Object { "---- $($_.FullName)"; Get-Content $_.FullName -Encoding utf8 -Tail 400 | Select-String 'Koyun|koyun-draft|Key without|local-reset|deferred-replay' | Select-Object -Last 120 | Out-String -Width 300 }`));
  target?.kill(); server.close();
}
console.log(failed ? `${failed} FAILED` : "ALL OK"); process.exit(failed ? 1 : 0);
