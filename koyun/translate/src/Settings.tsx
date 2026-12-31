import { useEffect, useId, useRef, useState, type ClipboardEvent, type KeyboardEvent, type ReactNode } from "react";
import { applyTheme, call, message, readConfig, useEvent, type AppRule, type Boot, type HistoryItem, type Ime, type Provider, type RouteName, type Settings } from "./api";
import { TypingView } from "./Typing";

const TABS = ["翻译", "AI 服务", "打字", "按程序设置", "词典", "历史与隐私", "关于"] as const;
type Tab = (typeof TABS)[number];
const PRESETS = [["Sub2API", ""], ["OpenAI", "https://api.openai.com/v1"], ["其他兼容服务", ""]] as const;
const ROUTES: [RouteName, string, string][] = [
  ["translate", "翻译", "必填。选速度快的模型。"],
  ["fallback", "备用", "可选。主模型在出字前失败时改用它，文字也会发给它。"],
];

export function Row({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return <label className="row"><span><b>{label}</b>{hint && <small>{hint}</small>}</span>{children}</label>;
}
export function Check({ label, hint, value, onChange }: { label: string; hint?: string; value: boolean; onChange: (v: boolean) => void }) {
  return <Row label={label} hint={hint}><input type="checkbox" role="switch" checked={value} onChange={(e) => onChange(e.target.checked)} /></Row>;
}
export function Pick({ value, options, onChange, label, empty }: { value: string; options: [string, string][]; onChange: (v: string) => void; label?: string; empty?: string }) {
  return <select aria-label={label} value={value} onChange={(e) => onChange(e.target.value)}>{empty !== undefined && <option value="">{empty}</option>}{options.map(([c, n]) => <option key={c} value={c}>{n}</option>)}</select>;
}

function Hotkey({ value, onChange, label }: { value: string; onChange: (v: string) => void; label: string }) {
  const onKey = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Tab") return;
    e.preventDefault();
    if (e.key === "Backspace" || e.key === "Delete") return onChange("");
    const mods = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Super"].filter(Boolean);
    const m = /^(?:Key([A-Z])|Digit(\d)|(F\d{1,2})|(Space))$/.exec(e.code);
    const k = m && (m[1] ?? m[2] ?? m[3] ?? m[4]);
    if (k && (mods.some((x) => x !== "Shift") || /^F\d/.test(k))) onChange([...mods, k].join("+"));
  };
  return <input className="hotkey" aria-label={label} readOnly value={value} placeholder="未设置" onKeyDown={onKey} />;
}

const NOT_CHAT = /embed|rerank|bge-|image|dall|flux|sora|video|veo|tts|audio|speech|realtime|moderation|whisper|transcri|asr|sensevoice/i;
/** 文字模型排前面，其余的放后面但不隐藏，免得猜错名字就选不到。 */
function sortModels(all: string[]) {
  return { good: all.filter((m) => !NOT_CHAT.test(m)), rest: all.filter((m) => NOT_CHAT.test(m)) };
}

