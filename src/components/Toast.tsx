import { AnimatePresence } from "motion/react";
import * as m from "motion/react-m";
import { createContext, useCallback, useContext, useState, type ReactNode } from "react";
import { AlertTriangle, CheckCircle2, Info, X } from "lucide-react";
import { cx } from "./ui";

type ToastTone = "ok" | "info" | "error";
interface ToastItem {
  id: number;
  tone: ToastTone;
  title: string;
  body?: string;
}

const Ctx = createContext<(tone: ToastTone, title: string, body?: string) => void>(() => {});

export function ToastProvider({ children }: { children: ReactNode }) {
  const [items, setItems] = useState<ToastItem[]>([]);
  const push = useCallback((tone: ToastTone, title: string, body?: string) => {
    const id = Date.now() + Math.random();
    setItems((x) => [...x.slice(-3), { id, tone, title, body }]);
    window.setTimeout(() => setItems((x) => x.filter((t) => t.id !== id)), tone === "error" ? 8000 : 4500);
  }, []);
  return (
    <Ctx.Provider value={push}>
      {children}
      <div className="pointer-events-none fixed bottom-5 right-5 z-[60] flex w-96 flex-col" aria-live="polite">
        <AnimatePresence>
        {items.map((t) => (
          <m.div
            key={t.id}
            className="overlay pointer-events-auto mt-2 flex items-start gap-3 overflow-hidden rounded-lg border border-line px-4 py-3"
            initial={{ opacity: 0, y: 24, scale: 0.96 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, x: 48 }}
          >
            <div className="mt-0.5">
              {t.tone === "ok" && <CheckCircle2 className="size-4 text-ok" />}
              {t.tone === "info" && <Info className="size-4 text-accent" />}
              {t.tone === "error" && <AlertTriangle className="size-4 text-danger" />}
            </div>
            <div className="min-w-0 flex-1">
              <div className={cx("text-[13px] font-semibold", t.tone === "error" && "text-danger")}>{t.title}</div>
              {t.body && <div className="selectable mt-0.5 break-words text-[12.5px] text-muted">{t.body}</div>}
            </div>
            <button className="rounded-full p-1 text-muted hover:bg-hover" aria-label="Dismiss" onClick={() => setItems((x) => x.filter((i) => i.id !== t.id))}>
              <X className="size-3.5" />
            </button>
          </m.div>
        ))}
        </AnimatePresence>
      </div>
    </Ctx.Provider>
  );
}

export function useToast() {
  return useContext(Ctx);
}
