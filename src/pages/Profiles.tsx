import { Check, Gamepad2, Gauge, Scale, SlidersHorizontal } from "lucide-react";
import { useEffect, useState } from "react";
import { useToast } from "../components/Toast";
import {
  Badge,
  Banner,
  Button,
  Card,
  PageHeader,
  Spinner,
  Toggle,
  cx,
} from "../components/ui";
import { api, errorText } from "../lib/api";
import { useApp } from "../lib/app-context";
import { useAsync } from "../lib/hooks";
import type { ProfileConfig, ProfileKind } from "../lib/types";

const icons: Record<ProfileKind, React.ReactNode> = {
  balanced: <Scale className="size-5" />,
  gaming: <Gamepad2 className="size-5" />,
  performance: <Gauge className="size-5" />,
  custom: <SlidersHorizontal className="size-5" />,
};

export function Profiles() {
  const toast = useToast();
  const { settings, setSettingsLocal } = useApp();
  const { data, setData, loading } = useAsync(api.profiles);
  const [custom, setCustom] = useState<ProfileConfig | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (data && !custom)
      setCustom(data.profiles.find((p) => p.kind === "custom")?.config ?? null);
  }, [data, custom]);

  const activate = async (kind: ProfileKind) => {
    try {
      const r = await api.setProfile(kind);
      setData(r);
      if (settings) setSettingsLocal({ ...settings, activeProfile: kind });
      toast(
        "ok",
        `${r.profiles.find((p) => p.kind === kind)?.name} profile active`,
      );
    } catch (e) {
      toast("error", "Could not switch profile", errorText(e));
    }
  };

  const saveCustom = async () => {
    if (!custom) return;
    setSaving(true);
    try {
      const r = await api.updateCustomProfile(custom);
      setData(r);
      setCustom(r.profiles.find((p) => p.kind === "custom")?.config ?? custom);
      toast("ok", "Custom profile saved");
    } catch (e) {
      toast("error", "Could not save", errorText(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <>
      <PageHeader
        title="Optimization Profiles"
        subtitle="Profiles change how vinco behaves, including whether it closes applications automatically when memory runs low. They never disable Windows services, security features or updates to inflate benchmark numbers."
      />
      {loading && !data ? (
        <Spinner />
      ) : (
        <>
          <div className="mb-6 grid grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-4">
            {data?.profiles.map((p) => {
              const active = data.active === p.kind;
              return (
                <Card
                  key={p.kind}
                  className={cx(
                    "flex flex-col",
                    active && "border-accent ring-1 ring-accent",
                  )}
                >
                  <div className="mb-3 flex items-center justify-between">
                    <div
                      className={cx(
                        "flex size-10 items-center justify-center rounded-lg",
                        active
                          ? "bg-accent text-accent-fg"
                          : "bg-accent-soft text-accent",
                      )}
                    >
                      {icons[p.kind]}
                    </div>
                    {active && (
                      <Badge tone="accent">
                        <Check className="size-3" /> Active
                      </Badge>
                    )}
                  </div>
                  <h3 className="font-display text-[17px] font-semibold">
                    {p.name}
                  </h3>
                  <p className="mt-1 text-[12.5px] text-muted">
                    {p.description}
                  </p>
                  <ul className="mt-3 flex-1 space-y-1.5 text-[12.5px]">
                    {p.behaviours.map((b) => (
                      <li key={b} className="flex gap-2">
                        <Check className="mt-0.5 size-3.5 shrink-0 text-ok" />
                        {b}
                      </li>
                    ))}
                  </ul>
                  <Button
                    className="mt-4"
                    variant={active ? "secondary" : "primary"}
                    disabled={active}
                    onClick={() => void activate(p.kind)}
                  >
                    {active ? "Active" : "Activate"}
                  </Button>
                </Card>
              );
            })}
          </div>

          {custom && (
            <Card>
              <h3 className="font-display text-[15px] font-semibold">
                Custom profile
              </h3>
              <p className="mt-0.5 text-[12.5px] text-muted">
                Applies when the Custom profile is active.
              </p>
              <div className="mt-3 divide-y divide-line">
                <Toggle
                  checked={custom.suggestProcessClosing}
                  onChange={(v) =>
                    setCustom({ ...custom, suggestProcessClosing: v })
                  }
                  label="Suggest applications to close"
                  description="Shown in the RAM Optimizer"
                />
                <div className="flex items-center justify-between gap-6 py-2.5">
                  <div>
                    <div className="text-[13.5px]">
                      Memory threshold for suggestions
                    </div>
                    <div className="mt-0.5 text-[12.5px] text-muted">
                      Only applications using at least this much memory are
                      suggested
                    </div>
                  </div>
                  <div className="flex items-center gap-3">
                    <input
                      type="range"
                      min={50}
                      max={4096}
                      step={50}
                      value={custom.memoryThresholdMb}
                      onChange={(e) =>
                        setCustom({
                          ...custom,
                          memoryThresholdMb: Number(e.target.value),
                        })
                      }
                      className="w-48 accent-[var(--app-accent)]"
                      aria-label="Memory threshold"
                    />
                    <span className="tabular w-20 text-right text-[13px] font-medium">
                      {custom.memoryThresholdMb} MB
                    </span>
                  </div>
                </div>
                <Toggle
                  checked={custom.autoOptimize}
                  disabled={!custom.suggestProcessClosing}
                  onChange={(v) => setCustom({ ...custom, autoOptimize: v })}
                  label="Close applications automatically when memory runs low"
                  description="The largest open applications above the threshold are asked to close (never forced) until memory use is back under the limit. Games, launchers, anti-cheat, security software, excluded apps and the window you are using are never closed."
                />
                {custom.autoOptimize && custom.suggestProcessClosing && (
                  <div className="flex items-center justify-between gap-6 py-2.5">
                    <div>
                      <div className="text-[13.5px]">Run when memory use reaches</div>
                      <div className="mt-0.5 text-[12.5px] text-muted">
                        Checked every 20 seconds (every minute in low-resource mode)
                      </div>
                    </div>
                    <div className="flex items-center gap-3">
                      <input
                        type="range"
                        min={50}
                        max={95}
                        step={5}
                        value={custom.autoOptimizeAtPercent}
                        onChange={(e) =>
                          setCustom({
                            ...custom,
                            autoOptimizeAtPercent: Number(e.target.value),
                          })
                        }
                        className="w-48 accent-[var(--app-accent)]"
                        aria-label="Memory use that starts automatic optimization"
                      />
                      <span className="tabular w-20 text-right text-[13px] font-medium">
                        {custom.autoOptimizeAtPercent}%
                      </span>
                    </div>
                  </div>
                )}
                <Toggle
                  checked={custom.includeBackgroundApps}
                  onChange={(v) =>
                    setCustom({ ...custom, includeBackgroundApps: v })
                  }
                  label="Include background applications"
                  description="Windowless user applications (never services, drivers, security or games). They are only ever ended with your confirmation, never automatically."
                />
                <Toggle
                  checked={custom.preselectSafeFiles}
                  onChange={(v) =>
                    setCustom({ ...custom, preselectSafeFiles: v })
                  }
                  label="Pre-select safe (GREEN) files after a scan"
                  description="You still review and confirm before anything is cleaned"
                />
                <Toggle
                  checked={custom.quietNotifications}
                  onChange={(v) =>
                    setCustom({ ...custom, quietNotifications: v })
                  }
                  label="Quiet mode"
                  description="Suppress this app's notifications"
                />
                <Toggle
                  checked={custom.pauseScansWhileGaming}
                  onChange={(v) =>
                    setCustom({ ...custom, pauseScansWhileGaming: v })
                  }
                  label="Pause automatic scans while a game is running"
                />
              </div>
              <div className="mt-4 flex items-center justify-between gap-4">
                <Banner tone="info">
                  Game, launcher, anti-cheat and Windows protection is the same
                  in every profile and cannot be turned off here.
                </Banner>
                <Button
                  variant="primary"
                  loading={saving}
                  onClick={() => void saveCustom()}
                >
                  Save custom profile
                </Button>
              </div>
            </Card>
          )}
        </>
      )}
    </>
  );
}
