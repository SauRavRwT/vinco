import {
  Ban,
  Eye,
  RefreshCw,
  Shield,
  ShieldCheck,
  X,
  XCircle,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { useToast } from "../components/Toast";
import {
  Badge,
  Banner,
  Button,
  Card,
  Checkbox,
  ConfirmDialog,
  KeyValue,
  PageHeader,
  SearchInput,
  Segmented,
  Spinner,
  cx,
} from "../components/ui";
import { api, errorText } from "../lib/api";
import { useApp } from "../lib/app-context";
import { bytes, num, pct } from "../lib/format";
import { useAsync } from "../lib/hooks";
import type {
  CloseResult,
  ProcessCategory,
  ProcessInfo,
  ServiceInfo,
} from "../lib/types";

const categories: { id: ProcessCategory | "all"; label: string }[] = [
  { id: "all", label: "All" },
  { id: "userApplication", label: "User Applications" },
  { id: "backgroundApplication", label: "Background" },
  { id: "gamingApplication", label: "Gaming Apps" },
  { id: "gamingService", label: "Gaming Services" },
  { id: "security", label: "Security" },
  { id: "windowsSystem", label: "Windows System" },
  { id: "unknown", label: "Unknown" },
];

const catTone = (c: ProcessCategory) =>
  c === "gamingApplication" || c === "gamingService"
    ? "accent"
    : c === "security"
      ? "ok"
      : c === "windowsSystem"
        ? "neutral"
        : c === "unknown"
          ? "warn"
          : "neutral";

export function ProcessManager() {
  const [tab, setTab] = useState<"processes" | "services">("processes");
  return (
    <>
      <PageHeader
        title="Process Manager"
        subtitle="Inspect running processes, close the applications you don't need and exclude the ones you always want left alone."
        actions={
          <Segmented
            value={tab}
            onChange={setTab}
            options={[
              { value: "processes", label: "Processes" },
              { value: "services", label: "Services" },
            ]}
          />
        }
      />
      {tab === "processes" ? <ProcessesTab /> : <ServicesTab />}
    </>
  );
}

function ProcessesTab() {
  const toast = useToast();
  const { low } = useApp();
  const { data, loading, error, reload, setData } = useAsync(() =>
    api.processes(true),
  );
  const [cat, setCat] = useState<ProcessCategory | "all">("all");
  const [q, setQ] = useState("");
  const [hideProtected, setHideProtected] = useState(false);
  const [selected, setSelected] = useState<Set<number>>(new Set());
  const [detail, setDetail] = useState<ProcessInfo | null>(null);
  const [confirm, setConfirm] = useState(false);
  const [forceList, setForceList] = useState<CloseResult[] | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    const t = window.setInterval(
      () => {
        if (document.visibilityState !== "visible") return;
        api
          .processes()
          .then(setData)
          .catch(() => {});
      },
      low ? 10000 : 4000,
    );
    return () => window.clearInterval(t);
  }, [setData, low]);

  const procs = data ?? [];
  const counts = useMemo(() => {
    const m: Record<string, number> = { all: procs.length };
    for (const p of procs) m[p.category] = (m[p.category] ?? 0) + 1;
    return m;
  }, [procs]);
  const filtered = procs.filter(
    (p) =>
      (cat === "all" || p.category === cat) &&
      (!hideProtected || !p.protected) &&
      (!q ||
        p.name.toLowerCase().includes(q.toLowerCase()) ||
        String(p.pid) === q ||
        (p.publisher ?? "").toLowerCase().includes(q.toLowerCase())),
  );
  const chosen = procs.filter((p) => selected.has(p.pid) && !p.protected);

  const close = async (force: boolean, list: ProcessInfo[] | CloseResult[]) => {
    setBusy(true);
    try {
      const reqs = list
        .map((x) => procs.find((p) => p.pid === x.pid))
        .filter((p): p is ProcessInfo => !!p)
        .map((p) => ({ pid: p.pid, startTime: p.startTime }));
      const res = await api.closeProcesses(reqs, force);
      const closed = res.filter((r) => r.outcome === "closed").length;
      const pending = res.filter(
        (r) => r.outcome === "needsForce" || r.outcome === "stillRunning",
      );
      toast(
        closed ? "ok" : "info",
        `${closed} of ${res.length} closed`,
        pending.length ? `${pending.length} still running` : undefined,
      );
      const refused = res.filter(
        (r) => r.outcome === "refused" || r.outcome === "failed",
      );
      if (refused.length)
        toast(
          "error",
          `${refused.length} could not be closed`,
          refused.map((r) => `${r.name}: ${r.message}`).join("\n"),
        );
      setSelected(new Set());
      setForceList(!force && pending.length ? pending : null);
      await reload();
    } catch (e) {
      toast("error", "Could not close processes", errorText(e));
    } finally {
      setBusy(false);
      setConfirm(false);
    }
  };

  const setExcluded = async (p: ProcessInfo, excluded: boolean) => {
    try {
      await api.setProcessExclusion(p.name, excluded);
      toast(
        "ok",
        excluded
          ? `${p.name} excluded permanently`
          : `Exclusion removed for ${p.name}`,
      );
      const fresh = await reload();
      setDetail(fresh?.find((x) => x.pid === p.pid) ?? null);
    } catch (e) {
      toast("error", "Could not update exclusion", errorText(e));
    }
  };

  return (
    <>
      {error && (
        <div className="mb-4">
          <Banner tone="danger" title="Could not list processes">
            {error}
          </Banner>
        </div>
      )}
      <div className="mb-3 flex flex-wrap gap-1.5">
        {categories.map((c) => (
          <button
            key={c.id}
            onClick={() => setCat(c.id)}
            className={cx(
              "h-7 rounded-full border px-3 text-[12.5px] transition-colors",
              cat === c.id
                ? "border-accent bg-accent-soft font-medium text-accent"
                : "border-line-strong text-muted hover:bg-hover",
            )}
          >
            {c.label}{" "}
            <span className="tabular opacity-70">{counts[c.id] ?? 0}</span>
          </button>
        ))}
      </div>
      <div className="mb-3 flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-4">
          <SearchInput
            value={q}
            onChange={setQ}
            placeholder="Search name, PID or publisher"
          />
          <Checkbox
            checked={hideProtected}
            onChange={setHideProtected}
            label="Hide protected"
          />
        </div>
        <div className="flex items-center gap-2">
          <Button
            icon={<RefreshCw className="size-4" />}
            onClick={() => void reload()}
            loading={loading}
          >
            Refresh
          </Button>
          <Button
            variant="primary"
            icon={<XCircle className="size-4" />}
            disabled={chosen.length === 0}
            onClick={() => setConfirm(true)}
          >
            Close selected{chosen.length ? ` (${chosen.length})` : ""}
          </Button>
        </div>
      </div>

      {forceList && (
        <div className="mb-4">
          <Banner
            tone="warn"
            title={`${forceList.length} process(es) did not close`}
            action={
              <div className="flex gap-2">
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() => setForceList(null)}
                >
                  Leave running
                </Button>
                <Button
                  size="sm"
                  variant="danger"
                  onClick={() => void close(true, forceList)}
                  loading={busy}
                >
                  End them now
                </Button>
              </div>
            }
          >
            {forceList.map((f) => f.name).join(", ")} — they may be showing a
            save prompt or have no window. Ending them stops them immediately;
            unsaved data in them is lost.
          </Banner>
        </div>
      )}

      <div className="flex gap-5">
        <Card padded={false} className="min-w-0 flex-1 overflow-hidden">
          <div className="max-h-[calc(100vh-330px)] overflow-auto">
            <table className="w-full text-[13px]">
              <thead className="sticky-head sticky top-0 z-10 text-left text-[12px] text-muted">
                <tr className="border-b border-line">
                  <th className="w-10 px-4 py-2" />
                  <th className="px-2 py-2 font-medium">Name</th>
                  <th className="px-2 py-2 text-right font-medium">PID</th>
                  <th className="px-2 py-2 text-right font-medium">Memory</th>
                  <th className="px-2 py-2 text-right font-medium">CPU</th>
                  <th className="px-2 py-2 font-medium">Publisher</th>
                  <th className="px-2 py-2 font-medium">Classification</th>
                  <th className="px-4 py-2 font-medium">Status</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-line">
                {loading && !data && (
                  <tr>
                    <td colSpan={8} className="px-4 py-6 text-muted">
                      <Spinner /> Loading…
                    </td>
                  </tr>
                )}
                {filtered.map((p) => (
                  <tr
                    key={p.pid}
                    onClick={() => setDetail(p)}
                    className={cx(
                      "cursor-pointer hover:bg-hover",
                      detail?.pid === p.pid && "bg-accent-soft",
                    )}
                  >
                    <td
                      className="px-4 py-2"
                      onClick={(e) => e.stopPropagation()}
                    >
                      <Checkbox
                        checked={selected.has(p.pid)}
                        disabled={p.protected}
                        title={
                          p.protected
                            ? (p.protectionReason ?? "Protected")
                            : "Select"
                        }
                        onChange={(v) =>
                          setSelected((s) => {
                            const n = new Set(s);
                            if (v) n.add(p.pid);
                            else n.delete(p.pid);
                            return n;
                          })
                        }
                      />
                    </td>
                    <td className="max-w-[220px] px-2 py-2">
                      <div className="truncate font-medium">{p.name}</div>
                      {p.gameName && (
                        <div className="truncate text-[11.5px] text-accent">
                          {p.gameName}
                        </div>
                      )}
                    </td>
                    <td className="tabular px-2 py-2 text-right text-muted">
                      {p.pid}
                    </td>
                    <td className="tabular px-2 py-2 text-right">
                      {bytes(p.memoryBytes)}
                    </td>
                    <td className="tabular px-2 py-2 text-right">
                      {pct(p.cpuPercent, 1)}
                    </td>
                    <td className="max-w-[180px] truncate px-2 py-2 text-muted">
                      {p.publisher ?? "—"}
                    </td>
                    <td className="px-2 py-2">
                      <Badge tone={catTone(p.category)}>
                        {p.categoryLabel}
                      </Badge>
                    </td>
                    <td className="px-4 py-2">
                      {p.excluded ? (
                        <Badge tone="accent">
                          <Ban className="size-3" /> Excluded
                        </Badge>
                      ) : p.protected ? (
                        <span
                          className="inline-flex items-center gap-1 text-[12px] text-ok"
                          title={p.protectionReason ?? ""}
                        >
                          <ShieldCheck className="size-3.5" /> Protected
                        </span>
                      ) : (
                        <span className="text-[12px] text-muted">
                          {p.status}
                        </span>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <div className="border-t border-line px-4 py-2 text-[12px] text-muted">
            Showing {num(filtered.length)} of {num(procs.length)} processes
          </div>
        </Card>

        {detail && (
          <Card className="w-[340px] shrink-0 self-start">
            <div className="mb-3 flex items-start justify-between gap-2">
              <div className="min-w-0">
                <h3 className="truncate font-display text-[16px] font-semibold">
                  {detail.name}
                </h3>
                <Badge tone={catTone(detail.category)}>
                  {detail.categoryLabel}
                </Badge>
              </div>
              <button
                className="rounded-full p-1 text-muted hover:bg-hover"
                onClick={() => setDetail(null)}
                aria-label="Close details"
              >
                <X className="size-4" />
              </button>
            </div>
            {detail.protected ? (
              <Banner tone="ok" title="Protected">
                {detail.protectionReason}
              </Banner>
            ) : (
              <Banner tone="info" title="Can be closed">
                It will be asked to close normally first.
              </Banner>
            )}
            <div className="mt-3">
              <KeyValue k="PID" v={detail.pid} />
              <KeyValue k="Parent PID" v={detail.parentPid ?? "—"} />
              <KeyValue k="Memory" v={bytes(detail.memoryBytes)} />
              <KeyValue k="CPU" v={pct(detail.cpuPercent, 1)} />
              <KeyValue k="Publisher" v={detail.publisher ?? "—"} />
              <KeyValue k="Has window" v={detail.hasWindow ? "Yes" : "No"} />
              <KeyValue k="Session" v={detail.sessionId ?? "—"} />
            </div>
            <div className="mt-2 text-[12px] text-muted">Executable path</div>
            <div className="selectable mt-0.5 break-all rounded-sm bg-surface-2 px-2 py-1.5 font-mono text-[11.5px]">
              {detail.exePath ?? "Not available (insufficient rights)"}
            </div>
            <div className="mt-3 text-[12px] text-muted">
              Associated services
            </div>
            {detail.services.length ? (
              <div className="mt-1 flex flex-wrap gap-1">
                {detail.services.map((s) => (
                  <Badge key={s}>{s}</Badge>
                ))}
              </div>
            ) : (
              <div className="mt-0.5 text-[12.5px]">None</div>
            )}
            <div className="mt-4 flex flex-wrap gap-2">
              <Button
                size="sm"
                variant="primary"
                disabled={detail.protected}
                onClick={() => {
                  setSelected(new Set([detail.pid]));
                  setConfirm(true);
                }}
              >
                Close
              </Button>
              {detail.excluded ? (
                <Button
                  size="sm"
                  icon={<Eye className="size-3.5" />}
                  onClick={() => void setExcluded(detail, false)}
                >
                  Remove exclusion
                </Button>
              ) : (
                <Button
                  size="sm"
                  icon={<Shield className="size-3.5" />}
                  onClick={() => void setExcluded(detail, true)}
                >
                  Exclude permanently
                </Button>
              )}
            </div>
          </Card>
        )}
      </div>

      <ConfirmDialog
        open={confirm}
        title={`Close ${chosen.length} process${chosen.length === 1 ? "" : "es"}?`}
        confirmLabel="Close"
        busy={busy}
        onCancel={() => setConfirm(false)}
        onConfirm={() => void close(false, chosen)}
      >
        <p>
          Applications are asked to close normally so they can save your work.
          Nothing is ended forcefully at this step.
        </p>
        <ul className="max-h-48 space-y-1 overflow-y-auto rounded-md border border-line bg-surface-2 p-3 text-[12.5px]">
          {chosen.map((p) => (
            <li key={p.pid} className="flex justify-between">
              <span>
                {p.name} <span className="text-muted">(PID {p.pid})</span>
              </span>
              <span className="tabular text-muted">{bytes(p.memoryBytes)}</span>
            </li>
          ))}
        </ul>
      </ConfirmDialog>
    </>
  );
}

function ServicesTab() {
  const { data, loading, error } = useAsync(api.services);
  const [q, setQ] = useState("");
  const [cat, setCat] = useState<ServiceInfo["category"] | "all">("all");
  const list = (data ?? []).filter(
    (s) =>
      (cat === "all" || s.category === cat) &&
      (!q ||
        s.displayName.toLowerCase().includes(q.toLowerCase()) ||
        s.name.toLowerCase().includes(q.toLowerCase())),
  );
  return (
    <>
      <div className="mb-4">
        <Banner tone="info" title="Services are view-only">
          vinco never stops, disables or reconfigures Windows services —
          including gaming, anti-cheat and security services. Processes that
          host services are protected.
        </Banner>
      </div>
      {error && <Banner tone="danger">{error}</Banner>}
      <div className="mb-3 flex flex-wrap items-center gap-3">
        <SearchInput value={q} onChange={setQ} placeholder="Search services" />
        <Segmented
          value={cat}
          onChange={setCat}
          options={[
            { value: "all", label: "All" },
            { value: "gaming", label: "Gaming" },
            { value: "security", label: "Security" },
            { value: "windows", label: "Windows" },
            { value: "thirdParty", label: "Third-party" },
          ]}
        />
      </div>
      <Card padded={false}>
        <div className="max-h-[calc(100vh-330px)] overflow-auto">
          <table className="w-full text-[13px]">
            <thead className="sticky-head sticky top-0 z-10 text-left text-[12px] text-muted">
              <tr className="border-b border-line">
                <th className="px-4 py-2 font-medium">Service</th>
                <th className="px-2 py-2 font-medium">State</th>
                <th className="px-2 py-2 font-medium">Startup</th>
                <th className="px-2 py-2 text-right font-medium">PID</th>
                <th className="px-4 py-2 font-medium">Classification</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-line">
              {loading && (
                <tr>
                  <td colSpan={5} className="px-4 py-6 text-muted">
                    <Spinner /> Loading services…
                  </td>
                </tr>
              )}
              {list.map((s) => (
                <tr key={s.name} className="hover:bg-hover">
                  <td className="max-w-[380px] px-4 py-2">
                    <div className="truncate font-medium">{s.displayName}</div>
                    <div className="truncate text-[11.5px] text-muted">
                      {s.name}
                    </div>
                  </td>
                  <td className="px-2 py-2">
                    <Badge tone={s.state === "Running" ? "ok" : "neutral"}>
                      {s.state}
                    </Badge>
                  </td>
                  <td className="px-2 py-2 text-muted">{s.startType ?? "—"}</td>
                  <td className="tabular px-2 py-2 text-right text-muted">
                    {s.pid || "—"}
                  </td>
                  <td className="px-4 py-2">
                    <Badge
                      tone={
                        s.category === "gaming"
                          ? "accent"
                          : s.category === "security"
                            ? "ok"
                            : "neutral"
                      }
                      title={s.protectedReason}
                    >
                      {s.category === "thirdParty"
                        ? "Third-party"
                        : s.category[0].toUpperCase() + s.category.slice(1)}
                    </Badge>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        <div className="border-t border-line px-4 py-2 text-[12px] text-muted">
          {num(list.length)} services
        </div>
      </Card>
    </>
  );
}
