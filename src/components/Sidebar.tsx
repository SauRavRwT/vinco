import { AnimatePresence } from "motion/react";
import * as m from "motion/react-m";
import {
  Cpu,
  DatabaseZap,
  Gamepad2,
  LayoutDashboard,
  Leaf,
  ListTree,
  Moon,
  Rocket,
  ScrollText,
  Settings as SettingsIcon,
  ShieldCheck,
  SlidersHorizontal,
  Sun,
  Trash2,
  type LucideIcon,
} from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";
import { api, errorText } from "../lib/api";
import { useApp, type PageId } from "../lib/app-context";
import { useToast } from "./Toast";
import { cx } from "./ui";

const groups: { id: PageId; label: string; icon: LucideIcon }[][] = [
  [{ id: "dashboard", label: "Dashboard", icon: LayoutDashboard }],
  [
    { id: "junk", label: "Junk Cleaner", icon: Trash2 },
    { id: "registry", label: "Registry Cleaner", icon: DatabaseZap },
  ],
  [
    { id: "ram", label: "RAM Optimizer", icon: Cpu },
    { id: "processes", label: "Process Manager", icon: ListTree },
    { id: "startup", label: "Startup Manager", icon: Rocket },
    { id: "profiles", label: "Optimization Profiles", icon: SlidersHorizontal },
  ],
  [
    { id: "games", label: "Game Protection", icon: Gamepad2 },
    { id: "logs", label: "Activity Logs", icon: ScrollText },
    { id: "settings", label: "Settings", icon: SettingsIcon },
  ],
];

function ThemeToggle() {
  const { dark, toggleTheme } = useApp();
  const toast = useToast();
  const label = dark ? "Switch to light theme" : "Switch to dark theme";
  const Icon = dark ? Moon : Sun;
  return (
    <button
      className="relative flex size-9 items-center justify-center overflow-hidden rounded-full text-muted transition-colors hover:bg-hover hover:text-fg focus-visible:outline-2 focus-visible:outline-accent"
      aria-label={label}
      title={label}
      onClick={() => void toggleTheme().catch((e) => toast("error", "Could not change the theme", errorText(e)))}
    >
      <AnimatePresence mode="popLayout" initial={false}>
        <m.span
          key={dark ? "moon" : "sun"}
          initial={{ y: 20, rotate: -50, opacity: 0 }}
          animate={{ y: 0, rotate: 0, opacity: 1 }}
          exit={{ y: -20, rotate: 50, opacity: 0 }}
        >
          <Icon className="size-[18px]" />
        </m.span>
      </AnimatePresence>
    </button>
  );
}

export function Sidebar() {
  const { page, navigate, info, low } = useApp();
  const toast = useToast();
  const [elevating, setElevating] = useState(false);
  const list = useRef<HTMLDivElement>(null);
  const [pillY, setPillY] = useState<number | null>(null);

  useLayoutEffect(() => {
    setPillY(list.current?.querySelector<HTMLElement>('[aria-current="page"]')?.offsetTop ?? null);
  }, [page]);

  return (
    <nav className="flex h-full w-[244px] shrink-0 flex-col rounded-xl bg-sidebar p-2.5 shadow-card" aria-label="Main navigation">
      <div className="mb-3 flex items-center gap-2.5 pl-2 pt-1">
        <div className="flex size-9 items-center justify-center rounded-md bg-accent text-accent-fg">
          <ShieldCheck className="size-5" />
        </div>
        <div className="min-w-0 flex-1 leading-tight">
          <div className="font-display text-[15px] font-semibold">vinco</div>
          <div className="truncate text-[11.5px] text-muted">Game-safe system care</div>
        </div>
        <ThemeToggle />
      </div>

      <div ref={list} className="relative min-h-0 flex-1 overflow-y-auto">
        {pillY !== null && (
          <m.span aria-hidden className="absolute inset-x-0 top-0 h-[38px] rounded-full bg-accent-soft" initial={false} animate={{ y: pillY }} />
        )}
        {groups.map((items, i) => (
          <ul key={i} className={cx("space-y-0.5", i > 0 && "mt-3")}>
            {items.map(({ id, label, icon: Icon }) => {
              const active = page === id;
              return (
                <li key={id}>
                  <button
                    onClick={() => navigate(id)}
                    aria-current={active ? "page" : undefined}
                    className={cx(
                      "flex h-[38px] w-full items-center gap-3 rounded-full px-3.5 text-left text-[13.5px] transition-colors focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent",
                      active ? "font-semibold text-accent" : "text-muted hover:bg-hover hover:text-fg",
                    )}
                  >
                    <Icon className="size-[18px]" />
                    {label}
                  </button>
                </li>
              );
            })}
          </ul>
        ))}
      </div>

      {low && (
        <button
          className="mt-2 flex items-center gap-2 rounded-full px-3.5 py-1.5 text-left text-[12px] text-muted hover:bg-hover"
          onClick={() => navigate("settings")}
        >
          <Leaf className="size-3.5 text-ok" /> Low-resource mode is on
        </button>
      )}
      <div className="mt-2 rounded-lg bg-surface px-3.5 py-3 text-[12px]">
        <div className="font-medium">{info?.elevated ? "Administrator" : "Standard user"}</div>
        <p className="mt-0.5 text-muted">
          {info?.elevated ? "Windows-wide locations are available." : "Some Windows locations need administrator."}
        </p>
        {info && !info.elevated && (
          <button
            className="mt-1.5 text-[12px] font-medium text-accent hover:underline disabled:opacity-50"
            disabled={elevating}
            onClick={async () => {
              setElevating(true);
              try {
                await api.restartAsAdmin();
              } catch (e) {
                toast("error", "Not elevated", errorText(e));
              } finally {
                setElevating(false);
              }
            }}
          >
            Restart as administrator
          </button>
        )}
      </div>
    </nav>
  );
}
