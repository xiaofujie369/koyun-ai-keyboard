import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useEffect, useRef } from "react";

export type Route = { provider: string; model: string };
export type Provider = { id: string; name: string; base_url: string; temperature: number | null; max_tokens: number | null; timeout_secs: number };
export type InsertMode = "paste" | "type";
export type AppRule = { exe: string; target_lang: string | null; tone: string | null; insert_mode: InsertMode | null; disabled: boolean };
export type Term = { source: string; target: string };
export type RouteName = "translate" | "premium" | "writing" | "asr" | "fallback";
export type Settings = {
  schema: number; providers: Provider[]; routes: Record<RouteName, Route>;
  voice_engine: "local" | "online"; voice_model: string;
  target_lang: string; reverse_lang: string; tone: string; custom_prompt: string; realtime: boolean; insert_mode: InsertMode;
  hotkeys: { input: string; reverse: string; voice: string }; paused: boolean; theme: string; opacity: number; history_enabled: boolean;
  app_rules: AppRule[]; glossary: Term[]; panel_position: [number, number] | null;
};
export type Boot = { settings: Settings; keys: string[]; languages: [string, string][]; tones: [string, string][]; hotkey_errors: string[]; version: string };
export type HistoryItem = { id: number; time: number; source: string; translation: string; target_lang: string; app: string; favorite: boolean };
export type Translation = { text: string; model: string; missing: string[] };
export type VoiceModel = { id: string; title: string; description: string; languages: string[]; installed: boolean; installed_size: number; archive_size: number; memory: number; license_spdx: string; license_source: string; license_notice: string; import_files: { name: string; url: string }[] };
export type VoiceModels = { available: boolean; selected: string; models: VoiceModel[] };
export type Kind = "translate" | "polish" | "reverse";

export const call = <T = void>(cmd: string, args?: Record<string, unknown>) => invoke<T>(cmd, args);

let counter = 0;
export function translate(req: { kind: Kind; text: string; target_lang: string; tone: string; premium?: boolean }, onText: (t: string) => void) {
  const id = `t${++counter}`;
  const channel = new Channel<string>();
  let live = true;
  channel.onmessage = (t) => { if (live) onText(t); };
  const done = invoke<Translation>("translate", { req: { ...req, id }, onText: channel }).finally(() => { live = false; });
  return { done, cancel: () => { live = false; void call("cancel", { id }); } };
}

/** 与后端 MAX_INPUT_CHARS 一致。按字符数，一个表情算一到几个字。 */
export const MAX_CHARS = 8000;
export const chars = (t: string) => [...t.trim()].length;

/** 用户常把整段配置或“地址 + Key”一起复制过来，从里面认出两样东西。 */
export function readConfig(t: string) {
  const url = (/base_?url["']?\s*[=:]\s*["']?(https?:\/\/[^\s"'，。；,;]+)/i.exec(t) ?? /(https?:\/\/[^\s"'，。；,;]+)/i.exec(t))?.[1] ?? "";
  return { url: /^https?:\/\/sk-/i.test(url) ? "" : url, key: /\bsk-[A-Za-z0-9_-]{16,}/.exec(t)?.[0] ?? "" };
}

export const mb = (bytes: number) => `${Math.round(bytes / 1e6)} MB`;

/** 下载或从文件安装识别模型。返回 false 表示用户没有选文件。 */
export function installModel(id: string, files: boolean, onText: (t: string) => void) {
  const channel = new Channel<{ stage: string; downloaded: number; total: number }>();
  let live = true;
  channel.onmessage = (p) => { if (live) onText(`${{ download: "正在下载", import: "正在读取" }[p.stage] ?? "正在安装"} ${Math.floor((p.downloaded * 100) / Math.max(1, p.total))}%`); };
  return call<boolean>("voice_model_install", { id, files, onProgress: channel }).finally(() => { live = false; });
}

/** 监听后端事件，始终调用最新的处理函数。必须写明本窗口：不写的话，发给别的窗口的消息也会收到。 */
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
  document.documentElement.style.setProperty("--alpha", `${s.opacity}%`);
}