/** 可以选、可以搜，也可以手填。打开时总是显示全部，开始打字才筛选。 */
function ModelBox({ label, value, onChange, models, load, disabled }: { label: string; value: string; onChange: (v: string) => void; models?: string[]; load: () => Promise<void>; disabled: boolean }) {
  const id = useId();
  const box = useRef<HTMLSpanElement>(null);
  const [open, setOpen] = useState(false);
  const [typed, setTyped] = useState(false);
  const [at, setAt] = useState(-1);
  const [state, setState] = useState("");
  const show = async () => {
    if (open || disabled) return;
    setOpen(true); setTyped(false); setAt(-1);
    if (models) return;
    setState("正在读取模型…");
    try { await load(); setState(""); } catch (e) { setState(`${message(e)}。可以直接手填模型名。`); }
  };
  const { good, rest } = sortModels((models ?? []).filter((m) => !typed || m.toLowerCase().includes(value.trim().toLowerCase())));
  const items = [...good, ...rest];
  const choose = (m: string) => { onChange(m); setOpen(false); };
  // 靠近窗口底部时把列表滚出来，不被底栏挡住。
  useEffect(() => { if (open) box.current?.querySelector("ul")?.scrollIntoView({ block: "center" }); }, [open, models, state]);
  useEffect(() => { if (at >= 0) document.getElementById(`${id}-${at}`)?.scrollIntoView({ block: "nearest" }); }, [at, id]);
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (!open) void show(); else if (items.length) setAt((n) => (n + (e.key === "ArrowDown" ? 1 : -1) + items.length + (n < 0 && e.key === "ArrowUp" ? 1 : 0)) % items.length);
    } else if (e.key === "Enter" && open && items[at]) { e.preventDefault(); choose(items[at]); }
    else if (e.key === "Escape" && open) { e.preventDefault(); setOpen(false); }
  };
  const item = (m: string, i: number) => <li key={m} id={`${id}-${i}`} role="option" aria-selected={m === value} className={i === at ? "at" : ""} onMouseDown={(e) => { e.preventDefault(); choose(m); }}>{m}</li>;
  return <span className="models" ref={box} onBlur={(e) => { if (!box.current?.contains(e.relatedTarget)) setOpen(false); }}>
    <input role="combobox" aria-label={label} aria-expanded={open} aria-controls={id} aria-activedescendant={at >= 0 ? `${id}-${at}` : undefined} spellCheck={false} autoComplete="off" disabled={disabled} placeholder={disabled ? "先选服务" : "点开选择或手填"} value={value}
      onClick={() => void show()} onKeyDown={onKey} onChange={(e) => { onChange(e.target.value); setTyped(true); setAt(-1); void (open || show().then(() => setTyped(true))); }} />
    {open && (state || models) && <ul id={id} role="listbox" aria-label={`${label}列表`}>
      {state ? <li className="tip">{state}</li> : !items.length ? <li className="tip">{models?.length ? "没有匹配的模型，会按你填的名字使用" : "服务没有列出模型，请手填"}</li> : <>
        {good.map(item)}{rest.length > 0 && <li className="tip">看起来不是文字模型</li>}{rest.map((m, i) => item(m, good.length + i))}</>}
    </ul>}
  </span>;
}

