// 在真实 Chromium 里跑构建好的界面，只替换 Tauri 的进程间调用。
import http from "node:http"; import fs from "node:fs"; import path from "node:path"; import { createRequire } from "node:module";
const require = createRequire(process.env.PLAYWRIGHT_FROM ?? import.meta.url);
const { chromium } = require("playwright-core");
const dist = path.resolve(import.meta.dirname, "../dist"); const shots = process.env.SHOTS;
const types = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css" };
const server = http.createServer((q, r) => { const f = path.join(dist, new URL(q.url, "http://x").pathname); fs.readFile(f, (e, b) => { r.writeHead(e ? 404 : 200, { "content-type": types[path.extname(f)] ?? "" }); r.end(b); }); }).listen(0);
const base = `http://127.0.0.1:${server.address().port}`;
let failed = 0;
const check = (ok, what, got = "") => { console.log(ok ? "ok  " : "FAIL", what, ok ? "" : JSON.stringify(got)); if (!ok) failed++; };

const settings = { schema: 1, providers: [{ id: "p1", name: "Sub2API", base_url: "https://sub.example.com/v1", temperature: null, max_tokens: null, timeout_secs: 60 }],
  routes: { translate: { provider: "p1", model: "fast" }, premium: { provider: "p1", model: "best" }, writing: { provider: "", model: "" }, asr: { provider: "p1", model: "whisper-1" }, fallback: { provider: "", model: "" } },
  voice_engine: "local", voice_model: "", target_lang: "en", reverse_lang: "zh-CN", tone: "natural", custom_prompt: "", realtime: false, insert_mode: "paste", hotkeys: { input: "Ctrl+Alt+Space", reverse: "Ctrl+Alt+T", voice: "Ctrl+Alt+Y" }, paused: false, theme: "light", opacity: 100, history_enabled: false, app_rules: [], glossary: [], panel_position: null };
const boot = { settings, keys: ["p1"], languages: [["en", "英语"], ["ja", "日语"], ["zh-CN", "简体中文"]], tones: [["natural", "自然"], ["business", "商务"]], hotkey_errors: [], version: "0.1.0" };

function mock(boot) {
  const cbs = {}, events = {}; let n = 0;
  window.calls = []; window.fail = {}; window.delay = 30; window.reply = (t) => `EN(${t})`;
  const label = new URLSearchParams(location.search).get("view") ?? "input";
  // 与 Tauri 一致：没写明窗口的监听（Any）会收到发给所有窗口的消息。
  window.fire = (name, payload, to = label) => (events[name] ?? []).forEach(([id, t]) => { if (t.kind === "Any" || t.label === to) cbs[id]({ event: name, id, payload }); });
  const cancelled = new Set(); const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label }, currentWebview: { label, windowLabel: label } },
    transformCallback(f) { const id = ++n; cbs[id] = f; return id; }, unregisterCallback(id) { delete cbs[id]; },
    async invoke(cmd, a) {
      if (cmd === "plugin:event|listen") { (events[a.event] ??= []).push([a.handler, a.target]); return a.handler; }
      if (cmd.startsWith("plugin:")) { window.calls.push([cmd]); return; }
      window.calls.push([cmd, JSON.parse(JSON.stringify(a ?? {}))]);
      if (window.fail[cmd]) throw window.fail[cmd];
      if (cmd === "bootstrap") return structuredClone(boot);
      if (cmd === "save_settings") { boot.settings = structuredClone(a.settings); return; }
      if (cmd === "set_key") { boot.keys.push(a.provider); setTimeout(() => window.fire("settings")); return; }
      if (cmd === "list_models") return window.models ?? ["best", "fast", "gpt-image-1", "text-embedding-3-large", "whisper-1"];
      if (cmd === "test_model") return "0.8 秒：Hello";
      if (cmd === "history") return [];
      if (cmd === "voice_start") return window.installed ?? true;
      if (cmd === "voice_models") return { available: true, selected: "m1", models: [["m1", "中英流式", 133895136, 5e8], ["m2", "高精度", 841730611, 15e8]].map(([id, title, size, memory]) => ({ id, title, description: "说明", languages: ["zh", "en"], installed: id === "m1" && (window.installed ?? true), installed_size: size, archive_size: size, memory, license_spdx: "Apache-2.0", license_source: "", license_notice: "来源", import_files: [{ name: "a.tar.bz2", url: "https://github.com/x/a.tar.bz2" }] })) };
      if (cmd === "voice_model_install") {
        for (let i = 0; i < 3; i++) { await wait(window.delay); cbs[a.onProgress.id]({ index: i, message: { stage: "download", downloaded: i * 50, total: 100 } }); while (i === 1 && window.hold) await wait(20); }
        await wait(window.delay * 10); window.installed = true; return true;
      }
      if (cmd === "voice_stop") { await wait(window.delay); return "说的话"; }
      if (cmd === "insert") return { confirmed: window.confirmed ?? true };
      if (cmd === "cancel") { cancelled.add(a.id); return; }
      if (cmd === "translate") {
        const full = window.reply(a.req.text), id = a.onText.id; let i = 0;
        for (const part of [full.slice(0, 3), full]) { await wait(window.delay); if (cancelled.has(a.req.id)) throw "已取消"; cbs[id]({ index: i++, message: part }); }
        await wait(window.delay); if (cancelled.has(a.req.id)) throw "已取消";
        return { text: full, model: "fast", missing: window.missing ?? [] };
      }
    },
  };
}

