import { RefreshCw, ScrollText, Trash2 } from "lucide-react";
import { useState } from "react";
import { useToast } from "../components/Toast";
import { Badge, Button, Card, ConfirmDialog, EmptyState, PageHeader, SearchInput, Spinner } from "../components/ui";
import { api, errorText } from "../lib/api";
import { dateTime } from "../lib/format";
import { useAsync } from "../lib/hooks";
import type { LogCategory, LogResult } from "../lib/types";

const cats: { value: LogCategory | "all"; label: string }[] = [
  { value: "all", label: "All activity" },
  { value: "ramOptimization", label: "RAM optimization" },
  { value: "process", label: "Processes" },
  { value: "cleanup", label: "File cleanup" },
  { value: "registry", label: "Registry" },
  { value: "exclusion", label: "Exclusions" },
  { value: "gameDetection", label: "Game detection" },
  { value: "gameProtection", label: "Game protection" },
  { value: "startup", label: "Startup" },
  { value: "service", label: "Services" },
  { value: "profile", label: "Profiles" },
  { value: "settings", label: "Settings" },
  { value: "system", label: "System" },
];

const tone: Record<LogResult, "ok" | "warn" | "danger" | "neutral" | "accent"> = { success: "ok", partial: "warn", failed: "danger", skipped: "neutral", info: "accent" };

export function ActivityLogs() {
  const toast = useToast();
  const [cat, setCat] = useState<LogCategory | "all">("all");
  const [q, setQ] = useState("");
  const [confirm, setConfirm] = useState(false);
  const { data, loading, reload } = useAsync(() => api.logs(1000, cat === "all" ? undefined : cat), [cat]);
  const list = (data ?? []).filter((e) => !q || `${e.action} ${e.target} ${e.details ?? ""} ${e.error ?? ""}`.toLowerCase().includes(q.toLowerCase()));

  return (
    <>
      <PageHeader
        title="Activity Logs"
        subtitle="Every scan, cleanup, process action, exclusion and setting change. File contents and personal data are never logged; your user folder appears as %USERPROFILE%."
        actions={
          <>
            <Button icon={<RefreshCw className="size-4" />} onClick={() => void reload()} loading={loading}>Refresh</Button>
            <Button icon={<Trash2 className="size-4" />} onClick={() => setConfirm(true)}>Clear log</Button>
          </>
        }
      />
      <div className="mb-3 flex flex-wrap items-center gap-3">
        <select value={cat} onChange={(e) => setCat(e.target.value as LogCategory | "all")} className="h-9 rounded-full border border-line-strong bg-surface-2 px-3 text-[13px] outline-none focus:border-accent" aria-label="Category">
          {cats.map((c) => <option key={c.value} value={c.value}>{c.label}</option>)}
        </select>
        <SearchInput value={q} onChange={setQ} placeholder="Search activity" />
      </div>
      <Card padded={false}>
        {loading && !data ? (
          <div className="flex items-center gap-2 px-5 py-6 text-muted"><Spinner /> Loading…</div>
        ) : list.length === 0 ? (
          <EmptyState icon={<ScrollText className="size-8" />} title="No activity yet" />
        ) : (
          <div className="max-h-[calc(100vh-260px)] overflow-auto">
            <table className="w-full text-[13px]">
              <thead className="sticky-head sticky top-0 z-10 text-left text-[12px] text-muted">
                <tr className="border-b border-line">
                  <th className="px-5 py-2 font-medium">Date and time</th>
                  <th className="px-2 py-2 font-medium">Action</th>
                  <th className="px-2 py-2 font-medium">Target</th>
                  <th className="px-2 py-2 font-medium">Result</th>
                  <th className="px-5 py-2 font-medium">Details / errors</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-line">
                {list.map((e) => (
                  <tr key={e.id} className="align-top hover:bg-hover">
                    <td className="tabular whitespace-nowrap px-5 py-2 text-muted">{dateTime(e.timestamp)}</td>
                    <td className="px-2 py-2"><div className="font-medium">{e.action}</div><div className="text-[11.5px] text-muted">{cats.find((c) => c.value === e.category)?.label}</div></td>
                    <td className="selectable max-w-[280px] break-words px-2 py-2">{e.target}</td>
                    <td className="px-2 py-2"><Badge tone={tone[e.result]}>{e.result[0].toUpperCase() + e.result.slice(1)}</Badge></td>
                    <td className="selectable max-w-[380px] break-words px-5 py-2 text-[12.5px]">
                      {e.details && <div className="text-muted">{e.details}</div>}
                      {e.error && <div className="text-danger">{e.error}</div>}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>
      <ConfirmDialog
        open={confirm}
        title="Clear the activity log?"
        confirmLabel="Clear log"
        danger
        onCancel={() => setConfirm(false)}
        onConfirm={async () => {
          try {
            await api.clearLogs();
            toast("ok", "Activity log cleared");
            await reload();
          } catch (e) {
            toast("error", "Could not clear", errorText(e));
          }
          setConfirm(false);
        }}
      >
        <p>All recorded activity will be removed. A new entry noting that the log was cleared is added.</p>
      </ConfirmDialog>
    </>
  );
}
