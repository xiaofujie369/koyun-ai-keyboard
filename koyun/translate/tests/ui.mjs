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
  routes: { translate: { provider: "p1", model: "fast" }, fallback: { provider: "", model: "" } },
  target_lang: "en", tone: "natural", custom_prompt: "", hotkeys: { input: "Ctrl+Alt+Space" }, theme: "light", history_enabled: false, app_rules: [], glossary: [] };
const typing = { scheme: "quanpin", shuangpin_profile: "xiaohe", wubi_profile: "wubi86", default_ime_mode: "chinese", candidate_layout: "horizontal", candidate_page_size: 9, candidate_font_size: 16, candidate_theme: "follow", fuzzy_pinyin: { enabled: false, rules: [] }, learning: true, chinese_punctuation: true, smart_punctuation: false, traditional_chinese_output: false, floating_toolbar: { enabled: true, x: 5 } };
const boot = { settings, keys: ["p1"], languages: [["en", "英语"], ["ja", "日语"], ["zh-CN", "简体中文"]], tones: [["natural", "自然"], ["business", "商务"]], hotkey_ok: true, ime: "ready", version: "0.2.1", typing };

function mock(boot) {
  const cbs = {}, events = {}; let n = 0;
  window.calls = []; window.fail = {}; window.delay = 30; window.reply = (t) => `EN(${t})`;
  const label = new URLSearchParams(location.search).get("view") ?? "settings";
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
      if (cmd === "set_key") { boot.keys.push(a.provider); return; }
      if (cmd === "list_models") return window.models ?? ["best", "fast", "gpt-image-1", "text-embedding-3-large", "whisper-1"];
      if (cmd === "test_model") return "0.8 秒：Hello";
      if (cmd === "history") return [];
      if (cmd === "typing_load") return structuredClone(boot.typing);
      if (cmd === "typing_save") { Object.assign(boot.typing, structuredClone(a.patch)); return; }
      if (cmd === "default_ime") return "ready";
    },
  };
}