const browser = await chromium.launch();
async function open(view, over = {}, size = { width: 460, height: 420 }) {
  const page = await browser.newPage({ viewport: size });
  page.on("pageerror", (e) => check(false, `${view} 页面报错`, e.message));
  await page.addInitScript(mock, { ...boot, ...over, settings: { ...settings, ...over.settings } });
  await page.goto(`${base}/index.html?view=${view}`); await page.waitForSelector(view === "settings" ? "nav" : ".card");
  const calls = (name) => page.evaluate((n) => window.calls.filter((c) => c[0] === n).map((c) => c[1]), name);
  const fire = (name, p) => page.evaluate(([n, p]) => window.fire(n, p), [name, p]);
  const shot = (name) => shots && page.screenshot({ path: `${shots}/${name}.png` });
  return { page, calls, fire, shot, src: page.getByLabel("原文", { exact: true }), out: page.getByLabel("译文", { exact: true }) };
}
const target = { app: "WeChat.exe", voice: false, password: false, elevated: false, disabled: false, target_lang: "en", tone: "natural" };

async function inputFlow() {
  const t = await open("input"); await t.fire("open", target);
  await t.src.fill("你好，今天可以发货吗？"); await t.src.press("Enter"); await t.src.pressSequentially("谢谢");
  check((await t.src.inputValue()).includes("\n"), "Enter 只换行"); check((await t.calls("translate")).length === 0, "没按翻译前不发送文字");
  await t.src.press("Control+Enter"); await t.page.getByRole("button", { name: "填入" }).waitFor();
  check((await t.out.inputValue()).startsWith("EN(你好"), "显示译文"); check((await t.calls("insert")).length === 0, "翻译完不自动填入"); await t.shot("input");
  await t.src.press("End"); await t.src.pressSequentially("！");
  check(await t.page.getByRole("button", { name: "填入" }).count() === 0, "原文改过后旧译文不能填入"); await t.shot("stale");
  await t.src.press("Control+Enter"); await t.page.getByRole("button", { name: "填入" }).waitFor();
  await t.out.fill("My own words"); await t.src.press("Control+Enter"); await t.page.waitForFunction(() => window.calls.some((c) => c[0] === "insert"));
  const [i] = await t.calls("insert"); check(i.text === "My own words" && i.targetLang === "en", "填入用户改过的译文，只含译文", i);
  await t.page.waitForFunction(() => document.querySelector(".source").value === ""); check(true, "填入后清空");
  await t.page.close();
}
async function composition() {
  const t = await open("input", { settings: { realtime: true } }); await t.fire("open", target); await t.src.focus();
  const cdp = await t.page.context().newCDPSession(t.page);
  await cdp.send("Input.imeSetComposition", { text: "ni hao", selectionStart: 6, selectionEnd: 6 }); await t.page.waitForTimeout(800);
  check((await t.calls("translate")).length === 0, "选词期间不翻译");
  await t.page.evaluate(() => { const el = document.querySelector(".source"); el.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", ctrlKey: true, isComposing: true, bubbles: true })); el.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", isComposing: true, bubbles: true })); });
  check((await t.calls("translate")).length === 0 && (await t.calls("hide")).length === 0, "选词时的 Enter 和 Esc 归输入法");
  await cdp.send("Input.insertText", { text: "你好" }); await t.page.waitForFunction(() => window.calls.some((c) => c[0] === "translate"), null, { timeout: 3000 });
  await t.page.waitForTimeout(900); const c = await t.calls("translate"); check(c.length === 1 && c[0].req.text === "你好", "上屏后边写边译一次", c); await t.page.close();
}
async function races() {
  const t = await open("input"); await t.fire("open", target); await t.page.evaluate(() => { window.delay = 150; });
  await t.src.fill("第一"); await t.src.press("Control+Enter"); await t.page.waitForTimeout(200); await t.src.fill("第二"); await t.src.press("Control+Enter");
  await t.page.getByRole("button", { name: "填入" }).waitFor(); await t.page.waitForTimeout(300); check(await t.out.inputValue() === "EN(第二)", "迟到的旧结果不覆盖新译文", await t.out.inputValue());
  await t.src.fill("第三"); await t.src.press("Control+Enter"); await t.page.waitForTimeout(200); await t.src.press("Escape"); await t.page.waitForTimeout(400);
  check(await t.out.inputValue() === "" && (await t.calls("hide")).length === 0, "Esc 先停止翻译"); await t.src.press("Escape"); check((await t.calls("hide")).length === 1, "再按 Esc 关闭");
  await t.page.evaluate(() => { window.delay = 10; window.fail.translate = "API Key 无效或没有权限（401）"; }); await t.src.press("Control+Enter"); await t.page.getByRole("alert").waitFor();
  check((await t.page.getByRole("alert").innerText()).includes("401") && await t.src.inputValue() === "第三", "出错时说明原因并保留原文"); await t.shot("error"); await t.page.close();
}
async function refusal() {
  const t = await open("input"); await t.fire("open", { ...target, password: true }); await t.src.fill("密码"); await t.src.press("Control+Enter");
  check((await t.calls("translate")).length === 0 && await t.page.getByRole("button", { name: "翻译", exact: true }).isDisabled(), "密码框不翻译");
  await t.fire("open", target); await t.src.press("Control+Enter"); await t.page.getByRole("button", { name: "填入" }).waitFor();
  await t.page.evaluate(() => { window.fail.insert = "原来的窗口已经关闭"; }); await t.src.press("Control+Enter"); await t.page.getByRole("alert").waitFor();
  check(await t.out.inputValue() === "EN(密码)", "填入失败保留译文");
  await t.page.evaluate(() => { window.fail = {}; window.confirmed = false; }); await t.src.press("Control+Enter"); await t.page.getByText("没看到对方程序读取").waitFor(); check(await t.out.inputValue() !== "", "未确认时保留译文并提示");
  await t.page.close();
}
async function voice() {
  const t = await open("input"); await t.fire("open", { ...target, voice: true }); await t.page.getByRole("button", { name: "说完了" }).waitFor(); await t.shot("voice");
  await t.fire("open", { ...target, voice: true }); await t.page.getByRole("button", { name: "填入" }).waitFor();
  check(await t.src.inputValue() === "说的话" && await t.out.inputValue() === "EN(说的话)" && (await t.calls("insert")).length === 0, "语音识别后自动翻译，不自动填入"); await t.page.close();
}
async function noTranslate() {
  const t = await open("input", { settings: { providers: [], routes: { ...settings.routes, translate: { provider: "", model: "" } } } }); await t.fire("open", target);
  await t.src.fill("妈，晚上回家吃饭"); await t.shot("plain"); await t.page.getByRole("button", { name: "填原文" }).click();
  await t.page.waitForFunction(() => window.calls.some((c) => c[0] === "insert")); const a = (await t.calls("insert"))[0];
  check(a.text === "妈，晚上回家吃饭" && a.original === true && (await t.calls("translate")).length === 0, "不用翻译时直接填原文，不联网，没配 AI 也能用");
  await t.src.fill("好的"); await t.src.press("Control+Shift+Enter"); await t.page.waitForFunction(() => window.calls.filter((c) => c[0] === "insert").length === 2);
  check((await t.calls("insert"))[1].text === "好的" && (await t.calls("translate")).length === 0, "Ctrl+Shift+Enter 填原文");
  await t.fire("open", { ...target, disabled: true }); await t.src.fill("x"); await t.src.press("Control+Shift+Enter"); check((await t.calls("insert")).length === 2, "停用的程序里什么都不填"); await t.page.close();
  const r = await open("reverse"); await r.fire("open", { text: "", auto: false, disabled: "Bank.exe", lang: "zh-CN" }); await r.page.getByText("停用了 Bank.exe").waitFor(); check((await r.calls("translate")).length === 0, "停用的程序里不读选中文字"); await r.page.close();
  const s = await open("settings", {}, { width: 760, height: 640 }); await s.page.getByLabel("暂停翻译快捷键").check(); await s.page.getByRole("button", { name: "保存" }).click(); await s.page.waitForFunction(() => window.calls.some((c) => c[0] === "save_settings"));
  check((await s.calls("save_settings"))[0].settings.paused === true, "设置里可以暂停全部快捷键"); await s.page.close();
}
async function limits() {
  const t = await open("input"); const go = t.page.getByRole("button", { name: "翻译", exact: true });
  await t.src.fill("字".repeat(8001)); await t.page.getByRole("alert").waitFor(); await t.shot("limit");
  check((await t.src.inputValue()).length === 8001 && (await t.page.getByRole("alert").innerText()).includes("超出 1 字") && await go.isDisabled(), "超长时不截断，提示字数并禁止翻译");
  await t.src.press("Control+Enter"); check((await t.calls("translate")).length === 0, "超长时 Ctrl+Enter 也不发送");
  await t.src.fill("字".repeat(7999) + "👋"); await t.page.getByText("8000 / 8000 字").waitFor(); await go.click(); await t.page.getByRole("button", { name: "填入" }).waitFor();
  check((await t.calls("translate"))[0].req.text.length === 8001, "正好 8000 字可以翻译，表情算一个字"); await t.page.getByRole("button", { name: "填入" }).click();
  await t.page.waitForFunction(() => window.calls.some((c) => c[0] === "insert")); check((await t.calls("insert"))[0].text.length === 8005, "长译文完整填入"); await t.page.close();
  const r = await open("reverse"); await r.fire("open", { text: "x".repeat(9000), auto: true, lang: "zh-CN" }); await r.page.getByText("超出 1000 字").waitFor();
  check((await r.calls("translate")).length === 0, "选中的外语超长时不偷偷只译前半"); await r.page.close();
}
async function localVoice() {
  const t = await open("input"); await t.page.evaluate(() => { window.installed = false; window.hold = true; }); await t.src.fill("前文");
  const mic = t.page.getByRole("button", { name: "语音", exact: true });
  await mic.click(); await t.page.getByRole("button", { name: "下载", exact: true }).waitFor(); await t.shot("voice-download");
  check((await t.calls("voice_model_install")).length === 0 && (await t.page.getByRole("status").innerText()).includes("134 MB"), "没有模型时先问，不自动下载");
  await t.page.getByRole("button", { name: "下载", exact: true }).click(); await t.page.getByText("正在下载 50%").waitFor(); await t.page.evaluate(() => { window.hold = false; });
  await t.page.getByText("识别模型装好了").waitFor(); await mic.click(); await t.page.getByRole("button", { name: "说完了" }).waitFor();
  await t.fire("voice-partial", "边说"); await t.fire("voice-partial", "边说边出字"); await t.page.waitForFunction(() => document.querySelector("textarea").value.endsWith("边说边出字")).catch(() => {}); await t.shot("voice-partial");
  check(await t.src.inputValue() === "前文\n边说边出字" && await t.src.evaluate((e) => e.readOnly), "边说边出字，接在已有原文后面");
  await t.page.keyboard.press("Escape");
  check(await t.src.inputValue() === "前文" && (await t.calls("voice_cancel")).length === 1, "Esc 取消录音并恢复原文");
  await t.fire("voice-partial", "迟到的字"); check(await t.src.inputValue() === "前文", "取消后不接受迟到的识别结果"); await t.page.close();
}
async function voiceSettings() {
  const t = await open("settings", {}, { width: 760, height: 640 }); await t.page.getByRole("button", { name: "语音", exact: true }).click();
  await t.page.getByText("中英流式").waitFor(); await t.shot("voice-settings");
  await t.page.getByRole("button", { name: "下载", exact: true }).click(); await t.page.getByText("已装好").waitFor();
  await t.page.getByRole("button", { name: "保存" }).click(); await t.page.waitForFunction(() => window.calls.some((c) => c[0] === "save_settings"));
  check((await t.calls("save_settings"))[0].settings.voice_model === "m2", "装好的模型设为使用中");
  await t.page.getByLabel("在哪里识别").selectOption("online"); check(await t.page.getByLabel("在线语音识别模型").inputValue() === "whisper-1", "可以改用在线识别"); await t.page.close();
}
async function reverse() {
  const t = await open("reverse"); await t.fire("open", { text: "Can you ship today?", auto: true, lang: "zh-CN" }); await t.page.getByRole("button", { name: "复制译文" }).waitFor();
  const [c] = await t.calls("translate"); check(c.req.kind === "reverse" && c.req.target_lang === "zh-CN", "选中文字自动译回中文", c); await t.shot("reverse");
  await t.fire("open", { text: "clipboard secret", auto: false, lang: "zh-CN" }); await t.page.waitForTimeout(200); check((await t.calls("translate")).length === 1, "剪贴板内容要用户确认才发送"); await t.page.close();
}
async function pickModel(t) {
  const box = t.page.getByRole("combobox", { name: "翻译模型", exact: true }), opts = t.page.locator("[role=listbox] [role=option]");
  await box.click(); const all = await opts.allInnerTexts(); check(all.join() === "best,fast,gpt-image-1,text-embedding-3-large,whisper-1" && await t.page.getByText("看起来不是文字模型").isVisible(), "文字模型排前面，其余不隐藏", all); await t.shot("models");
  await opts.filter({ hasText: "best" }).click(); await box.click(); check(await opts.count() === 5 && await opts.last().evaluate((e) => { const r = e.getBoundingClientRect(); return e.contains(document.elementFromPoint(r.x + 20, r.y + 8)); }), "已选了模型再点开仍显示全部");
  await box.fill("FAS"); check((await opts.allInnerTexts()).join() === "fast", "打字筛选，不分大小写"); await box.press("ArrowDown"); await box.press("Enter"); check(await box.inputValue() === "fast", "键盘选择");
  await box.fill("my-own-model"); await t.page.getByText("会按你填的名字使用").waitFor(); check(true, "列表里没有的可以手填"); await box.fill("fast"); await box.press("Escape");
}
async function reopenModels() {
  const t = await open("settings", {}, { width: 860, height: 640 }); await t.page.getByRole("button", { name: "AI 服务" }).click(); const box = t.page.getByRole("combobox", { name: "翻译模型", exact: true });
  check((await t.calls("list_models")).length === 0, "打开设置时不自动联网"); await box.click(); await t.page.getByRole("option", { name: "best" }).waitFor(); check(true, "重开设置后点开模型框会自动读取"); await t.page.close();
  const f = await open("settings", {}, { width: 860, height: 640 }); await f.page.evaluate(() => { window.fail.list_models = "这个服务不支持读取模型"; }); await f.page.getByRole("button", { name: "AI 服务" }).click();
  const b = f.page.getByRole("combobox", { name: "翻译模型", exact: true }); await b.click(); await f.page.getByText("可以直接手填模型名").waitFor(); await b.fill("custom"); check(await b.inputValue() === "custom", "读不到模型时说明原因并可手填"); await f.page.close();
}
async function windowsDoNotMix() {
  const r = await open("reverse"); await r.page.evaluate((o) => window.fire("open", o, "input"), target);
  await r.fire("open", { text: "Can you ship today?", auto: true, disabled: null, lang: "zh-CN" }); await r.page.getByText("EN(Can you ship today?)").waitFor(); check(true, "用过输入面板后，看懂外语面板仍能用"); await r.page.close();
  const i = await open("input"); await i.fire("open", target); await i.page.evaluate(() => window.fire("open", { text: "x", auto: true, disabled: null, lang: "zh-CN" }, "reverse")); await i.page.waitForTimeout(200);
  check(await i.page.getByText(/^填入 /).first().isVisible(), "用过看懂外语后，输入面板还记得目标窗口"); await i.page.close();
}
async function clumsyUser() {
  const paste = (box, text) => box.evaluate((el, text) => { const d = new DataTransfer(); d.setData("text", text); el.focus(); el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: d, bubbles: true, cancelable: true })); }, text);
  const K = "sk-" + "a1b2".repeat(8), blank = { settings: { providers: [], routes: { ...settings.routes, translate: { provider: "", model: "" } } }, keys: [] };
  const t = await open("settings", blank, { width: 860, height: 640 }); await t.page.getByRole("button", { name: "添加 Sub2API" }).click(); const url = t.page.getByLabel("服务地址"), key = t.page.getByLabel(/API Key/);
  await paste(url, `model = "x"\n[model_providers.OpenAI]\nbase_url = "https://relay.example.com/v1"\nmodel_catalog_url = "https://relay.example.com/v1/models"\ntoken = "${K}"`);
  check(await url.inputValue() === "https://relay.example.com/v1" && await key.inputValue() === K, "整段配置粘进地址框，认出地址和 Key", [await url.inputValue(), await key.inputValue()]);
  await url.fill("https://keep.example.com"); await key.fill(""); await paste(url, K); check(await url.inputValue() === "https://keep.example.com" && await key.inputValue() === K, "Key 误贴进地址框，自动挪过去");
  await key.fill(""); await paste(key, "https://b.example.com/v1"); check(await url.inputValue() === "https://b.example.com/v1" && await key.inputValue() === "", "网址误贴进 Key 框，自动挪过去"); await t.page.close();
  const c = await open("settings", {}, { width: 860, height: 640 }); await c.page.getByLabel("默认译成").selectOption("ja"); await c.fire("closing"); await c.page.waitForFunction(() => window.calls.some((x) => x[0] === "close_settings"));
  check((await c.calls("save_settings"))[0]?.settings.target_lang === "ja", "没点保存就关窗口，自动保存"); await c.page.close();
  const e = await open("settings", {}, { width: 860, height: 640 }); await e.page.evaluate(() => { window.fail.save_settings = "服务地址无效"; }); await e.page.getByLabel("默认译成").selectOption("ja"); await e.fire("closing"); await e.page.getByText("还没保存").waitFor();
  check((await e.calls("close_settings")).length === 0, "存不了时不关窗口，并说明原因"); await e.page.close();
  const d = await open("input"); await d.fire("open", { ...target, app: "" }); await d.src.fill("你好"); await d.src.press("Control+Enter"); const cp = d.page.getByRole("button", { name: "复制", exact: true }); await cp.waitFor(); await d.shot("desktop");
  await d.src.press("Control+Enter"); await d.page.getByText("译文已复制").waitFor(); check((await d.calls("insert")).length === 0, "在桌面按快捷键，不会填给上一个聊天窗口，改为复制"); await d.page.close();
  const w = await open("input"); await w.fire("open", target); await w.src.fill("给客户的话"); await w.src.press("Control+Enter"); await w.page.getByRole("button", { name: "填入" }).waitFor(); await w.fire("open", { ...target, app: "Telegram.exe" }); await w.page.getByRole("button", { name: "翻译", exact: true }).waitFor();
  await w.src.press("Enter"); check((await w.calls("insert")).length === 0, "换了软件，旧译文不能直接填"); await w.page.close();
  const h = await open("input", { hotkey_errors: ["语音输入：Ctrl+Alt+Y 已被其他程序占用，请换一组"] }); await h.fire("open", target); await h.page.getByText("已被其他程序占用").waitFor(); check(true, "快捷键被占用时面板会说明"); await h.page.close();
}
async function settingsFlow() {
  const t = await open("settings", { settings: { providers: [], routes: { ...settings.routes, translate: { provider: "", model: "" } } }, keys: [] }, { width: 860, height: 640 });
  await t.page.getByRole("button", { name: "添加 Sub2API" }).click(); await t.page.getByLabel("服务地址").fill("https://sub.example.com"); await t.page.getByLabel(/API Key/).fill("k-secret");
  await t.page.getByRole("button", { name: "保存并读取模型" }).click(); await t.page.getByText("读到 5 个模型").waitFor();
  const saves = await t.calls("save_settings"); check(saves.length === 1 && !JSON.stringify(saves).includes("k-secret"), "Key 不进设置文件"); check(await t.page.getByLabel(/API Key/).inputValue() === "", "保存后清掉输入框里的 Key");
  check((await t.calls("list_models")).length === 1, "保存 Key 后自动读取模型");
  check(await t.page.getByLabel("翻译用的服务").inputValue() !== "", "第一个服务自动用于翻译"); await pickModel(t); await t.page.getByRole("button", { name: "测试翻译模型" }).click(); await t.page.getByText("0.8 秒").waitFor(); check(true, "测试模型"); await t.shot("settings-ai");
  await t.page.getByRole("button", { name: "快捷键" }).click(); const h = t.page.getByLabel("翻译输入快捷键"); await h.press("A"); check(await h.inputValue() === "Ctrl+Alt+Space", "单个字母不能当全局快捷键"); await h.press("Control+Shift+KeyK"); check(await h.inputValue() === "Ctrl+Shift+K", "录入快捷键", await h.inputValue());
  await t.page.getByRole("button", { name: "词典" }).click(); await t.page.getByRole("button", { name: "添加词条" }).click(); await t.page.getByLabel("原词").fill("科云"); await t.page.getByLabel("译法").fill("Koyun"); await t.page.getByRole("button", { name: "保存", exact: true }).click(); await t.page.getByText("已保存", { exact: true }).waitFor();
  const last = (await t.calls("save_settings")).at(-1).settings; check(last.glossary[0].target === "Koyun" && last.hotkeys.input === "Ctrl+Shift+K", "保存词典和快捷键");
  for (const n of ["常规", "应用规则", "隐私与历史", "关于"]) { await t.page.getByRole("button", { name: n }).click(); await t.shot(`settings-${n}`); }
  await t.page.getByRole("button", { name: "隐私与历史" }).click(); await t.page.getByRole("button", { name: "清除全部数据" }).click(); check((await t.calls("clear_all_data")).length === 0, "清除数据要二次确认"); await t.page.close();
}
async function dark() { const t = await open("input", { settings: { theme: "dark" } }); await t.fire("open", target); await t.src.fill("你好"); await t.src.press("Control+Enter"); await t.page.getByRole("button", { name: "填入" }).waitFor(); await t.shot("dark"); await t.page.close(); }

await Promise.all([inputFlow, composition, races, refusal, noTranslate, limits, voice, localVoice, voiceSettings, reverse, reopenModels, windowsDoNotMix, clumsyUser, settingsFlow, dark].map((f) => f().catch((e) => check(false, f.name, e.message.slice(0, 600)))));
await browser.close(); server.close(); console.log(failed ? `${failed} FAILED` : "ALL OK"); process.exit(failed ? 1 : 0);
