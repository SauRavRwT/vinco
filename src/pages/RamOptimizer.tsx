import { listen } from "@tauri-apps/api/event";
import { ArrowRight, Info, MemoryStick, RefreshCw, Shield, Sparkles } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { StackBar } from "../components/charts";
import { useToast } from "../components/Toast";
import { Badge, Banner, Button, Card, CardTitle, Checkbox, ConfirmDialog, EmptyState, PageHeader, Spinner } from "../components/ui";
import { api, errorText } from "../lib/api";
import { useApp } from "../lib/app-context";
import { bytes, pct, relative } from "../lib/format";
import { useAsync } from "../lib/hooks";
import type { AutoRun, OptimizationReport, Suggestion } from "../lib/types";

export function RamOptimizer() {
  const toast = useToast();
  const { navigate } = useApp();
  const { data, loading, error, reload } = useAsync(api.ramAnalysis);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [confirm, setConfirm] = useState(false);
  const [busy, setBusy] = useState(false);
  const [report, setReport] = useState<OptimizationReport | null>(null);
  const [includeWindowless, setIncludeWindowless] = useState(false);

  // An automatic pass closed applications: show the new state.
  useEffect(() => {
    const un = listen<AutoRun>("auto-optimized", (e) => {
      if (e.payload.closed.length > 0) toast("ok", "Memory freed automatically", `Closed ${e.payload.closed.join(", ")}`);
      void reload();
    });
    return () => void un.then((f) => f());
  }, [reload, toast]);

  const chosen = useMemo(() => (data?.suggestions ?? []).filter((s) => selected.has(s.key)), [data, selected]);
  const windowless = chosen.filter((s) => !s.hasWindow);
  const chosenBytes = chosen.reduce((a, s) => a + s.memoryBytes, 0);

  const toggle = (s: Suggestion, v: boolean) =>
    setSelected((prev) => {
      const n = new Set(prev);
      if (v) n.add(s.key);
      else n.delete(s.key);
      return n;
    });

  const run = async () => {
    setBusy(true);
    try {
      const graceful = chosen.filter((s) => s.hasWindow).flatMap((s) => s.targets);
      const endWindowless = includeWindowless ? chosen.filter((s) => !s.hasWindow).flatMap((s) => s.targets) : [];
      const r = await api.optimizeRam(graceful, endWindowless);
      setReport(r);
      setSelected(new Set());
      const closed = r.results.filter((x) => x.outcome === "closed").length;
      toast(closed > 0 ? "ok" : "info", `${closed} of ${r.results.length} application(s) closed`, `Available memory ${r.availableChangeBytes >= 0 ? "+" : ""}${bytes(r.availableChangeBytes)}`);
      await reload();
    } catch (e) {
      toast("error", "Optimization failed", errorText(e));
    } finally {
      setBusy(false);
      setConfirm(false);
    }
  };

  const mem = data?.memory;

  return (
    <>
      <PageHeader
        title="RAM Optimizer"
        subtitle="See what is using memory and close applications you don't need — by hand, or automatically with the Gaming, Performance or Custom profile."
        actions={
          <Button icon={<RefreshCw className="size-4" />} onClick={() => void reload()} loading={loading}>
            Analyze again
          </Button>
        }
      />

      {error && <div className="mb-4"><Banner tone="danger" title="Analysis failed">{error}</Banner></div>}

      {data && (
        <div className="mb-4">
          {data.auto.enabled ? (
            <Banner
              tone="ok"
              title="Automatic optimization is on"
              action={<Button size="sm" variant="ghost" onClick={() => navigate("profiles")}>Change</Button>}
            >
              When memory use reaches {data.auto.atPercent}% (now {pct(data.memory.percent)}), the largest open applications above {data.thresholdMb} MB are asked to close — just enough to get back under the limit. Games, launchers, anti-cheat, security software, excluded apps and the window you are using are never closed, and apps with unsaved work ask you first.
              {data.auto.lastRun && (
                <div className="mt-1.5 text-[12.5px]">
                  Last run {relative(data.auto.lastRun.at)} at {pct(data.auto.lastRun.memoryPercentBefore)}:{" "}
                  {data.auto.lastRun.closed.length > 0 ? `closed ${data.auto.lastRun.closed.join(", ")}` : "nothing closed"}
                  {data.auto.lastRun.notClosed.length > 0 && ` · still open: ${data.auto.lastRun.notClosed.join(", ")}`}
                </div>
              )}
            </Banner>
          ) : (
            <Banner tone="info" action={<Button size="sm" onClick={() => navigate("profiles")}>Optimization profiles</Button>}>
              Automatic optimization is off in the {data.profile.charAt(0).toUpperCase() + data.profile.slice(1)} profile, so nothing is closed unless you choose it below. The Gaming and Performance profiles close applications automatically when memory runs low.
            </Banner>
          )}
        </div>
      )}

      <div className="mb-5 grid grid-cols-1 gap-5 lg:grid-cols-3">
        <Card className="lg:col-span-2">
          <CardTitle icon={<MemoryStick className="size-5" />} title="Memory consumption" subtitle={data ? `Profile: ${data.profile} · suggestions above ${data.thresholdMb} MB` : undefined} />
          {mem ? (
            <>
              <div className="flex items-end gap-3">
                <div className="tabular font-display text-[34px] font-semibold leading-none">{pct(mem.percent)}</div>
                <div className="pb-1 text-[13px] text-muted">{bytes(mem.used)} used of {bytes(mem.total)}</div>
              </div>
              <div className="mt-4">
                <StackBar
                  height={10}
                  parts={[
                    { value: mem.used - chosenBytes, color: "var(--app-accent)", label: "In use" },
                    { value: chosenBytes, color: "var(--app-yellow)", label: "Selected applications" },
                    { value: mem.available, color: "var(--app-line-strong)", label: "Available" },
                  ]}
                />
                <div className="mt-2 flex gap-5 text-[12px] text-muted">
                  <span className="inline-flex items-center gap-1.5"><i className="inline-block size-2 rounded-full bg-accent" /> In use</span>
                  <span className="inline-flex items-center gap-1.5"><i className="inline-block size-2 rounded-full bg-warn" /> Selected ({bytes(chosenBytes)})</span>
                  <span className="inline-flex items-center gap-1.5"><i className="inline-block size-2 rounded-full bg-line-strong" /> Available ({bytes(mem.available)})</span>
                </div>
              </div>
            </>
          ) : (
            <div className="flex items-center gap-2 text-muted"><Spinner /> Analyzing…</div>
          )}
        </Card>
        <Card>
          <CardTitle icon={<Info className="size-5" />} title="How this works" />
          <ul className="space-y-2 text-[12.5px] text-muted">
            {(data?.notes ?? []).map((n) => (
              <li key={n} className="flex gap-2"><span className="mt-1.5 size-1 shrink-0 rounded-full bg-subtle" />{n}</li>
            ))}
          </ul>
        </Card>
      </div>

      {report && (
        <Card className="mb-5">
          <CardTitle title="Result" subtitle={report.note} action={<Button size="sm" variant="ghost" onClick={() => setReport(null)}>Dismiss</Button>} />
          <div className="grid grid-cols-1 gap-6 md:grid-cols-[1fr_auto_1fr_1.4fr]">
            <div>
              <div className="text-[12px] text-muted">Before</div>
              <div className="tabular font-display text-[22px] font-semibold">{pct(report.before.percent)}</div>
              <div className="text-[12px] text-muted">{bytes(report.before.available)} available</div>
            </div>
            <ArrowRight className="mt-5 hidden size-5 text-subtle md:block" />
            <div>
              <div className="text-[12px] text-muted">After</div>
              <div className="tabular font-display text-[22px] font-semibold">{pct(report.after.percent)}</div>
              <div className="text-[12px] text-muted">{bytes(report.after.available)} available ({report.availableChangeBytes >= 0 ? "+" : ""}{bytes(report.availableChangeBytes)})</div>
            </div>
            <div className="space-y-1.5">
              {report.results.map((r) => (
                <div key={r.pid} className="flex items-center justify-between gap-2 text-[12.5px]">
                  <span className="truncate">{r.name || `PID ${r.pid}`}</span>
                  <Badge tone={r.outcome === "closed" ? "ok" : r.outcome === "refused" || r.outcome === "failed" ? "danger" : "warn"} title={r.message}>{r.outcome === "closed" ? "Closed" : r.outcome === "stillRunning" ? "Still open" : r.outcome === "needsForce" ? "No window" : r.outcome === "refused" ? "Protected" : r.outcome === "notFound" ? "Already closed" : "Failed"}</Badge>
                </div>
              ))}
            </div>
          </div>
        </Card>
      )}

      <Card padded={false} className="mb-5">
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-line px-5 py-4">
          <div>
            <h3 className="font-display text-[15px] font-semibold">Suggested applications to close</h3>
            <p className="mt-0.5 text-[12.5px] text-muted">Only user and (in some profiles) background applications. Games, launchers, anti-cheat, security software and Windows are never suggested.</p>
          </div>
          <div className="flex items-center gap-2">
            {chosen.length > 0 && <span className="text-[12.5px] text-muted">{chosen.length} selected · {bytes(chosenBytes)}</span>}
            <Button variant="primary" icon={<Sparkles className="size-4" />} disabled={chosen.length === 0} onClick={() => { setIncludeWindowless(false); setConfirm(true); }}>
              Close selected
            </Button>
          </div>
        </div>
        {loading && !data ? (
          <div className="flex items-center gap-2 px-5 py-6 text-muted"><Spinner /> Analyzing…</div>
        ) : data && data.suggestions.length === 0 ? (
          <EmptyState icon={<Shield className="size-8" />} title="Nothing to suggest">
            No eligible application uses more than {data.thresholdMb} MB. You can change the threshold in a Custom profile.
            <div className="mt-3"><Button size="sm" onClick={() => navigate("profiles")}>Optimization profiles</Button></div>
          </EmptyState>
        ) : (
          <ul className="divide-y divide-line">
            {data?.suggestions.map((s) => (
              <li key={s.key} className="flex items-center gap-4 px-5 py-3 hover:bg-hover">
                <Checkbox checked={selected.has(s.key)} onChange={(v) => toggle(s, v)} />
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <span className="truncate font-medium">{s.name}</span>
                    <Badge>{s.categoryLabel}</Badge>
                    {!s.hasWindow && <Badge tone="warn">No window</Badge>}
                  </div>
                  <div className="mt-0.5 truncate text-[12px] text-muted">{s.publisher ?? "Unknown publisher"} · {s.processCount} process{s.processCount === 1 ? "" : "es"} · {s.reason}</div>
                </div>
                <div className="tabular w-24 text-right font-medium">{bytes(s.memoryBytes)}</div>
              </li>
            ))}
          </ul>
        )}
      </Card>

      <Card padded={false}>
        <div className="border-b border-line px-5 py-4">
          <h3 className="font-display text-[15px] font-semibold">Top memory consumers</h3>
          <p className="mt-0.5 text-[12.5px] text-muted">All processes, sorted by memory. Protected processes are marked with a shield.</p>
        </div>
        <table className="w-full text-[13px]">
          <thead className="text-left text-[12px] text-muted">
            <tr className="border-b border-line">
              <th className="px-5 py-2 font-medium">Process</th>
              <th className="px-3 py-2 font-medium">Category</th>
              <th className="px-3 py-2 text-right font-medium">Memory</th>
              <th className="px-5 py-2 font-medium">Status</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-line">
            {data?.topProcesses.map((p) => (
              <tr key={p.pid} className="hover:bg-hover">
                <td className="px-5 py-2"><div className="font-medium">{p.name}</div><div className="text-[11.5px] text-muted">PID {p.pid}{p.gameName ? ` · ${p.gameName}` : ""}</div></td>
                <td className="px-3 py-2"><Badge tone={p.category === "gamingApplication" || p.category === "gamingService" ? "accent" : "neutral"}>{p.categoryLabel}</Badge></td>
                <td className="tabular px-3 py-2 text-right">{bytes(p.memoryBytes)}</td>
                <td className="px-5 py-2">{p.protected ? <span className="inline-flex items-center gap-1 text-[12px] text-ok" title={p.protectionReason ?? ""}><Shield className="size-3.5" /> {p.protectionReason}</span> : <span className="text-[12px] text-muted">Can be closed</span>}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </Card>

      <ConfirmDialog
        open={confirm}
        title={`Close ${chosen.length} application${chosen.length === 1 ? "" : "s"}?`}
        confirmLabel="Close applications"
        busy={busy}
        onCancel={() => setConfirm(false)}
        onConfirm={run}
      >
        <p>Each application is asked to close normally, like clicking its close button, so it can save your work. If it shows a "save changes?" prompt, answer it in that application.</p>
        <ul className="max-h-44 space-y-1 overflow-y-auto rounded-md border border-line bg-surface-2 p-3 text-[12.5px]">
          {chosen.map((s) => (
            <li key={s.key} className="flex justify-between gap-3"><span className="truncate">{s.name}{!s.hasWindow && " (no window)"}</span><span className="tabular text-muted">{bytes(s.memoryBytes)}</span></li>
          ))}
        </ul>
        {windowless.length > 0 && (
          <Banner tone="warn" title={`${windowless.length} background application(s) have no window`}>
            They cannot be asked to close. Ending them stops them immediately and any unsaved data in them is lost. They are skipped unless you tick the box below.
            <div className="mt-2"><Checkbox checked={includeWindowless} onChange={setIncludeWindowless} label="Also end the background applications without a window" /></div>
          </Banner>
        )}
      </ConfirmDialog>
    </>
  );
}