function ProviderCard({ p, hasKey, change, remove, ensureSaved, load, reload }: { p: Provider; hasKey: boolean; change: (p: Provider) => void; remove: () => void; ensureSaved: () => Promise<void>; load: () => Promise<string[]>; reload: () => Promise<Boot> }) {
  const [key, setKey] = useState("");
  const [state, setState] = useState<{ text: string; bad?: boolean } | null>(null);
  const [busy, setBusy] = useState(false);
  const act = async (f: () => Promise<string>) => {
    setBusy(true); setState(null);
    try { setState({ text: await f() }); } catch (e) { setState({ text: message(e), bad: true }); } finally { setBusy(false); }
  };
  const read = async (prefix: string) => {
    const m = await load();
    return prefix + (m.length ? `连接正常，读到 ${m.length} 个模型。请在下面“模型”里选择。` : "连接正常，但服务没有列出模型，请在下面手填模型名。");
  };
  const paste = (field: "url" | "key") => (e: ClipboardEvent<HTMLInputElement>) => {
    const got = readConfig(e.clipboardData.getData("text"));
    if (field === "url" ? !got.key : !got.url) return; // 普通粘贴，不插手
    e.preventDefault();
    if (got.url) change({ ...p, base_url: got.url });
    if (got.key) setKey(got.key);
    setState({ text: got.url && got.key ? "从粘贴的内容里认出了地址和 Key，点“保存并读取模型”。" : got.key ? "这是 Key，已填到 API Key 里。" : "这是网址，已填到服务地址里。" });
  };
  const num = (v: string) => (v.trim() === "" || Number.isNaN(Number(v)) ? null : Number(v));
  return (
    <fieldset disabled={busy}>
      <legend>{p.name || "未命名服务"}</legend>
      <Row label="名称"><input value={p.name} onChange={(e) => change({ ...p, name: e.target.value })} /></Row>
      <Row label="服务地址" hint="例如 https://你的域名/v1。公网地址必须是 https。"><input spellCheck={false} value={p.base_url} placeholder="https://" onPaste={paste("url")} onChange={(e) => change({ ...p, base_url: e.target.value })} /></Row>
      <Row label="API Key" hint={hasKey ? "已保存在 Windows 凭据管理器。改服务地址后需要重新填写。" : "保存在 Windows 凭据管理器，不写进设置文件。"}>
        <span className="inline"><input type="password" autoComplete="off" value={key} placeholder={hasKey ? "已保存，填写即替换" : ""} onPaste={paste("key")} onChange={(e) => setKey(e.target.value)} />
          <button disabled={!key} onClick={() => void act(async () => { await ensureSaved(); await call("set_key", { provider: p.id, key }); setKey(""); await reload();
            try { return await read("Key 已保存，"); } catch (e) { throw `Key 已保存，但读不到模型：${message(e)}`; } })}>保存并读取模型</button></span></Row>
      <details><summary>高级</summary>
        <Row label="温度" hint="留空由服务决定。部分推理模型不支持。"><input inputMode="decimal" defaultValue={p.temperature ?? ""} onChange={(e) => change({ ...p, temperature: num(e.target.value) })} /></Row>
        <Row label="最大 tokens" hint="留空不限制。"><input inputMode="numeric" defaultValue={p.max_tokens ?? ""} onChange={(e) => { const n = num(e.target.value); change({ ...p, max_tokens: n && Math.round(n) }); }} /></Row>
        <Row label="超时（秒）"><input inputMode="numeric" defaultValue={p.timeout_secs} onChange={(e) => change({ ...p, timeout_secs: Math.round(num(e.target.value) ?? 60) })} /></Row>
      </details>
      <div className="actions">
        <button disabled={!hasKey} onClick={() => void act(async () => { await ensureSaved(); return read(""); })}>重新读取模型</button>
        {hasKey && <button onClick={() => void act(async () => { await call("delete_key", { provider: p.id }); await reload(); return "API Key 已删除"; })}>删除 Key</button>}
        <button className="danger" onClick={remove}>删除服务</button>
      </div>
      {state && <p className={`notice ${state.bad ? "bad" : ""}`} role={state.bad ? "alert" : "status"}>{state.text}</p>}
    </fieldset>
  );
}

/** 装好了却没在用是新手最常卡住的地方，所以放在每一页的最上面。 */
function ImeBanner({ ime }: { ime: Ime }) {
  const [now, setNow] = useState(ime);
  const [bad, setBad] = useState("");
  const [hidden, setHidden] = useState(() => localStorage.getItem("ime-banner") === "off");
  const hide = () => { localStorage.setItem("ime-banner", "off"); setHidden(true); };
  if (now === "ready" || now === "unknown" || (hidden && now === "not_default")) return null;
  return <div className="banner" role="status"><span><b>{now === "missing" ? "键盘列表里还没有 Koyun" : "Koyun 还不是默认输入法"}</b><small>{bad || "现在也能用：按 Win+空格 切过来。设为默认后，新打开的程序直接用它。"}</small></span>
    <button className="primary" onClick={() => void call<Ime>("default_ime").then((s) => { setNow(s); hide(); }, (e) => setBad(message(e)))}>设为默认</button>
    {now === "not_default" && <button onClick={hide}>不用了</button>}</div>;
}

