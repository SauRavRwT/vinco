import {
  Activity,
  Cpu,
  Gamepad2,
  LayoutDashboard,
  ListTree,
  Rocket,
  ScrollText,
  Settings as SettingsIcon,
  ShieldCheck,
  SlidersHorizontal,
  Trash2,
} from "lucide-react";
import type { ReactNode } from "react";
import { useState } from "react";
import { api, errorText } from "../lib/api";
import { useApp, type PageId } from "../lib/app-context";
import { useToast } from "./Toast";
import { cx } from "./ui";

const items: { id: PageId; label: string; icon: ReactNode }[] = [
  {
    id: "dashboard",
    label: "Dashboard",
    icon: <LayoutDashboard className="size-[18px]" />,
  },
  { id: "ram", label: "RAM Optimizer", icon: <Cpu className="size-[18px]" /> },
  {
    id: "processes",
    label: "Process Manager",
    icon: <ListTree className="size-[18px]" />,
  },
  {
    id: "junk",
    label: "Junk Cleaner",
    icon: <Trash2 className="size-[18px]" />,
  },
  {
    id: "games",
    label: "Game Protection",
    icon: <Gamepad2 className="size-[18px]" />,
  },
  {
    id: "startup",
    label: "Startup Manager",
    icon: <Rocket className="size-[18px]" />,
  },
  {
    id: "profiles",
    label: "Optimization Profiles",
    icon: <SlidersHorizontal className="size-[18px]" />,
  },
  {
    id: "logs",
    label: "Activity Logs",
    icon: <ScrollText className="size-[18px]" />,
  },
  {
    id: "settings",
    label: "Settings",
    icon: <SettingsIcon className="size-[18px]" />,
  },
];

export function Sidebar() {
  const { page, navigate, info } = useApp();
  const toast = useToast();
  const [elevating, setElevating] = useState(false);
  return (
    <nav
      className="flex h-full w-[248px] shrink-0 flex-col bg-sidebar px-2 pb-3 pt-4"
      aria-label="Main navigation"
    >
      <div className="mb-5 flex items-center gap-2.5 px-3">
        <div className="flex size-8 items-center justify-center rounded-lg bg-accent text-accent-fg">
          <ShieldCheck className="size-[18px]" />
        </div>
        <div className="leading-tight">
          <div className="font-display text-[14px] font-semibold">vinco</div>
          <div className="text-[11.5px] text-muted">Game-safe system care</div>
        </div>
      </div>
      <ul className="flex flex-1 flex-col gap-0.5">
        {items.map((it) => {
          const active = page === it.id;
          return (
            <li key={it.id}>
              <button
                onClick={() => navigate(it.id)}
                aria-current={active ? "page" : undefined}
                className={cx(
                  "relative flex h-9 w-full items-center gap-3 rounded-md px-3 text-left text-[13.5px] transition-colors focus-visible:outline-2 focus-visible:outline-accent",
                  active
                    ? "bg-hover font-medium text-fg"
                    : "text-muted hover:bg-hover hover:text-fg",
                )}
              >
                {active && (
                  <span className="absolute left-0 top-1/2 h-4 w-[3px] -translate-y-1/2 rounded-full bg-accent" />
                )}
                <span className={active ? "text-accent" : ""}>{it.icon}</span>
                {it.label}
              </button>
            </li>
          );
        })}
      </ul>
      <div className="mt-3 rounded-lg border border-line bg-surface px-3 py-2.5 text-[12px]">
        <div className="flex items-center gap-2">
          <Activity
            className={cx("size-3.5", info?.elevated ? "text-warn" : "text-ok")}
          />
          <span className="font-medium">
            {info?.elevated ? "Administrator" : "Standard user"}
          </span>
        </div>
        <p className="mt-1 text-muted">
          {info?.elevated
            ? "Elevated: system-wide cleanup locations are available."
            : "Least privilege. Some Windows locations need administrator."}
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