const browser = await chromium.launch();
async function open(view, over = {}, size = { width: 460, height: 420 }) {
  const page = await browser.newPage({ viewport: size });  page.setDefaultTimeout(8000);
  page.on("pageerror", (e) => check(false, `${view} 页面报错`, e.message));
  await page.addInitScript(mock, { ...boot, ...over, settings: { ...settings, ...over.settings } });
  await page.goto(`${base}/index.html?view=${view}`); await page.waitForSelector(view === "settings" ? "nav" : ".card");
  const calls = (name) => page.evaluate((n) => window.calls.filter((c) => c[0] === n).map((c) => c[1]), name);
  const fire = (name, p) => page.evaluate(([n, p]) => window.fire(n, p), [name, p]);
  const shot = (name) => shots && page.screenshot({ path: `${shots}/${name}.png` });
  return { page, calls, fire, shot, src: page.getByLabel("原文", { exact: true }), out: page.getByLabel("译文", { exact: true }) };
}
const target = { app: "WeChat.exe", voice: false, password: false, elevated: false, disabled: false, target_lang: "en", tone: "natural" };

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
async function clumsyUser() {
  const paste = (box, text) => box.evaluate((el, text) => { const d = new DataTransfer(); d.setData("text", text); el.focus(); el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: d, bubbles: true, cancelable: true })); }, text);
  const K = "sk-" + "a1b2".repeat(8), blank = { settings: { providers: [], routes: { ...settings.routes, translate: { provider: "", model: "" } } }, keys: [] };
  const t = await open("settings", blank, { width: 860, height: 640 }); await t.page.getByRole("button", { name: "添加 Sub2API" }).click(); const url = t.page.getByLabel("服务地址"), key = t.page.getByLabel(/API Key/);
  await paste(url, `model = "x"\n[model_providers.OpenAI]\nbase_url = "https://relay.example.com/v1"\nmodel_catalog_url = "https://relay.example.com/v1/models"\ntoken = "${K}"`);
  check(await url.inputValue() === "https://relay.example.com/v1" && await key.inputValue() === K, "整段配置粘进地址框，认出地址和 Key", [await url.inputValue(), await key.inputValue()]);
  await url.fill("https://keep.example.com"); await key.fill(""); await paste(url, K); check(await url.inputValue() === "https://keep.example.com" && await key.inputValue() === K, "Key 误贴进地址框，自动挪过去");
  await key.fill(""); await paste(key, "https://b.example.com/v1"); check(await url.inputValue() === "https://b.example.com/v1" && await key.inputValue() === "", "网址误贴进 Key 框，自动挪过去"); await t.page.close();
  const c = await open("settings", {}, { width: 860, height: 640 }); await c.page.getByLabel("译成", { exact: true }).selectOption("ja"); await c.fire("closing"); await c.page.waitForFunction(() => window.calls.some((x) => x[0] === "close_settings"));
  check((await c.calls("save_settings"))[0]?.settings.target_lang === "ja", "没点保存就关窗口，自动保存"); await c.page.close();
  const e = await open("settings", {}, { width: 860, height: 640 }); await e.page.evaluate(() => { window.fail.save_settings = "服务地址无效"; }); await e.page.getByLabel("译成", { exact: true }).selectOption("ja"); await e.fire("closing"); await e.page.getByText("还没保存").waitFor();
  check((await e.calls("close_settings")).length === 0, "存不了时不关窗口，并说明原因"); await e.page.close();
  const h = await open("settings", { hotkey_ok: false }, { width: 860, height: 640 }); await h.page.getByText("被别的程序占用了").waitFor(); check(true, "快捷键被占用时说明"); await h.page.close();
}
async function settingsFlow() {
  const t = await open("settings", { settings: { providers: [], routes: { ...settings.routes, translate: { provider: "", model: "" } } }, keys: [] }, { width: 860, height: 640 });
  await t.page.getByRole("button", { name: "添加 Sub2API" }).click(); await t.page.getByLabel("服务地址").fill("https://sub.example.com"); await t.page.getByLabel(/API Key/).fill("k-secret");
  await t.page.getByRole("button", { name: "保存并读取模型" }).click(); await t.page.getByText("读到 5 个模型").waitFor();
  const saves = await t.calls("save_settings"); check(saves.length === 1 && !JSON.stringify(saves).includes("k-secret"), "Key 不进设置文件"); check(await t.page.getByLabel(/API Key/).inputValue() === "", "保存后清掉输入框里的 Key");
  check((await t.calls("list_models")).length === 1, "保存 Key 后自动读取模型");
  check(await t.page.getByLabel("翻译用的服务").inputValue() !== "", "第一个服务自动用于翻译"); await pickModel(t); await t.page.getByRole("button", { name: "测试翻译模型" }).click(); await t.page.getByText("0.8 秒").waitFor(); check(true, "测试模型"); await t.shot("settings-ai");
  await t.page.getByRole("button", { name: "翻译", exact: true }).click(); const h = t.page.getByRole("textbox", { name: "开关翻译的快捷键" }); await h.press("A"); check(await h.inputValue() === "Ctrl+Alt+Space", "单个字母不能当全局快捷键"); await h.press("Control+Shift+KeyK"); check(await h.inputValue() === "Ctrl+Shift+K", "录入快捷键", await h.inputValue());
  await t.page.getByRole("button", { name: "词典" }).click(); await t.page.getByRole("button", { name: "添加词条" }).click(); await t.page.getByLabel("原词").fill("科云"); await t.page.getByLabel("译法").fill("Koyun"); await t.page.getByRole("button", { name: "保存", exact: true }).click(); await t.page.getByText(/^已保存/).waitFor();
  const last = (await t.calls("save_settings")).at(-1).settings; check(last.glossary[0].target === "Koyun" && last.hotkeys.input === "Ctrl+Shift+K", "保存词典和快捷键");
  for (const n of ["翻译", "打字", "按程序设置", "历史与隐私", "关于"]) { await t.page.getByRole("button", { name: n, exact: true }).click(); await t.shot(`settings-${n}`); }
  await t.page.getByRole("button", { name: "历史与隐私" }).click(); await t.page.getByRole("button", { name: "清除全部数据" }).click(); check((await t.calls("clear_all_data")).length === 0, "清除数据要二次确认"); await t.page.close();
}
/** 打字设置改一项存一项，只交改动的那几项。 */
async function typingFlow() {
  const t = await open("settings", {}, { width: 860, height: 640 }); await t.page.getByRole("button", { name: "打字", exact: true }).click();
  await t.page.getByRole("combobox", { name: "输入方案" }).selectOption("shuangpin"); await t.page.getByRole("combobox", { name: "双拼方案" }).selectOption("ziranma"); await t.page.getByRole("switch", { name: /模糊音/ }).check(); await t.page.getByLabel("n = l").check(); await t.page.getByRole("switch", { name: /显示状态栏/ }).uncheck();
  const sent = (await t.calls("typing_save")).map((x) => x.patch); check(JSON.stringify(sent[0]) === '{"scheme":"shuangpin","last_chinese_scheme":"shuangpin"}' && sent[1].shuangpin_profile === "ziranma", "改输入方案", sent);
  check(sent.at(-2).fuzzy_pinyin.rules.includes("n-l") && sent.at(-2).fuzzy_pinyin.rules.includes("z-zh"), "模糊音", sent); check(sent.at(-1).floating_toolbar.enabled === false && sent.at(-1).floating_toolbar.x === 5, "关状态栏，不丢它的位置", sent.at(-1)); await t.shot("typing");
  await t.page.evaluate(() => { window.fail.typing_save = "设置刚被别处改过，请再试一次"; }); await t.page.getByRole("combobox", { name: "候选词排列" }).selectOption("vertical"); await t.page.getByText("没有改成").waitFor(); check(await t.page.getByRole("combobox", { name: "候选词排列" }).inputValue() === "horizontal", "没改成时退回原来的值"); await t.page.close();
  const b = await open("settings", { ime: "not_default" }, { width: 860, height: 640 }); await b.shot("banner"); await b.page.getByRole("button", { name: "设为默认" }).click(); await b.page.getByText("还不是默认输入法").waitFor({ state: "detached" }); check(true, "一键设为默认输入法"); await b.page.close();
  const k = await open("settings", { ime: "not_default" }, { width: 860, height: 640 }); await k.page.getByRole("button", { name: "不用了" }).click(); await k.page.reload(); await k.page.getByRole("button", { name: "打字", exact: true }).waitFor(); check(await k.page.getByText("还不是默认输入法").count() === 0, "点了“不用了”，以后不再提示"); await k.page.close();
  const d = await open("settings", { settings: { theme: "dark" } }, { width: 860, height: 640 }); await d.shot("dark"); await d.page.close();
}

await Promise.all([reopenModels, clumsyUser, settingsFlow, typingFlow].map((f) => f().catch((e) => check(false, f.name, e.message.slice(0, 600)))));
await browser.close(); server.close(); console.log(failed ? `${failed} FAILED` : "ALL OK"); process.exit(failed ? 1 : 0);