export function SettingsView({ boot, reload }: { boot: Boot; reload: () => Promise<Boot> }) {
  const [tab, setTab] = useState<Tab>(boot.settings.providers.length ? "翻译" : "AI 服务");
  const [d, setDraft] = useState<Settings>(boot.settings);
  const [saved, setSaved] = useState(JSON.stringify(boot.settings));
  const [note, setNote] = useState<{ text: string; bad?: boolean } | null>(null);
  const [models, setModels] = useState<Record<string, string[]>>({});
  const [tests, setTests] = useState<Record<string, string>>({});
  const [history, setHistory] = useState<HistoryItem[]>([]);
  const [find, setFind] = useState("");
  const [confirmClear, setConfirmClear] = useState(false);
  const dirty = JSON.stringify(d) !== saved;

  // 后端改过设置（例如统一了服务地址）时跟上；没保存的修改不丢。
  useEffect(() => { if (!dirty) setDraft(boot.settings); setSaved(JSON.stringify(boot.settings)); /* eslint-disable-next-line */ }, [boot]);
  useEffect(() => { applyTheme(d); }, [d.theme]);
  const loadHistory = () => void call<HistoryItem[]>("history").then(setHistory);
  useEffect(() => { if (tab === "历史与隐私") loadHistory(); }, [tab]);

  const set = (p: Partial<Settings>) => { setDraft((o) => ({ ...o, ...p })); setNote(null); };
  const save = async () => {
    try {
      await call("save_settings", { settings: d });
      const b = await reload();
      setSaved(JSON.stringify(b.settings)); setDraft(b.settings);
      setNote(b.hotkey_ok ? { text: "已保存，马上生效" } : { text: `已保存，但 ${b.settings.hotkeys.input} 被别的程序占用了，请换一组`, bad: true });
    } catch (e) { setNote({ text: message(e), bad: true }); throw e; }
  };
  // 关窗口时自动保存；存不了就留在窗口里说明原因，再点一次关闭才放弃。
  useEvent("closing", () => void (dirty ? save() : Promise.resolve()).then(() => call("close_settings"), (e) => setNote({ text: `还没保存：${message(e)}。再点一次关闭会放弃修改。`, bad: true })));
  const ensureSaved = async () => { if (dirty) await save(); };
  const attempt = async (f: () => Promise<string | void>) => { try { const t = await f(); if (t) setNote({ text: t }); } catch (e) { setNote({ text: message(e), bad: true }); } };
  const rule = (i: number, p: Partial<AppRule>) => set({ app_rules: d.app_rules.map((r, n) => (n === i ? { ...r, ...p } : r)) });
  const shown = history.filter((h) => !find || (h.source + h.translation).toLowerCase().includes(find.toLowerCase()));

  const loadModels = async (provider: string) => {
    const m = await call<string[]>("list_models", { provider });
    setModels((o) => ({ ...o, [provider]: m }));
    return m;
  };
  const route = ([r, label, hint]: (typeof ROUTES)[number]) => {
    const v = d.routes[r];
    const upd = (p: Partial<typeof v>) => set({ routes: { ...d.routes, [r]: { ...v, ...p } } });
    return <div className="row" key={r}><span><b>{label}</b><small>{hint}</small>{tests[r] && <small role="status">{tests[r]}</small>}</span><span className="inline">
      <Pick label={`${label}用的服务`} value={v.provider} empty="不使用" options={d.providers.map((p) => [p.id, p.name || "未命名"])} onChange={(x) => upd({ provider: x, model: x === v.provider ? v.model : "" })} />
      <ModelBox key={v.provider} label={`${label}模型`} value={v.model} disabled={!v.provider} models={models[v.provider]} load={async () => { await ensureSaved(); await loadModels(v.provider); }} onChange={(m) => upd({ model: m })} />
      <button aria-label={`测试${label}模型`} disabled={!v.provider || !v.model || !boot.keys.includes(v.provider)} onClick={() => {
        setTests((t) => ({ ...t, [r]: "测试中…" }));
        void ensureSaved().then(() => call<string>("test_model", { provider: v.provider, model: v.model })).then((x) => setTests((t) => ({ ...t, [r]: x })), (e) => setTests((t) => ({ ...t, [r]: message(e) })));
      }}>测试</button></span></div>;
  };

  return (
    <div className="settings">
      <nav aria-label="设置分类"><p className="logo"><b>K</b>Koyun 输入法</p>{TABS.map((t) => <button key={t} aria-current={t === tab ? "page" : undefined} onClick={() => setTab(t)}>{t}</button>)}</nav>
      <main>
        <ImeBanner ime={boot.ime} />
        <h1>{tab}</h1>
        {tab === "翻译" && <>
          <Row label="译成"><Pick label="译成" value={d.target_lang} options={boot.languages} onChange={(v) => set({ target_lang: v })} /></Row>
          <Row label="语气"><Pick label="语气" value={d.tone} options={boot.tones} onChange={(v) => set({ tone: v })} /></Row>
          <Row label="自己的要求" hint="例如：用英式拼写；称呼客户为 Mr./Ms."><textarea rows={3} maxLength={2000} value={d.custom_prompt} onChange={(e) => set({ custom_prompt: e.target.value })} /></Row>
          <Row label="开关翻译的快捷键" hint={boot.hotkey_ok ? "点一下再按组合键，按退格清除。不用快捷键也能点状态栏上的“译”。" : "这组键被别的程序占用了，请换一组。"}><Hotkey label="开关翻译的快捷键" value={d.hotkeys.input} onChange={(v) => set({ hotkeys: { input: v } })} /></Row>
          <h2>打字的时候</h2>
          <dl className="keys"><dt>Enter</dt><dd>填译文，再按一次才是发送</dd><dt>Shift+Enter</dt><dd>这句不翻译，填原文</dd><dt>Esc</dt><dd>这句不要了</dd><dt>鼠标</dt><dd>点哪一行就填哪一行，也可以点下面的“填译文”“填原文”“取消”</dd><dt>关掉翻译</dt><dd>没填的中文原样留在输入框里</dd></dl>
        </>}
        {tab === "打字" && <TypingView theme={d.theme} setTheme={(theme) => set({ theme })} />}
        {tab === "AI 服务" && <>
          <p className="lead">你翻译的文字只发给这里填写的服务。</p>
          {d.providers.map((p, i) => <ProviderCard key={p.id} p={p} hasKey={boot.keys.includes(p.id)} load={() => loadModels(p.id)} ensureSaved={ensureSaved} reload={reload}
            change={(n) => set({ providers: d.providers.map((x, k) => (k === i ? n : x)) })} remove={() => set({ providers: d.providers.filter((_, k) => k !== i) })} />)}
          <div className="actions">{PRESETS.map(([name, url]) => <button key={name} onClick={() => {
            const id = crypto.randomUUID();
            const routes = d.providers.length ? d.routes : { ...d.routes, translate: { provider: id, model: d.routes.translate.model } };
            set({ routes, providers: [...d.providers, { id, name: name === "其他兼容服务" ? "" : name, base_url: url, temperature: null, max_tokens: null, timeout_secs: 60 }] });
          }}>添加{name === "其他兼容服务" ? name : ` ${name}`}</button>)}</div>
          {d.providers.length > 0 && <><h2>模型</h2>
            {ROUTES.map(route)}</>}
        </>}
        {tab === "按程序设置" && <>
          <p className="lead">不同的聊天软件可以译成不同的语言，也可以在某个程序里不翻译。程序名是任务管理器“详细信息”里的名字，例如 WeChat.exe。</p>
          {d.app_rules.map((r, i) => <div className="rule-row" key={i}>
            <input aria-label="程序名" placeholder="WeChat.exe" value={r.exe} onChange={(e) => rule(i, { exe: e.target.value })} />
            <Pick label="语言" empty="默认语言" value={r.target_lang ?? ""} options={boot.languages} onChange={(v) => rule(i, { target_lang: v || null })} />
            <Pick label="语气" empty="默认语气" value={r.tone ?? ""} options={boot.tones} onChange={(v) => rule(i, { tone: v || null })} />
            <label><input type="checkbox" checked={r.disabled} onChange={(e) => rule(i, { disabled: e.target.checked })} /> 不翻译</label>
            <button aria-label={`删除规则 ${r.exe}`} onClick={() => set({ app_rules: d.app_rules.filter((_, k) => k !== i) })}>删除</button></div>)}
          <div className="actions"><button onClick={() => set({ app_rules: [...d.app_rules, { exe: "", target_lang: null, tone: null, disabled: false }] })}>添加规则</button></div>
        </>}
        {tab === "词典" && <>
          <p className="lead">人名、品牌、产品名固定译法。译法留空表示保持原样。</p>
          {d.glossary.map((t, i) => <div className="rule-row" key={i}>
            <input aria-label="原词" placeholder="原词" value={t.source} onChange={(e) => set({ glossary: d.glossary.map((x, k) => (k === i ? { ...x, source: e.target.value } : x)) })} />
            <input aria-label="译法" placeholder="保持原样" value={t.target} onChange={(e) => set({ glossary: d.glossary.map((x, k) => (k === i ? { ...x, target: e.target.value } : x)) })} />
            <button aria-label={`删除词条 ${t.source}`} onClick={() => set({ glossary: d.glossary.filter((_, k) => k !== i) })}>删除</button></div>)}
          <div className="actions">
            <button onClick={() => set({ glossary: [...d.glossary, { source: "", target: "" }] })}>添加词条</button>
            <button onClick={() => void attempt(async () => {
              const got = await call<Settings["glossary"]>("glossary_import");
              if (!got.length) return;
              const all = new Map(d.glossary.map((t) => [t.source, t]));
              got.forEach((t) => all.set(t.source, t));
              set({ glossary: [...all.values()] });
              return `读入 ${got.length} 条，保存后生效`;
            })}>导入 CSV</button>
            <button disabled={!d.glossary.length} onClick={() => void attempt(async () => { await ensureSaved(); return (await call<boolean>("glossary_export")) ? "已导出" : undefined; })}>导出 CSV</button></div>
        </>}
        {tab === "历史与隐私" && <>
          <Check label="保存翻译历史" hint="只存在这台电脑上。默认关闭。" value={d.history_enabled} onChange={(v) => set({ history_enabled: v })} />
          <div className="actions"><input aria-label="搜索历史" placeholder="搜索" value={find} onChange={(e) => setFind(e.target.value)} />
            <button disabled={!history.length} onClick={() => void attempt(async () => ((await call<boolean>("history_export")) ? "已导出" : undefined))}>导出 CSV</button>
            <button disabled={!history.some((h) => !h.favorite)} onClick={() => void attempt(async () => { await call("history_clear"); loadHistory(); return "已清空，收藏保留"; })}>清空历史</button></div>
          {shown.slice(0, 200).map((h) => <article key={h.id}><div><p>{h.source}</p><p>{h.translation}</p><small>{new Date(h.time).toLocaleString("zh-CN")} · {h.app}</small></div>
            <button aria-pressed={h.favorite} aria-label="收藏" onClick={() => void attempt(async () => { await call("history_favorite", { id: h.id, favorite: !h.favorite }); loadHistory(); })}>{h.favorite ? "★" : "☆"}</button>
            <button onClick={() => void attempt(async () => { await navigator.clipboard.writeText(h.translation); return "译文已复制"; })}>复制</button>
            <button onClick={() => void attempt(async () => { await call("history_delete", { id: h.id }); loadHistory(); })}>删除</button></article>)}
          {!history.length && <p className="lead">没有历史。</p>}
          <h2>清除本机数据</h2><p className="lead">删除翻译设置、API Key、词典、收藏和历史。打字设置和词库不受影响。</p>
          {confirmClear ? <div className="actions"><button className="danger" onClick={() => void attempt(async () => { await call("clear_all_data"); setConfirmClear(false); const b = await reload(); setDraft(b.settings); setSaved(JSON.stringify(b.settings)); loadHistory(); return "已全部清除"; })}>确定，全部删除</button><button onClick={() => setConfirmClear(false)}>不删</button></div>
            : <div className="actions"><button className="danger" onClick={() => setConfirmClear(true)}>清除全部数据</button></div>}
        </>}
        {tab === "关于" && <>
          <p>Koyun 输入法 {boot.version}</p>
          <p className="lead">没有账号，没有统计，没有 Koyun 服务器。翻译的文字只发给你自己填的服务。</p>
          <p className="lead">开源软件，GPL-3.0。源码与问题反馈：github.com/xiaofujie369/koyun-ai-keyboard</p>
          <p className="lead">拼音引擎来自开源的水杉输入法 msime（GPL-3.0）。其他用到的开源组件见安装目录里的许可文件。</p>
        </>}
      </main>
      <div className="savebar">{note && <span className={note.bad ? "bad" : ""} role={note.bad ? "alert" : "status"}>{note.text}</span>}<span className="space" />
        {dirty && <><button onClick={() => { setDraft(JSON.parse(saved) as Settings); setNote(null); }}>放弃修改</button><button className="primary" onClick={() => void save().catch(() => {})}>保存</button></>}</div>
    </div>
  );
}
