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
const configure = (more = {}) => fs.writeFileSync(path.join(data, "settings.json"), JSON.stringify({ providers: [{ id: "e2e", name: "e2e", base_url: `${origin}/v1` }], routes: { translate: { provider: "e2e", model: "fast" } }, ...more })); configure();
act(`key-set ${origin} k-e2e-secret`);

// 和用户在 Windows 设置里把它设成默认输入法一样，新开的程序就用它。
console.log(ps(`$l = New-WinUserLanguageList zh-Hans-CN; $l[0].InputMethodTips.Clear(); $l[0].InputMethodTips.Add('0804:{83E8945E-9AC1-5783-A762-999755F96AC3}{27FA6526-217F-5FA0-9589-6A4449031C6F}'); Set-WinUserLanguageList $l -Force; Get-WinUserLanguageList | Out-String; exit 0`));
if (process.env.KOYUN_IME_PROBE) console.log(ps(`$d = (Get-ItemProperty 'HKLM:\\SOFTWARE\\Koyun\\KoyunKeyboard').DataDir; $f = "$d\\preferences.json"; for ($i = 0; $i -lt 60 -and -not (Test-Path $f); $i++) { Start-Sleep 1 }; Stop-Process -Name MetasequoiaImeServer,KoyunTranslate -Force -ErrorAction SilentlyContinue; if (Test-Path $f) { $j = Get-Content $f -Raw -Encoding utf8 | ConvertFrom-Json; ($j | ConvertTo-Json -Depth 3).Substring(0, 600); $j.preferences | Add-Member -Force diagnostic_log ([pscustomobject]@{server=$true; tsf=$true}); $j.preferences | Add-Member -Force default_ime_mode chinese; [IO.File]::WriteAllText($f, ($j | ConvertTo-Json -Depth 50 -Compress)) } else { "没有 $f" }`));
const loaded = () => ps(`(Get-Process selftest).Modules.FileName -match 'MetasequoiaImeTsf'`).trim();

let target;
const open = async (kind) => { target?.kill(); await wait(400); target = spawn(helper, ["--target", kind], { stdio: "inherit" }); await until(() => { act("focus"); return act("focused") === "true"; }, 15000); await wait(1500); check(await until(loaded, 20000), "输入法已加载进目标程序", ps(`(Get-Process selftest).Modules.ModuleName -join ' '`)); await wait(6000); };
const text = () => act("read"); const visible = () => /^-?\d+ /.test(act("float"));
const clear = async () => { const n = text().length; for (let i = 0; i < n; i++) act("type {BACK}"); await until(() => !text()); };
const toggle = () => act("hotkey-input");
const read = (which = "") => act(which.startsWith("b") ? "b:read" : which === "2" ? "read-2" : "read");
const wipe = async (prefix = "") => { act(`${prefix}type {ESC}`); for (let i = 0; i < 150 && act(`${prefix}read`); i++) act(`${prefix}type {BACK}`); };

