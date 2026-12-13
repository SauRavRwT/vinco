import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { flushSync } from "react-dom";
import { api, errorText } from "./api";
import { applyLook, cachedLook, glassAllowed, isDark, isGlass, onSystemLookChange } from "./appearance";
import type { AppInfo, Settings, Theme } from "./types";

export type PageId = "dashboard" | "ram" | "processes" | "junk" | "registry" | "games" | "startup" | "profiles" | "logs" | "settings";

interface AppCtx {
  settings: Settings | null;
  /** Applies a change at once and stores it. Changes made in quick succession are
      combined, never overwritten by one another. */
  saveSettings: (patch: Partial<Settings>) => Promise<void>;
  setSettingsLocal: (s: Settings) => void;
  info: AppInfo | null;
  page: PageId;
  navigate: (p: PageId) => void;
  /** Low-resource mode is in effect (chosen, or automatic on this device). */
  low: boolean;
  /** Whether the UI may animate. */
  animate: boolean;
  dark: boolean;
  toggleTheme: () => Promise<void>;
}

const Ctx = createContext<AppCtx | null>(null);
const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)");

export function AppProvider({ children }: { children: ReactNode }) {
  const [settings, setSettingsState] = useState<Settings | null>(null);
  // The newest settings, including changes that have not been rendered yet.
  const latest = useRef<Settings | null>(null);
  const saving = useRef<Promise<unknown>>(Promise.resolve());
  const setSettings = useCallback((s: Settings) => {
    latest.current = s;
    setSettingsState(s);
  }, []);
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [page, setPage] = useState<PageId>("dashboard");
  const [cached] = useState(cachedLook);
  const [accent, setAccent] = useState(cached.accent);
  // Bumped when Windows switches theme, transparency or motion settings.
  const [, setSystemChange] = useState(0);

  const low = settings && info ? settings.lowResourceMode === "on" || (settings.lowResourceMode === "auto" && info.lowEndDevice) : cached.low;
  const theme = settings?.theme ?? cached.theme;
  const style = settings?.style ?? cached.style;
  const animate = !low && (settings?.animations ?? true) && !reducedMotion.matches;
  const dark = isDark(theme);
  const backdrop = isGlass(style) && glassAllowed(low);

  useEffect(() => {
    const ready = Promise.all([
      api.settings().then(setSettings).catch((e) => console.error(errorText(e))),
      api.appInfo().then(setInfo).catch(() => {}),
    ]);
    // The window stays hidden until the final colours are in place.
    void ready.then(() => window.setTimeout(() => void api.uiReady().catch(() => {}), 30));

    const bump = () => setSystemChange((n) => n + 1);
    reducedMotion.addEventListener("change", bump);
    const off = onSystemLookChange(bump);
    return () => {
      reducedMotion.removeEventListener("change", bump);
      off();
    };
  }, []);

  // The accent colour can be changed in Windows at any time; check on return.
  useEffect(() => {
    if (style !== "accent") return;
    const load = () => void api.accentPalette().then((p) => setAccent((old) => (old.join() === p.join() ? old : p))).catch(() => {});
    load();
    window.addEventListener("focus", load);
    return () => window.removeEventListener("focus", load);
  }, [style]);

  useEffect(() => applyLook({ theme, style, low, accent }), [theme, style, low, accent, dark, backdrop]);

  useEffect(() => {
    document.documentElement.toggleAttribute("data-still", !animate);
  }, [animate]);

  useEffect(() => {
    if (!settings) return;
    void api.windowAppearance(theme === "system" ? null : theme === "dark", backdrop).catch(() => {});
  }, [settings, theme, backdrop]);

  const saveSettings = useCallback(
    async (patch: Partial<Settings>) => {
      if (!latest.current) return;
      const wanted: Settings = { ...latest.current, ...patch };
      setSettings(wanted);
      // One at a time, so an older save can never finish last.
      const run = saving.current.then(() => api.updateSettings(wanted));
      saving.current = run.catch(() => {});
      try {
        const saved = await run;
        // Unless something was changed meanwhile, take the cleaned-up values.
        if (latest.current === wanted) setSettings(saved);
      } catch (e) {
        // Back to what is really stored.
        await api.settings().then(setSettings).catch(() => {});
        throw e;
      }
    },
    [setSettings],
  );

  const toggleTheme = useCallback(async () => {
    const next: Theme = dark ? "light" : "dark";
    // Cross-fade the whole window in one step instead of every element by itself.
    if (animate && document.startViewTransition) {
      let saved: Promise<void> | undefined;
      const fade = document.startViewTransition(() => {
        flushSync(() => void (saved = saveSettings({ theme: next })));
        applyLook({ theme: next, style, low, accent });
      });
      await fade.updateCallbackDone;
      await saved;
    } else {
      await saveSettings({ theme: next });
    }
  }, [dark, style, low, accent, animate, saveSettings]);

  const value = useMemo(
    () => ({ settings, saveSettings, setSettingsLocal: setSettings, info, page, navigate: setPage, low, animate, dark, toggleTheme }),
    [settings, saveSettings, setSettings, info, page, low, animate, dark, toggleTheme],
  );
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export function useApp() {
  const c = useContext(Ctx);
  if (!c) throw new Error("useApp outside provider");
  return c;
}
