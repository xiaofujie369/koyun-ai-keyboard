import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { call, chars, installModel, MAX_CHARS, mb, message, translate, useEvent, type Boot, type Kind, type VoiceModel, type VoiceModels } from "./api";

type Job = ReturnType<typeof translate>;
type Notice = { text: string; bad?: boolean } | null;

const composing = (e: KeyboardEvent) => e.nativeEvent.isComposing || e.keyCode === 229;

/** 高度跟着内容走；标题栏可拖动。 */
function Card({ title, moved, onClose, children }: { title: ReactNode; moved: () => void; onClose: () => void; children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const o = new ResizeObserver(() => void call("resize", { height: Math.ceil(ref.current!.offsetHeight) + 16 }));
    o.observe(ref.current!);
    return () => o.disconnect();
  }, []);
  return (
    <div className="card" ref={ref}>
      <header onMouseDown={(e) => { if (e.button === 0 && e.target === e.currentTarget) { moved(); void getCurrentWindow().startDragging(); } }}>
        {title}
        <button className="icon" aria-label="打开设置" title="设置" onClick={() => void call("open_settings")}>⚙</button>
        <button className="icon" aria-label="关闭" title="关闭（Esc）" onClick={onClose}>✕</button>
      </header>
      {children}
    </div>
  );
}

function autoGrow(el: HTMLTextAreaElement | null) {
  if (!el) return;
  el.style.height = "0";
  el.style.height = `${Math.min(el.scrollHeight, 200)}px`;
}

function Count({ n }: { n: number }) {
  if (n <= MAX_CHARS * 0.9) return null;
  return <p className={`notice ${n > MAX_CHARS ? "bad" : ""}`} role={n > MAX_CHARS ? "alert" : undefined}>{n} / {MAX_CHARS} 字{n > MAX_CHARS && `，超出 ${n - MAX_CHARS} 字，请分几次翻译。`}</p>;
}

const append = (a: string, b: string) => (a.trim() ? `${a.trimEnd()}\n${b}` : b);
type Open = { app: string; voice: boolean; password: boolean; elevated: boolean; disabled: boolean; target_lang: string; tone: string };