// 人会怎么乱来：鼠标点、手快、写到一半换窗口、换输入框、换标签页、关掉翻译。
async function switching() {
  toggle(); await wait(1200); const draft = async (what, prefix = "") => { act(`${prefix}type ${what}`); return until(visible); };
  const step = async (name, f) => { try { await f(); } catch (e) { check(false, `${name}：中断`, e.message); } shot(name.replace(/\W+/g, "") || `s${Date.now()}`); };
  await step("mouse 鼠标", async () => {
    for (const [where, want, what] of [["source", "你好", "鼠标点中文那行：填原文"], ["original", "你好", "鼠标点“填原文”按钮：填原文"], ["target", "Hello there", "鼠标点译文那行：填译文"], ["fill", "Hello there", "鼠标点“填译文”按钮：填译文"]]) {
      await draft("nihao "); await wait(1500); const at = act(`click-float ${where}`); check(await until(() => text() === want, 3000), what, [text(), at]); if (where === "original") shot("mouse-button"); await wipe();
    }
    await draft("nihao "); await wait(1500); act("click-float cancel"); check(await until(() => !visible(), 3000) && text() === "", "鼠标点“取消”按钮：什么都不填", [text(), act("float")]); await wipe();
    slow = 1500; await draft("nihao "); await wait(900); act("click-float original"); check(await until(() => text() === "你好", 3000), "正在翻译时点“填原文”", text()); await wait(1800); check(text() === "你好", "迟到的译文不会接着填进来", text()); await wipe();
    await draft("nihao "); act("click-float fill"); check(await until(() => text() === "Hello there", 5000), "还没译好就点“填译文”：译好就填", text()); slow = 0; await wipe();
  });
  await step("original 原文", async () => {
    await draft("nihao "); act("keys ~{ENTER}"); check(await until(() => text() === "你好", 3000), "手快的 Shift+Enter：填原文", text()); await wipe();
    slow = 1500; await draft("nihao "); await wait(1000); act("type +{ENTER}"); check(await until(() => text() === "你好", 3000), "正在翻译时按 Shift+Enter：填原文", text()); await wait(1800); check(text() === "你好", "迟到的译文不会再填进来", text()); await wipe();
    await draft("nihao "); act("type {ENTER}"); await wait(200); act("type +{ENTER}"); await wait(2500); check(text() === "你好", "按了 Enter 又改主意要原文", text()); slow = 0; await wipe();
    act("type nihao +{ENTER}"); check(await until(() => text() === "你好", 3000), "打完马上按 Shift+Enter：填原文", text()); await wipe();
  });
  await step("off 关掉", async () => {
    await draft("nihao "); await wait(1500); toggle(); check(await until(() => text() === "你好", 3000), "写到一半关掉翻译：中文原样填进去", text());
    act("type shijie "); check(await until(() => text() === "你好世界", 3000) && !visible(), "关掉后接着打的是普通中文", [text(), act("float")]);
    await wipe(); toggle(); await wait(1000);
  });
  await step("field 同窗口两个框", async () => {
    await draft("nihao "); act("click-2"); await wait(600); check(!visible() && text() === "", "点到另一个框：上一句的浮窗收起", [act("float"), text()]);
    act("keys shijie "); check(await until(visible), "另一个框里能接着打字翻译", act("float")); await wait(1200); act("keys {ENTER}"); check(await until(() => read("2") === "Hello there, world", 4000) && text() === "", "译文填进当前这个框", [text(), read("2")]);
    act("click-1"); check(await until(visible, 3000), "点回来：刚才那句还在", act("float")); await wait(1200); act("keys {ENTER}"); check(await until(() => text() === "Hello there", 4000), "点回来以后照样能填", [text(), read("2")]); await wipe();
  });
  await step("window 两个窗口", async () => {
    const other = spawn(helper, ["--target", "ime-b"], { stdio: "inherit" });
    try {
      await until(() => { act("b:focus"); return act("b:focused") === "true"; }, 15000); await wait(7000);
      check(await draft("nihao ", "b:"), "新开的程序里直接能用", act("float")); act("b:type {ESC}"); await wait(300);
      await draft("nihao "); act("b:focus"); await wait(700); check(!visible(), "切到别的程序：浮窗收起", act("float"));
      check(await draft("shijie ", "b:"), "在别的程序里能打字翻译", act("float")); await wait(1200); act("b:type {ENTER}"); check(await until(() => read("b") === "Hello there, world", 4000), "填进当前这个程序", [text(), read("b")]);
      act("focus"); check(await until(visible, 3000), "切回来：没写完的那句还在", act("float")); act("type {ENTER}"); check(await until(() => text() === "Hello there", 4000), "切回来以后照样能填", [text(), read("b")]); await wipe(); await wipe("b:");
      // 拼音打到一半就切走。
      act("type niha"); await wait(300); act("b:focus"); await wait(500); check(await draft("shijie ", "b:"), "拼音打一半切走，别处不受影响", [act("float"), read("b")]); act("b:type {ENTER}"); check(await until(() => read("b") === "Hello there, world", 4000), "拼音打一半切走，别处填对", read("b")); await wipe("b:");
      act("focus"); await wait(500); await wipe(); check(await draft("nihao "), "切回来还能打字", [act("float"), text()]); act("type {ENTER}"); check(await until(() => text() === "Hello there", 4000), "切回来还能填", text()); await wipe();
      for (let i = 0; i < 4; i++) { act("b:focus"); act("b:keys nihao "); act("focus"); act("keys shijie "); }
      await wait(1500); act("type {ENTER}"); check(await until(() => /^Hello there, world$/.test(text()), 5000), "来回快切四次：还能填对", [text(), read("b")]); await wipe(); await wipe("b:");
      await draft("nihao "); act("minimize"); await wait(700); check(!visible(), "最小化：浮窗收起", act("float")); act("restore"); check(await until(visible, 3000), "还原：那句还在", act("float")); act("type {ENTER}"); check(await until(() => text() === "Hello there", 4000), "还原后能填", text()); await wipe();
      toggle(); await wait(800); act("b:type nihao "); check(await until(() => read("b") === "你好", 3000), "关掉翻译：别的程序也一起关", read("b")); await wipe("b:"); toggle(); await wait(800);
    } finally { other.kill(); }
  });
  await step("popup 快捷键", async () => {
    let popup = false; for (let i = 0; i < 8; i++) { act("keys nihao "); act("hotkey"); await wait(250); popup ||= act("popup") === "true"; }
    check(!popup, "边打字边按快捷键：旧弹窗不出来"); await wait(500); await wipe();
    ps(`(New-Object -ComObject Shell.Application).ToggleDesktop()`); await wait(800); act("hotkey"); await wait(1200); check(act("popup") === "false", "在桌面按快捷键：旧弹窗不出来"); act("hotkey"); await wait(500); ps(`(New-Object -ComObject Shell.Application).ToggleDesktop()`); act("focus");
  });
  await step("edge 浏览器", async () => {
    const { chromium } = await import("playwright-core"); const edge = await chromium.launch({ channel: "msedge", headless: false, args: ["--window-position=80,60", "--window-size=900,640"] });
    try {
      const html = (t) => `<title>KoyunWebTest ${t}</title><style>textarea,div{width:500px;height:80px;border:1px solid #555;margin:12px}</style><textarea id=a></textarea><div id=b contenteditable></div>`;
      const ctx = await edge.newContext({ viewport: null }); const one = await ctx.newPage(); await one.setContent(html(1)); const get = (p, id) => p.locator(id).evaluate((e) => (e.value ?? e.innerText).trim());
      const clean = async (p) => p.evaluate(() => { a.value = ""; b.textContent = ""; });
      act("web-focus"); await one.click("#a"); await wait(1500);
      if (!(await until(async () => { act("web-type nihao "); return until(visible, 1500); }, 15000))) throw new Error(`浮窗没有出来 ${act("float")} ${await get(one, "#a")}`);
      act("web-type {ESC}"); await wait(500); await clean(one);
      act("web-type nihao "); await until(visible); await one.click("#b"); await wait(700); act("web-type shijie "); await wait(2000); act("web-type {ENTER}"); await wait(1500);
      check((await get(one, "#a")) === "" && /world$/.test(await get(one, "#b")), "网页里换输入框：填进当前这个框", [await get(one, "#a"), await get(one, "#b"), seen.at(-1)?.text]); act("web-type {ESC}"); await clean(one);
      await one.click("#a"); act("web-type nihao "); await until(visible); const two = await ctx.newPage(); await two.setContent(html(2)); await two.bringToFront(); await two.click("#a"); await wait(800);
      act("web-type shijie "); check(await until(visible, 3000), "换标签页：能接着打字翻译", act("float")); await wait(2000); act("web-type {ENTER}"); await wait(1500); check(/world$/.test(await get(two, "#a")) && (await get(one, "#a")) === "", "换标签页：填进当前页", [await get(one, "#a"), await get(two, "#a"), seen.at(-1)?.text]); act("web-type {ESC}"); await clean(two);
      act("web-type nihao "); await until(visible); await two.reload().catch(() => {}); await two.setContent(html(3)); await two.click("#b"); await wait(800); act("web-type shijie "); await wait(2000); act("web-type {ENTER}"); await wait(1500); check(/world$/.test(await get(two, "#b")), "网页刷新后：能打字、能填", [await get(two, "#b"), act("float"), seen.at(-1)?.text]);
    } finally { await edge.close(); }
  });
}
/** 不看说明的人：连点、右键、点错再拖走、不耐烦地一直按、中英混打、打错回头改、贴着屏幕边、句子特别长。 */
async function human() {
  toggle(); await wait(1200); const draft = async (what) => { act(`type ${what}`); return until(visible); };
  const step = async (name, f) => { try { await f(); } catch (e) { check(false, `${name}：中断`, e.message); } slow = 0; shot(`h-${name}`); await wipe(); };
  const is = async (want, what, ms = 4000) => check(await until(() => text() === want, ms), what, [text(), act("float"), seen.at(-1)?.text]);
  const stays = async (want, what) => { await wait(1200); check(text() === want, what, [text(), act("float")]); };
  await step("click", async () => {
    await draft("nihao "); await wait(1500); act("click-float original x2"); await is("你好", "连点两下“填原文”"); await stays("你好", "连点两下：只填一次"); await wipe();
    await draft("nihao "); await wait(1500); act("click-float fill x2"); await is("Hello there", "连点两下“填译文”"); await stays("Hello there", "连点两下：没有填两遍，也没有发送"); act("keys shijie "); await until(visible); await wait(1200); act("keys +{ENTER}"); await is("Hello there世界", "连点以后接着打：接在后面，光标没被挪走"); await wipe();
    await draft("nihao "); await wait(1500); act("click-float original right"); await wait(500); check(text() === "" && visible(), "点右键：什么都不发生，那句还在", [text(), act("float")]);
    act("click-float fill drag original"); await wait(1200); check(["", "Hello there"].includes(text()), "按在“填译文”上滑到别处再松开：不会填成别的", text()); await wipe();
    await draft("nihao "); await wait(1500); act("click-float original"); await is("你好", "点完按钮"); act("keys shijie "); check(await until(visible, 3000), "点完按钮不用再点输入框，接着就能打", [text(), act("float")]); await wait(1200); act("keys {ENTER}"); await is("你好Hello there, world", "接在后面填"); });
  await step("composing", async () => {
    await draft("nihao "); await wait(1200); act("keys shij"); await wait(500); shot("h-composing-before"); act("click-float original"); await wait(1200); const t = text();
    check(/^你好/.test(t) && !/Hello/.test(t), "下一个词拼到一半就点“填原文”：填的是中文", [t, act("float")]);
    act("keys shijie "); await until(visible); await wait(1200); act("keys +{ENTER}"); await is("你好世界", "丢掉的字母不会混进下一个词"); await wipe();
    slow = 1500; await draft("nihao "); act("keys {ENTER}"); act("keys shij"); await wait(2500); act("keys ie "); await wait(2500); check(!/shij/.test(text()) && (visible() || /世界|world/.test(text())), "等译文时接着拼下一个词：拼到一半不会被打断", [text(), act("float")]); });
  await step("impatient", async () => {
    slow = 1500; await draft("nihao "); for (let i = 0; i < 4; i++) { act("keys {ENTER}"); await wait(120); } await is("Hello there", "等不及连按四下 Enter：只填一次", 6000); await stays("Hello there", "连按 Enter：没有误发"); await wipe();
    await draft("nihao "); await wait(1000); act("keys {ENTER}"); const end = Date.now() + 6000; while (!text() && Date.now() < end) act("keys {ENTER}"); await wait(800); check(text() === "Hello there", "一直按 Enter 直到译文出来：最后那一下不会把消息发出去", text()); });
  await step("mixed", async () => {
    await draft("nihao "); act("keys {SHIFT}"); await wait(300); act("keys abc 15"); act("keys {SHIFT}"); await wait(300); act("keys shijie "); await wait(1500); act("type +{ENTER}"); await is("你好abc 15世界", "中间按 Shift 打英文和数字"); await wipe();
    await draft("nihao "); for (let i = 0; i < 3; i++) act("keys {BACK}"); await wait(400); check(!visible(), "退格退过头：浮窗收起", act("float")); check(await draft("shijie "), "退格退光了重新打"); act("type +{ENTER}"); await is("世界", "重新打的那句"); });
  await step("oldtext", async () => {
    act("keys nihao "); await wait(900); act("keys +{ENTER}"); await is("你好", "先有一句"); await draft("shijie "); await wait(1200); act("keys {ENTER}"); await is("你好Hello there, world", "接在已有文字后面"); act("keys ^z"); await wait(600); check(!/ACP/.test(text()), "Ctrl+Z 不会出乱子", text()); });
  await step("long", async () => {
    for (let i = 0; i < 24; i++) act("keys nihaoshijie "); await until(visible); await wait(1500); shot("h-long-open"); const all = "你好世界".repeat(24), f = act("float").split(" ").map(Number);
    check(f[0] >= 0 && f[1] >= 0 && f[2] <= 1024 && f[3] <= 768, "很长的一句：浮窗没有出屏幕", f); act("click-float original"); await is(all, "很长的一句：点“填原文”一字不少", 8000); });
  await step("corner", async () => {
    act("move 700 600"); await wait(800); await draft("nihao "); await wait(1500); shot("h-corner-open"); const f = act("float").split(" ").map(Number); check(f[2] <= 1024 && f[3] <= 768, "窗口在屏幕右下角：浮窗完整露出来", f);
    act("click-float original"); await is("你好", "在屏幕角落点“填原文”"); await wipe(); await draft("nihao "); await wait(1500); act("move 60 60"); await wait(900); act("keys {ENTER}"); await is("Hello there", "写到一半挪了窗口：照样能填"); });
}
/** 安装好的设置窗口：打字设置真的写进输入法，关掉后不留进程。 */
async function settingsWindow() {
  const { chromium } = await import("playwright-core"); const reg = "(Get-ItemProperty 'HKLM:\\SOFTWARE\\Koyun\\KoyunKeyboard')"; const exe = path.join(path.dirname(ps(`${reg}.ServerPath`).trim()), "KoyunTranslate.exe"); const prefs = path.join(ps(`${reg}.DataDir`).trim(), "preferences.json");
  const running = () => ps(`@(Get-Process KoyunTranslate -ErrorAction SilentlyContinue).Count`).trim(); const close = () => ps(`Get-Process KoyunTranslate -ErrorAction SilentlyContinue | ForEach-Object { [void]$_.CloseMainWindow() }`); const value = () => JSON.parse(fs.readFileSync(prefs, "utf8")).preferences;
  close(); check(await until(() => running() === "0", 10000), "设置窗口关掉就退出，后台没有它的进程", running()); check(value().candidate_layout === "horizontal", "默认横排候选", value().candidate_layout);
  const policy = "HKLM\\Software\\Policies\\Microsoft\\Edge\\WebView2\\AdditionalBrowserArguments"; execFileSync("reg", ["add", policy, "/v", "KoyunTranslate.exe", "/d", "--remote-debugging-port=9333", "/f"]);
  let browser;
  try {
    spawn(exe, [], { stdio: "inherit" }); browser = await until(() => chromium.connectOverCDP("http://127.0.0.1:9333", { timeout: 5000 }), 40000); const s = await until(() => browser.contexts()[0].pages()[0], 10000); s.setDefaultTimeout(10000);
    await s.getByRole("button", { name: "打字", exact: true }).click(); check(await s.getByText("还不是默认输入法").count() === 0, "已经在用 Koyun，不再提示设为默认"); await s.getByRole("combobox", { name: "候选词排列" }).selectOption("vertical"); check(await until(() => value().candidate_layout === "vertical", 5000), "设置窗口改竖排：输入法收到了", value().candidate_layout);
    await s.getByRole("combobox", { name: "一页几个词" }).selectOption("5"); check(await until(() => value().candidate_page_size === 5, 5000), "接着再改一项也能存", value().candidate_page_size); await wait(800); shot("6-settings");
    act("keys nihao"); await wait(1200); shot("7-vertical"); act("type {ESC}"); await s.getByRole("combobox", { name: "候选词排列" }).selectOption("horizontal"); check(await until(() => value().candidate_layout === "horizontal", 5000), "改回横排"); check(!(await s.getByRole("alert").count()), "没有报错", await s.getByRole("alert").allInnerTexts());
    close(); check(await until(() => running() === "0", 10000), "关窗口后进程退出", running());
  } finally { await browser?.close().catch(() => {}); execFileSync("reg", ["delete", policy, "/v", "KoyunTranslate.exe", "/f"]); }
}
const footprint = () => ps(`$t=0; foreach ($d in "$env:ProgramFiles\\koyun-keyboard","\${env:ProgramFiles(x86)}\\koyun-keyboard","$env:windir\\System32\\IME\\koyun-keyboard","$env:LOCALAPPDATA\\koyun-keyboard") { $s=(Get-ChildItem $d -Recurse -File -ErrorAction SilentlyContinue | Measure-Object Length -Sum).Sum/1MB; $t+=$s; "占用 {0:N1} MB  $d" -f $s }; "占用 {0:N1} MB  合计" -f $t; Get-Process | Where-Object { $_.Name -match 'Metasequoia|Koyun|msime' } | ForEach-Object { "进程 {0} 私有 {1:N1} MB" -f $_.Name, ($_.PrivateMemorySize64/1MB) }`);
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

  if (process.env.KOYUN_SUITE === "switch") { await switching(); } else if (process.env.KOYUN_SUITE === "human") { await human(); } else {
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

  // 某个程序里不翻译：翻译开着也直接上屏，去掉规则马上恢复。
  configure({ app_rules: [{ exe: "selftest.exe", disabled: true }] }); check(act("reload") === "1", "通知输入法服务设置变了，快捷键可用"); await wait(1000);
  act("type nihao "); check(await until(() => text() === "你好") && !visible(), "停用的程序里：直接上屏，不出浮窗", [text(), act("float")]); await clear();
  configure(); act("reload"); await wait(1000); act("type nihao "); check(await until(visible), "去掉停用：又能翻译", [text(), act("float")]); act("type {ESC}"); await wait(400);

  const n = seen.length; toggle(); await wait(1200); act("type nihao "); check(await until(() => text() === "你好") && !visible(), "关掉翻译：恢复直接上屏", text()); await wait(1200); check(seen.length === n, "关掉后不再联网");
  // 单独的标点会让 Server 断开重连一次：快打、慢打都不能丢字。
  for (const [name, keys] of [["一口气打完", ["nihao ,shijie .nihao ,shijie ."]], ["标点后停一下", ["nihao ,", "shijie .", "nihao ,", "shijie ."]]]) { await clear(); for (const k of keys) { act(`type ${k}`); await wait(1200); } check(await until(() => text() === "你好，世界。你好，世界。"), `关着翻译，${name}：标点前后不丢字`, text()); }
  await settingsWindow(); console.log(footprint());
  }
} catch (e) { check(false, "流程中断", e.message); }
finally {
  shot("end");
  if (failed) console.log(ps(`$d = (Get-ItemProperty 'HKLM:\\SOFTWARE\\Koyun\\KoyunKeyboard').DataDir; $d; Get-ChildItem $d | Format-Table Name,Length | Out-String; Get-Process | Where-Object { $_.Name -match 'Metasequoia|Koyun|msime' } | Format-Table Id,Name,SessionId | Out-String; Get-ChildItem -Recurse "$d\\logs" -ErrorAction SilentlyContinue | ForEach-Object { "---- $($_.FullName)"; Get-Content $_.FullName -Encoding utf8 -Tail 400 | Select-String 'Koyun|koyun-draft|Key without|local-reset|deferred-replay' | Select-Object -Last 120 | Out-String -Width 300 }`));
  target?.kill(); server.close();
}
console.log(failed ? `${failed} FAILED` : "ALL OK"); process.exit(failed ? 1 : 0);
