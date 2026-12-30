import { useCallback, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { applyTheme, call, useEvent, type Boot } from "./api";
import { InputPanel, ReversePanel } from "./Panels";
import { SettingsView } from "./Settings";
import "./style.css";

const view = new URLSearchParams(location.search).get("view") ?? "input";
document.documentElement.dataset.view = view;

function Root() {
  const [boot, setBoot] = useState<Boot | null>(null);
  const load = useCallback(() => call<Boot>("bootstrap").then((b) => { applyTheme(b.settings); setBoot(b); }), []);
  useEffect(() => { void load(); }, [load]);
  useEvent("settings", load);
  useEffect(() => {
    const m = matchMedia("(prefers-color-scheme: dark)");
    const f = () => boot && applyTheme(boot.settings);
    m.addEventListener("change", f);
    return () => m.removeEventListener("change", f);
  }, [boot]);
  if (!boot) return null;
  if (view === "settings") return <SettingsView boot={boot} />;
  return view === "reverse" ? <ReversePanel boot={boot} /> : <InputPanel boot={boot} />;
}
createRoot(document.getElementById("root")!).render(<Root />);
