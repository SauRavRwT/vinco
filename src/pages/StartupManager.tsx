import { Lock, RefreshCw, Rocket, ShieldCheck } from "lucide-react";
import { useState } from "react";
import { useToast } from "../components/Toast";
import {
  Badge,
  Banner,
  Button,
  Card,
  CardTitle,
  PageHeader,
  Spinner,
  Toggle,
} from "../components/ui";
import { api, errorText } from "../lib/api";
import { useApp } from "../lib/app-context";
import { useAsync } from "../lib/hooks";
import type { StartupEntry } from "../lib/types";

export function StartupManager() {
  const toast = useToast();
  const { settings, setSettingsLocal } = useApp();
  const entries = useAsync(api.startupEntries);
  const self = useAsync(api.selfStartup);
  const [busyId, setBusyId] = useState<string | null>(null);

  const setSelf = async (enabled: boolean, minimized: boolean) => {
    try {
      const s = await api.setSelfStartup(enabled, minimized);
      self.setData(s);
      if (settings)
        setSettingsLocal({
          ...settings,
          launchOnStartup: s.registered,
          startMinimized: minimized,
        });
      toast(
        "ok",
        enabled
          ? "vinco will start with Windows"
          : "Automatic startup disabled",
      );
      void entries.reload();
    } catch (e) {
      toast("error", "Could not change startup", errorText(e));
    }
  };

  const toggle = async (e: StartupEntry, enabled: boolean) => {
    setBusyId(e.id);
    try {
      const updated = await api.setStartupEntry(e.id, enabled);
      entries.setData((list) =>
        (list ?? []).map((x) => (x.id === e.id ? updated : x)),
      );
      toast(
        "ok",
        `${e.name} ${enabled ? "enabled" : "disabled"} at startup`,
        "You can change this back at any time.",
      );
    } catch (err) {
      toast("error", `Could not change ${e.name}`, errorText(err));
    } finally {
      setBusyId(null);
    }
  };

  const list = (entries.data ?? []).filter((e) => !e.isSelf);
  const s = self.data;

  return (
    <>
      <PageHeader
        title="Startup Manager"
        subtitle="Choose what starts with Windows. Disabling uses the same reversible switch as Task Manager — entries are never deleted."
        actions={
          <Button
            icon={<RefreshCw className="size-4" />}
            onClick={() => {
              void entries.reload();
              void self.reload();
            }}
            loading={entries.loading}
          >
            Refresh
          </Button>
        }
      />

      <Card className="mb-5">
        <CardTitle
          icon={<Rocket className="size-5" />}
          title="vinco"
          subtitle="Registered per user (HKCU Run). No scheduled tasks or services are created, and removing it only removes this app's own entry."
        />
        {s ? (
          <div className="divide-y divide-line">
            <Toggle
              checked={s.registered}
              onChange={(v) =>
                void setSelf(v, s.minimized || !!settings?.startMinimized)
              }
              label="Launch vinco when Windows starts"
              description={s.registered ? "Enabled" : "Disabled"}
            />
            <Toggle
              checked={s.minimized}
              disabled={!s.registered}
              onChange={(v) => void setSelf(true, v)}
              label="Start minimized to the tray"
              description="Runs quietly in the notification area until you open it"
            />
            {s.disabledInTaskManager && (
              <div className="pt-3">
                <Banner tone="warn">
                  The entry is disabled in Task Manager. Turning it on here
                  re-enables it.
                </Banner>
              </div>
            )}
          </div>
        ) : (
          <Spinner />
        )}
      </Card>

      {entries.error && (
        <div className="mb-4">
          <Banner tone="danger">{entries.error}</Banner>
        </div>
      )}

      <Card padded={false}>
        <div className="flex items-center justify-between border-b border-line px-5 py-4">
          <div>
            <h3 className="font-display text-[15px] font-semibold">
              Windows startup applications
            </h3>
            <p className="mt-0.5 text-[12.5px] text-muted">
              {list.filter((e) => e.enabled).length} of {list.length} enabled.
              Security, driver, cloud-sync and anti-cheat entries are kept
              enabled.
            </p>
          </div>
        </div>
        {entries.loading && !entries.data ? (
          <div className="flex items-center gap-2 px-5 py-6 text-muted">
            <Spinner /> Reading startup entries…
          </div>
        ) : (
          <table className="w-full text-[13px]">
            <thead className="text-left text-[12px] text-muted">
              <tr className="border-b border-line">
                <th className="px-5 py-2 font-medium">Application</th>
                <th className="px-2 py-2 font-medium">Location</th>
                <th className="px-2 py-2 font-medium">Startup impact</th>
                <th className="px-5 py-2 text-right font-medium">Status</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-line">
              {list.map((e) => (
                <tr key={e.id} className="hover:bg-hover">
                  <td className="max-w-[460px] px-5 py-2.5">
                    <div className="flex items-center gap-2">
                      <span className="truncate font-medium">{e.name}</span>
                      {!e.eligible && (
                        <span title={e.reason ?? ""}>
                          <ShieldCheck className="size-3.5 text-ok" />
                        </span>
                      )}
                    </div>
                    <div className="truncate text-[11.5px] text-muted">
                      {e.publisher ?? "Unknown publisher"}
                    </div>
                    <div
                      className="selectable truncate font-mono text-[11px] text-subtle"
                      title={e.command}
                    >
                      {e.command}
                    </div>
                  </td>
                  <td className="px-2 py-2.5 text-[12.5px] text-muted">
                    {e.location}
                  </td>
                  <td className="px-2 py-2.5">
                    <Badge title="Windows does not expose startup impact measurements through a public API">
                      {e.impact}
                    </Badge>
                  </td>
                  <td className="px-5 py-2.5">
                    <div className="flex items-center justify-end gap-3">
                      {e.requiresAdmin && e.eligible && (
                        <span title="Applies to all users — requires administrator">
                          <Lock className="size-3.5 text-muted" />
                        </span>
                      )}
                      <span className="w-16 text-right text-[12px] text-muted">
                        {e.enabled ? "Enabled" : "Disabled"}
                      </span>
                      {busyId === e.id ? (
                        <Spinner />
                      ) : (
                        <Toggle
                          checked={e.enabled}
                          disabled={!e.eligible || e.requiresAdmin}
                          onChange={(v) => void toggle(e, v)}
                        />
                      )}
                    </div>
                    {!e.eligible && (
                      <div className="mt-0.5 text-right text-[11px] text-muted">
                        {e.reason}
                      </div>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>
    </>
  );
}
