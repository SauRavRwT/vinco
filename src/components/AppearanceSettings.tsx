import { Check } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type ReactNode } from "react";
import { api } from "../lib/api";
import { useApp } from "../lib/app-context";
import { glassAllowed, isGlass } from "../lib/appearance";
import type { LowResourceMode, Settings, Style, Theme } from "../lib/types";
import { Banner, Segmented, Toggle, cx } from "./ui";

const styles: { value: Style; label: string; hint: string; wall: string; panel: string }[] = [
  { value: "default", label: "Default", hint: "Calm, solid surfaces", wall: "swatch-default", panel: "swatch-default-panel" },
  { value: "accent", label: "System accent", hint: "Uses your Windows colour", wall: "swatch-accent", panel: "swatch-accent-panel" },
  { value: "liquidGlass", label: "Liquid glass", hint: "Clear, with bright edges", wall: "swatch-wall", panel: "swatch-liquid-panel" },
  { value: "frostedGlass", label: "Frosted glass", hint: "Soft and matte", wall: "swatch-wall", panel: "swatch-frosted-panel" },
];

/** `null` shows no message: changes to the look are visible by themselves. */
type Save = (patch: Partial<Settings>, msg?: string | null) => Promise<void>;

function Row({ title, description, children }: { title: string; description?: string; children: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-6 py-3">
      <div>
        <div className="text-[13.5px]">{title}</div>
        {description && <div className="mt-0.5 text-[12.5px] text-muted">{description}</div>}
      </div>
      {children}
    </div>
  );
}

function StylePicker({ value, onChange }: { value: Style; onChange: (s: Style) => void }) {
  const { dark } = useApp();
  const [palette, setPalette] = useState<string[]>([]);
  useEffect(() => void api.accentPalette().then(setPalette).catch(() => {}), []);
  const root = useRef<HTMLDivElement>(null);
  const move = (e: KeyboardEvent) => {
    const step = e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 0;
    if (!step) return;
    e.preventDefault();
    const i = (styles.findIndex((s) => s.value === value) + step + styles.length) % styles.length;
    onChange(styles[i].value);
    root.current?.querySelectorAll<HTMLElement>("button")[i]?.focus();
  };
  return (
    <div ref={root} role="radiogroup" aria-label="Style" className="grid grid-cols-2 gap-3 py-3 lg:grid-cols-4" style={{ "--swatch-accent": palette[dark ? 1 : 4] } as CSSProperties} onKeyDown={move}>
      {styles.map((s) => {
        const on = s.value === value;
        return (
          <button
            key={s.value}
            role="radio"
            aria-checked={on}
            tabIndex={on ? 0 : -1}
            onClick={() => onChange(s.value)}
            className={cx(
              "rounded-lg border p-2 text-left transition active:scale-[0.98] focus-visible:outline-2 focus-visible:outline-accent",
              on ? "border-accent ring-1 ring-accent" : "border-line hover:border-line-strong",
            )}
          >
            <div aria-hidden className={cx("flex h-[76px] gap-1.5 rounded-md p-2", s.wall)}>
              <div className={cx("w-1/4 rounded-sm", s.panel)} />
              <div className="flex flex-1 flex-col gap-1.5">
                <div className={cx("flex-1 rounded-sm", s.panel)} />
                <div className={cx("flex-1 rounded-sm", s.panel)} />
              </div>
            </div>
            <div className="flex items-center justify-between px-1.5 pb-0.5 pt-2">
              <div>
                <div className="text-[13px] font-medium">{s.label}</div>
                <div className="text-[11.5px] text-muted">{s.hint}</div>
              </div>
              {on && <Check className="size-4 shrink-0 text-accent" />}
            </div>
          </button>
        );
      })}
    </div>
  );
}

export function AppearanceSettings({ settings, save }: { settings: Settings; save: Save }) {
  const { low } = useApp();
  const solid = isGlass(settings.style) && !glassAllowed(low);
  return (
    <>
      <Row title="Theme">
        <Segmented<Theme>
          label="Theme"
          value={settings.theme}
          onChange={(v) => void save({ theme: v }, null)}
          options={[
            { value: "system", label: "System" },
            { value: "light", label: "Light" },
            { value: "dark", label: "Dark" },
          ]}
        />
      </Row>
      <div className="pt-3">
        <div className="text-[13.5px]">Style</div>
        <StylePicker value={settings.style} onChange={(v) => void save({ style: v }, null)} />
        {solid && (
          <div className="pb-3">
            <Banner tone="info">
              {low
                ? "Glass is shown without transparency while low-resource mode is on."
                : "Glass is shown without transparency because transparency effects are turned off in Windows (Settings → Personalization → Colors)."}
            </Banner>
          </div>
        )}
      </div>
      <Toggle
        checked={settings.animations && !low}
        disabled={low}
        onChange={(v) => void save({ animations: v })}
        label="Animations and smooth scrolling"
        description={low ? "Off while low-resource mode is on" : "Also off when animation effects are turned off in Windows"}
      />
    </>
  );
}

export function PerformanceSettings({ settings, save }: { settings: Settings; save: Save }) {
  const { info, low } = useApp();
  const automatic = info?.lowEndDevice
    ? "Automatic turns it on for this PC"
    : "Automatic leaves it off here: this PC has enough memory and processor cores";
  return (
    <>
      <Row title="Low-resource mode" description={settings.lowResourceMode === "auto" ? automatic : "For PCs with little memory or a slow processor"}>
        <Segmented<LowResourceMode>
          label="Low-resource mode"
          value={settings.lowResourceMode}
          onChange={(v) => void save({ lowResourceMode: v }, v === "auto" ? "Low-resource mode is automatic" : `Low-resource mode is ${v}`)}
          options={[
            { value: "auto", label: "Automatic" },
            { value: "on", label: "On" },
            { value: "off", label: "Off" },
          ]}
        />
      </Row>
      <div className="py-3 text-[12.5px] text-muted">
        When it is on:
        <ul className="mt-1.5 grid gap-x-6 gap-y-1 md:grid-cols-2">
          {[
            "No animations, smooth scrolling or glass effects",
            "Live numbers update every 5 seconds or slower",
            "No scan or automatic cleanup at launch",
            "Closing the window to the tray frees its memory at once",
          ].map((t) => (
            <li key={t} className="flex gap-2">
              <Check className={cx("mt-0.5 size-3.5 shrink-0", low ? "text-ok" : "text-subtle")} />
              {t}
            </li>
          ))}
        </ul>
      </div>
    </>
  );
}
