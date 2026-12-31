import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useEffect, useRef } from "react";

export type Route = { provider: string; model: string };
export type Provider = { id: string; name: string; base_url: string; temperature: number | null; max_tokens: number | null; timeout_secs: number };
export type AppRule = { exe: string; target_lang: string | null; tone: string | null; disabled: boolean };
export type Term = { source: string; target: string };
export type RouteName = "translate" | "fallback";
export type Settings = {
  schema: number; providers: Provider[]; routes: Record<RouteName, Route>;
  target_lang: string; tone: string; custom_prompt: string;
  hotkeys: { input: string }; theme: string; history_enabled: boolean;
  app_rules: AppRule[]; glossary: Term[];
};
export type Ime = "ready" | "not_default" | "missing" | "unknown";
export type Boot = { settings: Settings; keys: string[]; languages: [string, string][]; tones: [string, string][]; hotkey_ok: boolean; ime: Ime; version: string };
export type HistoryItem = { id: number; time: number; source: string; translation: string; target_lang: string; app: string; favorite: boolean };
/** 输入法自己的打字设置，只列这里用到的。 */
export type Typing = {
  scheme: string; shuangpin_profile: string; wubi_profile: string; default_ime_mode: string;
  candidate_layout: string; candidate_page_size: number; candidate_font_size: number; candidate_theme: string;
  fuzzy_pinyin: { enabled: boolean; rules: string[]; seeded?: boolean }; learning: boolean;
  chinese_punctuation: boolean; smart_punctuation: boolean; traditional_chinese_output: boolean;
  floating_toolbar: { enabled: boolean };
};

export const call = <T = void>(cmd: string, args?: Record<string, unknown>) => invoke<T>(cmd, args);

/** 用户常把整段配置或“地址 + Key”一起复制过来，从里面认出两样东西。 */
export function readConfig(t: string) {
  const url = (/base_?url["']?\s*[=:]\s*["']?(https?:\/\/[^\s"'，。；,;]+)/i.exec(t) ?? /(https?:\/\/[^\s"'，。；,;]+)/i.exec(t))?.[1] ?? "";
  return { url: /^https?:\/\/sk-/i.test(url) ? "" : url, key: /\bsk-[A-Za-z0-9_-]{16,}/.exec(t)?.[0] ?? "" };
}

/** 监听后端事件，始终调用最新的处理函数。 */
export function useEvent<T>(name: string, handler: (payload: T) => void) {
  const latest = useRef(handler);
  latest.current = handler;
  useEffect(() => {
    const off = listen<T>(name, (e) => latest.current(e.payload), { target: getCurrentWebview().label });
    return () => { void off.then((f) => f()); };
  }, [name]);
}

export const message = (e: unknown) => (typeof e === "string" ? e : e instanceof Error ? e.message : String(e));

export function applyTheme(s: Settings) {
  const dark = s.theme === "dark" || (s.theme === "system" && matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
}
