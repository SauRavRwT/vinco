import { createContext, useCallback, useContext, useEffect, useState, type ReactNode } from "react";
import { api, errorText } from "./api";
import type { AppInfo, Settings } from "./types";

export type PageId = "dashboard" | "ram" | "processes" | "junk" | "games" | "startup" | "profiles" | "logs" | "settings";

interface AppCtx {
  settings: Settings | null;
  saveSettings: (s: Settings) => Promise<Settings>;
  setSettingsLocal: (s: Settings) => void;
  info: AppInfo | null;
  page: PageId;
  navigate: (p: PageId) => void;
}

const Ctx = createContext<AppCtx | null>(null);

function applyTheme(theme: Settings["theme"] | undefined) {
  const dark = theme === "dark" || (theme !== "light" && window.matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.classList.toggle("dark", dark);
}

export function AppProvider({ children }: { children: ReactNode }) {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [page, setPage] = useState<PageId>("dashboard");

  useEffect(() => {
    applyTheme("system");
    api.settings().then(setSettings).catch((e) => console.error(errorText(e)));
    api.appInfo().then(setInfo).catch(() => {});
  }, []);

  useEffect(() => {
    applyTheme(settings?.theme);
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const fn = () => applyTheme(settings?.theme);
    mq.addEventListener("change", fn);
    return () => mq.removeEventListener("change", fn);
  }, [settings?.theme]);

  const saveSettings = useCallback(async (s: Settings) => {
    const saved = await api.updateSettings(s);
    setSettings(saved);
    return saved;
  }, []);

  return (
    <Ctx.Provider value={{ settings, saveSettings, setSettingsLocal: setSettings, info, page, navigate: setPage }}>{children}</Ctx.Provider>
  );
}

export function useApp() {
  const c = useContext(Ctx);
  if (!c) throw new Error("useApp outside provider");
  return c;
}