export function InputPanel({ boot }: { boot: Boot }) {
  const s = boot.settings;
  const [source, setSource] = useState("");
  const [output, setOutput] = useState("");
  /** 当前译文对应的原文、语言和语气；对不上就是过期的，不能填入。 */
  const [basis, setBasis] = useState("");
  const [edited, setEdited] = useState(false);
  const [busy, setBusy] = useState<Kind | "insert" | "asr" | null>(null);
  const [notice, setNotice] = useState<Notice>(null);
  const [lang, setLang] = useState(s.target_lang);
  const [tone, setTone] = useState(s.tone);
  const [target, setTarget] = useState<Open | null>(null);
  const [recording, setRecording] = useState(false);
  const [level, setLevel] = useState(0);
  /** 边说边出的文字，说完后并入原文。 */
  const [partial, setPartial] = useState("");
  /** 需要先下载的识别模型。 */
  const [need, setNeed] = useState<VoiceModel | null>(null);
  const [loading, setLoading] = useState("");
  const job = useRef<Job | null>(null);
  const moved = useRef(false);
  const ime = useRef(false);
  const input = useRef<HTMLTextAreaElement>(null);
  const out = useRef<HTMLTextAreaElement>(null);
  const [settled, setSettled] = useState(0);

  /** 填不进去，只能复制。 */
  const stuck = !!target && (target.elevated || !target.app);
  const size = chars(source);
  const key = JSON.stringify([source.trim(), lang, tone]);
  const fresh = output !== "" && basis === key && !(busy === "translate" || busy === "polish");
  const ready = s.routes.translate.provider !== "" && s.routes.translate.model !== "" && boot.keys.includes(s.routes.translate.provider);
  const blocked = target?.password ? "焦点在密码框里，不会翻译或填入。" : target?.disabled ? `你在应用规则里停用了 ${target.app}。` : null;

  useLayoutEffect(() => autoGrow(input.current), [source, partial]);
  useLayoutEffect(() => autoGrow(out.current), [output]);

  const stop = () => { job.current?.cancel(); job.current = null; };

  const run = async (kind: "translate" | "polish", premium = false, text = source, silent = false) => {
    if (blocked || !text.trim() || chars(text) > MAX_CHARS) return;
    stop();
    const mine = JSON.stringify([text.trim(), lang, tone]);
    const before = output;
    setBusy(kind); setNotice(null); setEdited(false);
    const j = translate({ kind, text: kind === "polish" ? output : text, target_lang: lang, tone, premium }, (t) => { if (job.current === j) setOutput(t); });
    job.current = j;
    try {
      const r = await j.done;
      if (job.current !== j) return;
      setOutput(r.text); setBasis(mine);
      setNotice(r.missing.length ? { text: `这些内容可能没有保留，请检查：${r.missing.join("、")}`, bad: true } : null);
    } catch (e) {
      if (job.current !== j) return;
      // 半截译文不留下，免得被当成完整译文；润色失败则退回原译文。
      setOutput(kind === "polish" ? before : "");
      if (!silent || message(e) !== "已取消") setNotice({ text: message(e), bad: true });
    } finally {
      if (job.current === j) { job.current = null; setBusy(null); }
    }
  };

  /** original：这句不用翻译，直接填原文，不联网。 */
  const insert = async (original = false) => {
    if (busy || recording || blocked || stuck || (original ? !source.trim() : !fresh)) return;
    setBusy("insert"); setNotice(null);
    try {
      const r = await call<{ confirmed: boolean }>("insert", { source, text: original ? source : output, targetLang: lang, moved: moved.current, original });
      moved.current = false;
      if (r.confirmed) { setSource(""); setOutput(""); setBasis(""); setEdited(false); }
      else setNotice({ text: "已发出粘贴，但没看到对方程序读取。请看看有没有填进去，没有的话点“复制”。", bad: true });
    } catch (e) { setNotice({ text: message(e), bad: true }); }
    finally { setBusy(null); }
  };

  const copy = async () => {
    try { await call("copy", { text: output }); setNotice({ text: "译文已复制" }); } catch (e) { setNotice({ text: message(e), bad: true }); }
  };

  const close = () => {
    stop(); setBusy(null); setRecording(false); setPartial(""); setNeed(null);
    void call("hide", { moved: moved.current }); moved.current = false;
  };

  const startVoice = async () => {
    setNotice(null);
    setNeed(null); setPartial("");
    try {
      if (await call<boolean>("voice_start")) { setLevel(0); setRecording(true); }
      else { const v = await call<VoiceModels>("voice_models"); setNeed(v.models.find((m) => m.id === v.selected) ?? v.models[0]); }
    } catch (e) { setNotice({ text: message(e), bad: true }); }
  };
  const download = async (m: VoiceModel) => {
    setLoading("正在连接…");
    try { await installModel(m.id, false, setLoading); setNeed(null); setNotice({ text: "识别模型装好了，点“语音”开始说话。" }); }
    catch (e) { setNotice(message(e) === "已取消" ? null : { text: message(e), bad: true }); }
    finally { setLoading(""); }
  };
  const stopVoice = async () => {
    if (!recording) return;
    setRecording(false); setBusy("asr");
    try {
      const text = await call<string>("voice_stop", { id: "asr" });
      const joined = append(source, text);
      setPartial("");
      setSource(joined); setBusy(null);
      void run("translate", false, joined);
    } catch (e) { setBusy(null); setPartial(""); if (message(e) !== "已取消") setNotice({ text: message(e), bad: true }); }
  };

  useEvent<Open>("open", (o) => {
    // 换了程序，上次留下的译文要重新翻译才能填，免得顺手填错地方。
    if (target && target.app !== o.app) setBasis("");
    setTarget(o); setLang(o.target_lang); setTone(o.tone);
    setNotice(!o.app ? { text: "现在没有可填的窗口，译文可以复制。先点一下聊天输入框再按快捷键，就能直接填入。" } : boot.hotkey_errors.length ? { text: `${boot.hotkey_errors.join("；")}。可到“设置 → 快捷键”更换。`, bad: true } : o.elevated ? { text: "那个程序以管理员身份运行，译文只能复制，不能直接填入。", bad: true } : null);
    setTimeout(() => input.current?.focus());
    if (o.voice && !o.password && !o.disabled) { if (recording) void stopVoice(); else void startVoice(); }
  });
  useEvent<number>("level", setLevel);
  useEvent<string>("voice-partial", (t) => { if (recording || busy === "asr") setPartial(t); });
  useEvent("voice-full", () => void stopVoice());

  // 停止输入 0.6 秒后自动翻译（默认关闭）。选词期间和译文被手改过时不触发。
  useEffect(() => {
    if (!s.realtime || !ready || ime.current || edited || basis === key || source.trim().length < 2) return;
    const t = setTimeout(() => void run("translate", false, source, true), 600);
    return () => clearTimeout(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [source, lang, tone, settled]);

  const onKey = (e: KeyboardEvent) => {
    if (composing(e)) return;
    if (e.key === "Escape") {
      e.preventDefault();
      if (recording) { setRecording(false); setPartial(""); void call("voice_cancel"); }
      else if (busy === "asr") void call("cancel", { id: "asr" });
      else if (busy) { stop(); setBusy(null); setOutput(""); } else close();
    } else if (e.key === "Enter" && e.ctrlKey && !e.repeat) {
      e.preventDefault();
      if (e.shiftKey) void insert(true); else if (recording) void stopVoice(); else if (fresh) void (stuck ? copy() : insert()); else if (!busy) void run("translate");
    }
  };

  return (
    <div onKeyDown={onKey}>
      <Card moved={() => { moved.current = true; }} onClose={close}
        title={<><span className="drag">{target?.app ? `填入 ${target.app.replace(/\.exe$/i, "")}` : "翻译输入"}</span>
          <select aria-label="译文语言" value={lang} onChange={(e) => setLang(e.target.value)}>{boot.languages.map(([c, n]) => <option key={c} value={c}>{n}</option>)}</select>
          <select aria-label="语气" value={tone} onChange={(e) => setTone(e.target.value)}>{boot.tones.map(([c, n]) => <option key={c} value={c}>{n}</option>)}</select></>}>
        {!ready && <p className="notice">还没有配置 AI 服务。<button className="link" onClick={() => void call("open_settings")}>去设置</button></p>}
        {blocked && <p className="notice bad" role="alert">{blocked}</p>}
        <textarea ref={input} className="source" aria-label="原文" rows={1} value={partial ? append(source, partial) : source} readOnly={recording || busy === "asr"} placeholder={recording ? "正在听…" : "用你的语言输入，Ctrl+Enter 翻译"}
          onCompositionStart={() => { ime.current = true; }} onCompositionEnd={() => { ime.current = false; setSettled((n) => n + 1); }}
          onChange={(e) => { setSource(e.target.value); if (busy === "translate") { stop(); setBusy(null); setOutput(""); } }} />
        <Count n={size} />
        {need && <p className="notice" role="status">{loading || `第一次用语音要先下载识别模型“${need.title}”（${mb(need.archive_size)}）。之后在本机识别，录音不离开电脑。`}
          {" "}{loading ? <button className="link" onClick={() => void call("voice_model_cancel")}>取消</button> : <button className="link" onClick={() => void download(need)}>下载</button>}</p>}
        <div className="rule" />
        <textarea ref={out} className={`output ${output && !fresh && !busy ? "stale" : ""}`} aria-label="译文" rows={1} value={output} readOnly={!!busy || !output}
          placeholder={busy === "translate" ? "正在翻译…" : busy === "asr" ? "正在识别…" : "译文"} onChange={(e) => { setOutput(e.target.value); setEdited(true); }} />
        {notice && <p className={`notice ${notice.bad ? "bad" : ""}`} role={notice.bad ? "alert" : "status"}>{notice.text}</p>}
        {output && !fresh && !busy && <p className="notice">原文或设置改过了，需要重新翻译才能填入。</p>}
        <footer>
          <button className={`mic ${recording ? "on" : ""}`} aria-pressed={recording} disabled={!!busy || !!blocked} onClick={() => void (recording ? stopVoice() : startVoice())}
            style={recording ? { boxShadow: `0 0 0 ${2 + level * 10}px var(--accent-soft)` } : undefined}>{recording ? "说完了" : "语音"}</button>
          {source.trim() && !recording && <button className="plain" disabled={!!busy || !!blocked || stuck} title="不翻译，直接填入原文（Ctrl+Shift+Enter）" onClick={() => void insert(true)}>填原文</button>}
          <span className="space" />
          {fresh && <>{!stuck && <button onClick={() => void copy()}>复制</button>}
            <button disabled={!!busy} onClick={() => void run("polish")}>润色</button>
            {s.routes.premium.model && <button disabled={!!busy} onClick={() => void run("translate", true)}>高质量重译</button>}</>}
          {busy === "translate" || busy === "polish" ? <button onClick={() => { stop(); setBusy(null); setOutput(""); }}>停止</button>
            : fresh && stuck ? <button className="primary" title="Ctrl+Enter" onClick={() => void copy()}>复制</button>
            : fresh ? <button className="primary" disabled={!!busy || !!blocked} title="Ctrl+Enter" onClick={() => void insert()}>填入</button>
              : <button className="primary" disabled={!source.trim() || size > MAX_CHARS || !!busy || !!blocked || !ready} title="Ctrl+Enter" onClick={() => void run("translate")}>翻译</button>}
        </footer>
      </Card>
    </div>
  );
}

export function ReversePanel({ boot }: { boot: Boot }) {
  const [source, setSource] = useState("");
  const [output, setOutput] = useState("");
  const [lang, setLang] = useState(boot.settings.reverse_lang);
  const size = chars(source);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<Notice>(null);
  const job = useRef<Job | null>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  useLayoutEffect(() => autoGrow(input.current), [source]);
  const stop = () => { job.current?.cancel(); job.current = null; setBusy(false); };
  const run = async (text: string, to: string) => {
    if (!text.trim() || chars(text) > MAX_CHARS) return;
    stop(); setBusy(true); setNotice(null); setOutput("");
    const j = translate({ kind: "reverse", text, target_lang: to, tone: "natural" }, (t) => { if (job.current === j) setOutput(t); });
    job.current = j;
    try { const r = await j.done; if (job.current === j) setOutput(r.text); }
    catch (e) { if (job.current === j) { setOutput(""); setNotice({ text: message(e), bad: true }); } }
    finally { if (job.current === j) { job.current = null; setBusy(false); } }
  };
  const close = () => { stop(); setSource(""); setOutput(""); setNotice(null); void call("hide", { moved: false }); };
  useEvent<{ text: string; auto: boolean; disabled: string | null; lang: string }>("open", (o) => {
    stop(); setOutput(""); setSource(o.text); setLang(o.lang);
    setNotice(o.disabled ? { text: `你在应用规则里停用了 ${o.disabled}，没有读取任何内容。`, bad: true } : !o.text.trim() ? { text: "没有选中文字。可以把外语贴在上面。" } : o.auto ? null : { text: "没有读到选中的文字，这是剪贴板里的内容。确认后再点“翻译”。" });
    if (o.text.trim() && o.auto) void run(o.text, o.lang); else setTimeout(() => input.current?.focus());
  });
  return (
    <div onKeyDown={(e) => {
      if (composing(e)) return;
      if (e.key === "Escape") { e.preventDefault(); if (busy) stop(); else close(); }
      else if (e.key === "Enter" && e.ctrlKey && !e.repeat) { e.preventDefault(); void run(source, lang); }
    }}>
      <Card moved={() => {}} onClose={close} title={<><span className="drag">看懂外语</span>
        <select aria-label="译成" value={lang} onChange={(e) => { setLang(e.target.value); if (output) void run(source, e.target.value); }}>{boot.languages.map(([c, n]) => <option key={c} value={c}>{n}</option>)}</select></>}>
        <textarea ref={input} className="source small" aria-label="外语原文" rows={1} value={source} onChange={(e) => { setSource(e.target.value); setOutput(""); if (busy) stop(); }} placeholder="外语原文" />
        <Count n={size} />
        <div className="rule" />
        <div className="output read" aria-label="译文" aria-live="polite">{output || <span className="hint">{busy ? "正在翻译…" : "译文"}</span>}</div>
        {notice && <p className={`notice ${notice.bad ? "bad" : ""}`} role={notice.bad ? "alert" : "status"}>{notice.text}</p>}
        <footer><span className="space" />
          {output && !busy && <button onClick={() => void call("copy", { text: output }).then(() => setNotice({ text: "译文已复制" }), (e) => setNotice({ text: message(e), bad: true }))}>复制译文</button>}
          {busy ? <button onClick={stop}>停止</button> : <button className="primary" title="Ctrl+Enter" disabled={!source.trim() || size > MAX_CHARS} onClick={() => void run(source, lang)}>翻译</button>}
        </footer>
      </Card>
    </div>
  );
}
