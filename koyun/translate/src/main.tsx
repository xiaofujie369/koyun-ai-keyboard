import { useCallback, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { applyTheme, call, message, type Boot } from "./api";
import { SettingsView } from "./Settings";
import "./style.css";

function Root() {
  const [boot, setBoot] = useState<Boot | null>(null);
  const [bad, setBad] = useState("");
  const load = useCallback(() => call<Boot>("bootstrap").then((b) => { applyTheme(b.settings); setBoot(b); return b; }), []);
  useEffect(() => { load().catch((e) => setBad(message(e))); }, [load]);
  useEffect(() => {
    const m = matchMedia("(prefers-color-scheme: dark)");
    const f = () => boot && applyTheme(boot.settings);
    m.addEventListener("change", f);
    return () => m.removeEventListener("change", f);
  }, [boot]);
  if (bad) return <p className="notice bad" role="alert">{bad}</p>;
  return boot && <SettingsView boot={boot} reload={load} />;
}
createRoot(document.getElementById("root")!).render(<Root />);
