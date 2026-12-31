import { useEffect, useState } from "react";
import { call, message, type Typing } from "./api";
import { Check, Pick, Row } from "./Settings";

const FUZZY: [string, string][] = [["z-zh", "z = zh"], ["c-ch", "c = ch"], ["s-sh", "s = sh"], ["n-l", "n = l"], ["f-h", "f = h"], ["r-l", "r = l"], ["an-ang", "an = ang"], ["en-eng", "en = eng"], ["in-ing", "in = ing"], ["ian-iang", "ian = iang"], ["uan-uang", "uan = uang"], ["un-ong", "un = ong"]];
const SHUANGPIN: [string, string][] = [["xiaohe", "小鹤"], ["ziranma", "自然码"], ["microsoft", "微软"], ["sogou", "搜狗"], ["smart_abc", "智能 ABC"], ["jiajia", "拼音加加"], ["ziguang", "紫光"], ["shoudao", "首道"], ["guobiao", "国标"]];
const sizes = (from: number, to: number): [string, string][] => Array.from({ length: to - from + 1 }, (_, i) => [`${from + i}`, `${from + i}`]);

/** 打字设置改一项就存一项，马上看得到效果。 */
export function TypingView({ theme, setTheme }: { theme: string; setTheme: (v: string) => void }) {
  const [t, setT] = useState<Typing | null>(null);
  const [bad, setBad] = useState("");
  const load = () => call<Typing>("typing_load").then(setT, (e) => setBad(message(e)));
  useEffect(() => { void load(); }, []);
  if (!t) return bad ? <p className="notice bad" role="alert">{bad}</p> : null;
  const set = (patch: Partial<Typing> & Record<string, unknown>) => {
    setBad("");
    setT({ ...t, ...patch });
    void call("typing_save", { patch }).catch((e) => { setBad(message(e)); void load(); });
  };
  const fuzzy = t.fuzzy_pinyin;
  const setFuzzy = (p: Partial<Typing["fuzzy_pinyin"]>) => set({ fuzzy_pinyin: { ...fuzzy, seeded: true, ...p } });
  return <>
    <p className="lead">改了马上生效，不用保存。</p>
    {bad && <p className="notice bad" role="alert">没有改成：{bad}</p>}
    <Row label="输入方案"><Pick label="输入方案" value={t.scheme} options={[["quanpin", "全拼"], ["shuangpin", "双拼"], ["wubi", "五笔"]]} onChange={(v) => set({ scheme: v, last_chinese_scheme: v })} /></Row>
    {t.scheme === "shuangpin" && <Row label="双拼方案"><Pick label="双拼方案" value={t.shuangpin_profile} options={SHUANGPIN} onChange={(v) => set({ shuangpin_profile: v })} /></Row>}
    {t.scheme === "wubi" && <Row label="五笔版本"><Pick label="五笔版本" value={t.wubi_profile} options={[["wubi86", "86 版"], ["wubi98", "98 版"], ["wubixsj", "新世纪版"]]} onChange={(v) => set({ wubi_profile: v })} /></Row>}
    <Row label="切过来时先打"><Pick label="切过来时先打" value={t.default_ime_mode} options={[["chinese", "中文"], ["english", "英文"]]} onChange={(v) => set({ default_ime_mode: v })} /></Row>
    <Check label="记住我常用的词" hint="只记在这台电脑上，常选的词会排到前面。" value={t.learning} onChange={(v) => set({ learning: v })} />
    <Check label="中文标点" hint="Ctrl+. 临时切换。" value={t.chinese_punctuation} onChange={(v) => set({ chinese_punctuation: v })} />
    <Check label="数字和英文后面用英文标点" value={t.smart_punctuation} onChange={(v) => set({ smart_punctuation: v })} />
    <Check label="输出繁体字" value={t.traditional_chinese_output} onChange={(v) => set({ traditional_chinese_output: v })} />
    <Check label="模糊音" hint="分不清平翘舌、前后鼻音时打开。" value={fuzzy.enabled} onChange={(v) => setFuzzy({ enabled: v, rules: v && !fuzzy.rules.length ? ["z-zh", "c-ch", "s-sh", "an-ang", "en-eng", "in-ing"] : fuzzy.rules })} />
    {fuzzy.enabled && <div className="chips">{FUZZY.map(([id, name]) => <label key={id}><input type="checkbox" checked={fuzzy.rules.includes(id)} onChange={(e) => setFuzzy({ rules: e.target.checked ? [...fuzzy.rules, id] : fuzzy.rules.filter((x) => x !== id) })} /> {name}</label>)}</div>}
    <h2>外观</h2>
    <Row label="候选词"><Pick label="候选词排列" value={t.candidate_layout} options={[["horizontal", "横排"], ["vertical", "竖排"]]} onChange={(v) => set({ candidate_layout: v })} /></Row>
    <Row label="一页几个词"><Pick label="一页几个词" value={`${t.candidate_page_size}`} options={sizes(3, 9)} onChange={(v) => set({ candidate_page_size: Number(v) })} /></Row>
    <Row label="候选字号"><Pick label="候选字号" value={`${t.candidate_font_size}`} options={sizes(12, 32)} onChange={(v) => set({ candidate_font_size: Number(v) })} /></Row>
    <Row label="候选窗颜色"><Pick label="候选窗颜色" value={t.candidate_theme} options={[["follow", "跟随系统"], ["light", "浅色"], ["dark", "深色"]]} onChange={(v) => set({ candidate_theme: v })} /></Row>
    <Check label="显示状态栏" hint="桌面上的“中 译 标点 设置”小条，可以拖到顺手的地方。" value={t.floating_toolbar.enabled} onChange={(v) => set({ floating_toolbar: { ...t.floating_toolbar, enabled: v } })} />
    <Row label="设置窗口的颜色"><Pick label="设置窗口的颜色" value={theme} options={[["system", "跟随系统"], ["light", "浅色"], ["dark", "深色"]]} onChange={setTheme} /></Row>
  </>;
}
