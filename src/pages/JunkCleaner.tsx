import { listen } from "@tauri-apps/api/event";
import { ChevronRight, FolderX, Lock, Search, ShieldCheck, Sparkles, Square, Trash2 } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { StackBar } from "../components/charts";
import { useToast } from "../components/Toast";
import { Badge, Banner, Button, Card, Checkbox, Collapse, ConfirmDialog, EmptyState, Modal, PageHeader, ProgressBar, SafetyBadge, SearchInput, Segmented, SelectionBar, Spinner, Stat, cx } from "../components/ui";
import { api, errorText } from "../lib/api";
import { useApp } from "../lib/app-context";
import { bytes, dateTime, num, plural, unixDate } from "../lib/format";
import type { Candidate, CandidateRef, CleanProgress, CleanupReport, GroupSummary, Safety, ScanProgress, ScanSummary } from "../lib/types";

/** Groups that hold empty folders: temporary/AppData ones and those in the user folder. */
const FOLDER_GROUPS = ["empty_folders", "empty_folders_user"];
const isFolderGroup = (key: string) => FOLDER_GROUPS.includes(key);
type Sel = Map<number, CandidateRef>;
const PAGE = 100;

/** Whether a cleanup moved any files; empty folders never go to the Recycle Bin. */
const filesRecycled = (r: CleanupReport) => r.recycled && r.deletedCount > r.foldersRemoved;

function cleanedText(r: CleanupReport) {
  const parts = [];
  if (r.deletedCount > r.foldersRemoved || !r.deletedCount) parts.push(`${bytes(r.deletedBytes)} freed`);
  if (filesRecycled(r)) parts.push("moved to Recycle Bin");
  if (r.foldersRemoved) parts.push(`${plural(r.foldersRemoved, "empty folder", "empty folders")} removed`);
  return parts.join(" · ");
}

export function JunkCleaner() {
  const toast = useToast();
  const { settings } = useApp();
  const [summary, setSummary] = useState<ScanSummary | null>(null);
  const [loaded, setLoaded] = useState(false);
  const [scanning, setScanning] = useState(false);
  const [scanProg, setScanProg] = useState<ScanProgress | null>(null);
  const [cleaning, setCleaning] = useState(false);
  const [cleanProg, setCleanProg] = useState<CleanProgress | null>(null);
  const [sel, setSel] = useState<Sel>(new Map());
  const [expanded, setExpanded] = useState<string | null>(null);
  const [confirm, setConfirm] = useState(false);
  const [report, setReport] = useState<CleanupReport | null>(null);

  useEffect(() => {
    api.scanSummary().then((s) => { setSummary(s); setLoaded(true); }).catch(() => setLoaded(true));
    const un1 = listen<ScanProgress>("scan-progress", (e) => setScanProg(e.payload));
    const un2 = listen<CleanProgress>("clean-progress", (e) => setCleanProg(e.payload));
    return () => {
      void un1.then((f) => f());
      void un2.then((f) => f());
    };
  }, []);

  const addRefs = useCallback((refs: CandidateRef[]) => setSel((s) => { const n = new Map(s); refs.forEach((r) => n.set(r.id, r)); return n; }), []);
  const removeWhere = useCallback((fn: (r: CandidateRef) => boolean) => setSel((s) => new Map([...s].filter(([, r]) => !fn(r)))), []);

  const scan = async () => {
    setScanning(true);
    setScanProg(null);
    setSel(new Map());
    setExpanded(null);
    setReport(null);
    try {
      const s = await api.startScan();
      setSummary(s);
      const prof = await api.profiles();
      const active = prof.profiles.find((p) => p.kind === prof.active);
      if (active?.config.preselectSafeFiles) {
        addRefs(await api.candidateIds("green"));
        toast("info", "Safe files pre-selected", `${active.name} profile pre-selects GREEN items. Review before cleaning.`);
      }
      if (s.cancelled) toast("info", "Scan cancelled", "Partial results are shown.");
    } catch (e) {
      toast("error", "Scan failed", errorText(e));
    } finally {
      setScanning(false);
    }
  };

  const selected = [...sel.values()];
  const selFolders = selected.filter((r) => isFolderGroup(r.locationKey)).length;
  const onlyFolders = selFolders > 0 && selFolders === selected.length;
  const selBytes = selected.reduce((a, r) => a + r.size, 0);
  const selYellow = selected.filter((r) => r.safety === "yellow").length;
  const adminGroups = new Set((summary?.groups ?? []).filter((g) => g.requiresAdmin && !summary?.elevated).map((g) => g.key));
  const selNeedsAdmin = selected.filter((r) => adminGroups.has(r.locationKey)).length;

  const selectedPerGroup = useMemo(() => {
    const n = new Map<string, number>();
    for (const r of sel.values()) n.set(r.locationKey, (n.get(r.locationKey) ?? 0) + 1);
    return n;
  }, [sel]);
  const folderCount = (summary?.groups ?? []).filter((g) => isFolderGroup(g.key)).reduce((a, g) => a + g.green + g.yellow, 0);

  /** One-click cleanup: replaces the selection and goes straight to the confirmation. */
  const review = async (load: () => Promise<CandidateRef[]>) => {
    try {
      const refs = await load();
      if (!refs.length) return;
      setSel(new Map(refs.map((r) => [r.id, r])));
      setConfirm(true);
    } catch (e) {
      toast("error", "Could not load the items", errorText(e));
    }
  };

  const clean = async () => {
    if (!summary) return;
    setCleaning(true);
    setCleanProg(null);
    try {
      const r = await api.cleanJunk(summary.scanId, selected.map((x) => x.id), selYellow > 0);
      setReport(r);
      setSel(new Map());
      toast(r.deletedCount ? "ok" : "info", `${num(r.deletedCount)} item(s) cleaned`, cleanedText(r));
      setSummary(await api.scanSummary());
    } catch (e) {
      toast("error", "Cleanup failed", errorText(e));
    } finally {
      setCleaning(false);
      setConfirm(false);
    }
  };

  const t = summary?.totals;

  return (
    <>
      <PageHeader
        title="Junk Cleaner"
        subtitle="Finds temporary files and empty folders that Windows and apps leave behind. Game folders, saves, your own files and anything in use are never touched."
        actions={
          scanning || cleaning ? (
            <Button icon={<Square className="size-4" />} onClick={() => void api.cancel()}>
              Cancel {scanning ? "scan" : "cleanup"}
            </Button>
          ) : (
            <Button variant="primary" icon={<Search className="size-4" />} onClick={() => void scan()}>
              {summary ? "Scan again" : "Scan only"}
            </Button>
          )
        }
      />

      {(scanning || cleaning) && (
        <Card className="mb-5">
          <div className="mb-2 flex items-center justify-between text-[13px]">
            <span className="font-medium">{scanning ? `Scanning ${scanProg?.location ?? "…"}` : `Cleaning ${cleanProg?.current ?? "…"}`}</span>
            <span className="tabular text-muted">
              {scanning ? `${num(scanProg?.found ?? 0)} items found` : `${num(cleanProg?.processed ?? 0)} / ${num(cleanProg?.total ?? 0)} · ${bytes(cleanProg?.bytes ?? 0)} freed`}
            </span>
          </div>
          <ProgressBar
            value={scanning ? ((scanProg?.index ?? 0) / Math.max(1, scanProg?.total ?? 1)) * 100 : ((cleanProg?.processed ?? 0) / Math.max(1, cleanProg?.total ?? 1)) * 100}
            indeterminate={scanning ? !scanProg : !cleanProg}
          />
          <p className="mt-2 text-[12px] text-muted">{scanning ? "Scanning only — nothing is changed." : "Each item is re-checked against protected games and folders right before it is removed."}</p>
        </Card>
      )}

      {!loaded ? (
        <div className="flex items-center gap-2 text-muted"><Spinner /> Loading…</div>
      ) : !summary ? (
        <Card>
          <EmptyState icon={<Trash2 className="size-9" />} title="No scan yet" action={<Button variant="primary" onClick={() => void scan()} loading={scanning}>Scan for junk files</Button>}>
            Scanning only reads your disk. You review every result and choose what to clean.
          </EmptyState>
        </Card>
      ) : (
        <>
          <div className="mb-5 grid grid-cols-2 gap-5 xl:grid-cols-4">
            <Stat label="Safe to clean" value={bytes(t!.greenBytes)} sub={`${num(t!.green)} GREEN items`} tone="ok" />
            <Stat label="Optional" value={bytes(t!.yellowBytes)} sub={`${num(t!.yellow)} YELLOW items need approval`} tone="warn" />
            <Stat label="Protected" value={num(t!.red)} sub="RED items are never deleted" tone="danger" />
            <Stat label="Scan" value={`${(summary.durationMs / 1000).toFixed(1)} s`} sub={`${dateTime(summary.finishedAt)} · ${num(t!.count)} items`} />
          </div>

          {summary.errors.length > 0 && (
            <div className="mb-4"><Banner tone="info" title="Some locations were skipped">{summary.errors.join(" · ")}</Banner></div>
          )}
          {summary.truncated && <div className="mb-4"><Banner tone="warn">The scan stopped at 150,000 items. Clean these first, then scan again.</Banner></div>}
          {!summary.browserCachesIncluded && <div className="mb-4"><Banner tone="info">Browser caches are not scanned. You can include them in Settings → Cleanup.</Banner></div>}

          <div className="mb-3 flex flex-wrap items-center justify-between gap-3">
            <div className="flex flex-wrap gap-2">
              <Button variant="primary" icon={<Sparkles className="size-4" />} disabled={scanning || cleaning || !t!.green} onClick={() => void review(() => api.candidateIds("green"))}>
                Clean safe items
              </Button>
              {folderCount > 0 && (
                <Button
                  icon={<FolderX className="size-4" />}
                  disabled={scanning || cleaning}
                  onClick={() => void review(async () => (await Promise.all(FOLDER_GROUPS.map((k) => api.candidateIds(undefined, k)))).flat())}
                >
                  Remove {plural(folderCount, "empty folder")}
                </Button>
              )}
              <Button variant="ghost" icon={<ShieldCheck className="size-4" />} onClick={async () => addRefs(await api.candidateIds("green"))}>Select all safe items</Button>
              <Button variant="ghost" onClick={() => setSel(new Map())} disabled={sel.size === 0}>Clear selection</Button>
            </div>
            <StackBar
              parts={[
                { value: t!.greenBytes, color: "var(--app-green)", label: "Safe" },
                { value: t!.yellowBytes, color: "var(--app-yellow)", label: "Optional" },
              ]}
            />
          </div>

          <Card padded={false} className="mb-24">
            {summary.groups.length === 0 ? (
              <EmptyState icon={<Sparkles className="size-8" />} title="Your PC is clean">No junk files or empty folders were found in the scanned locations.</EmptyState>
            ) : (
              <ul className="divide-y divide-line">
                {summary.groups.map((g) => (
                  <GroupRow
                    key={g.key}
                    g={g}
                    elevated={summary.elevated}
                    sel={sel}
                    selectedHere={selectedPerGroup.get(g.key) ?? 0}
                    version={summary}
                    expanded={expanded === g.key}
                    onToggleExpand={() => setExpanded((x) => (x === g.key ? null : g.key))}
                    onSelectGroup={async (on) => (on ? addRefs(await api.candidateIds(undefined, g.key)) : removeWhere((r) => r.locationKey === g.key))}
                    onItem={(c, on) => (on ? addRefs([{ id: c.id, size: c.size, safety: c.safety, locationKey: c.locationKey }]) : removeWhere((r) => r.id === c.id))}
                  />
                ))}
              </ul>
            )}
          </Card>
        </>
      )}

      <SelectionBar
        open={sel.size > 0}
        actions={
          <>
            <Button variant="ghost" onClick={() => setSel(new Map())}>Clear</Button>
            <Button variant="primary" icon={<Trash2 className="size-4" />} disabled={cleaning || scanning} onClick={() => setConfirm(true)}>Clean selected</Button>
          </>
        }
      >
        <span className="font-semibold">{num(sel.size)} selected</span>
        {!onlyFolders && <span className="tabular">{bytes(selBytes)}</span>}
        {selYellow > 0 && <Badge tone="warn">{num(selYellow)} optional</Badge>}
        {selNeedsAdmin > 0 && <Badge tone="danger"><Lock className="size-3" />{num(selNeedsAdmin)} need administrator</Badge>}
      </SelectionBar>

      <ConfirmDialog
        open={confirm}
        title={`Clean ${num(sel.size)} item${sel.size === 1 ? "" : "s"}?`}
        confirmLabel={onlyFolders ? "Remove folders" : settings?.useRecycleBin ? "Move to Recycle Bin" : "Delete permanently"}
        danger={!settings?.useRecycleBin && !onlyFolders}
        busy={cleaning}
        acknowledge={selYellow > 0 ? `I approve cleaning ${num(selYellow)} optional (YELLOW) item(s)` : undefined}
        onCancel={() => setConfirm(false)}
        onConfirm={() => void clean()}
      >
        {!onlyFolders && (
          <p>
            About <span className="font-semibold">{bytes(selBytes)}</span> will be freed.{" "}
            {settings?.useRecycleBin ? "Files are moved to the Recycle Bin, so you can restore them." : "Files are deleted permanently (Recycle Bin is turned off in Settings)."}
          </p>
        )}
        {selFolders > 0 && (
          <p>
            {onlyFolders ? "The selected folders have" : `${plural(selFolders, "empty folder has", "empty folders have")}`} no files inside. They are removed directly, not moved to the Recycle Bin; a program that still needs one normally creates it again.
          </p>
        )}
        <p className="text-muted">Right before removal, every item is checked again: anything protected, changed since the scan or in use is skipped automatically.</p>
        {selNeedsAdmin > 0 && <Banner tone="warn">{num(selNeedsAdmin)} item(s) are in Windows locations that need administrator rights and will be skipped. Use "Restart as administrator" in the sidebar to include them.</Banner>}
        {selected.some((r) => r.locationKey === "recycle_bin") && <Banner tone="warn">Emptying the Recycle Bin cannot be undone.</Banner>}
      </ConfirmDialog>

      <Modal
        open={!!report}
        onClose={() => setReport(null)}
        title="Cleanup report"
        width="max-w-2xl"
        footer={<Button variant="primary" onClick={() => setReport(null)}>Done</Button>}
      >
        {report && (
          <div className="space-y-4">
            <div className="grid grid-cols-3 gap-3">
              <Stat label="Removed" value={num(report.deletedCount)} sub={bytes(report.deletedBytes)} tone="ok" />
              <Stat label="Skipped" value={num(report.skippedCount)} sub="kept safely" />
              <Stat label="Failed" value={num(report.failedCount)} sub={report.cancelled ? "cancelled" : "errors"} tone={report.failedCount ? "danger" : undefined} />
            </div>
            {filesRecycled(report) && <Banner tone="ok">Removed files are in the Recycle Bin and can be restored.</Banner>}
            {report.foldersRemoved > 0 && <Banner tone="info">{plural(report.foldersRemoved, "empty folder was", "empty folders were")} removed.</Banner>}
            {report.specialResults.map((s) => <Banner key={s} tone="info">{s}</Banner>)}
            {report.skipped.length > 0 && (
              <div>
                <div className="mb-1 text-[12px] font-medium text-muted">Skipped or failed items</div>
                <ul className="max-h-64 divide-y divide-line overflow-y-auto rounded-md border border-line text-[12px]">
                  {report.skipped.map((s, i) => (
                    <li key={i} className="px-3 py-1.5"><div className="selectable truncate font-mono text-[11.5px]">{s.displayPath}</div><div className="text-muted">{s.reason}</div></li>
                  ))}
                </ul>
              </div>
            )}
          </div>
        )}
      </Modal>
    </>
  );
}

function GroupRow({
  g,
  elevated,
  sel,
  selectedHere,
  version,
  expanded,
  onToggleExpand,
  onSelectGroup,
  onItem,
}: {
  g: GroupSummary;
  elevated: boolean;
  sel: Sel;
  selectedHere: number;
  version: ScanSummary;
  expanded: boolean;
  onToggleExpand: () => void;
  onSelectGroup: (on: boolean) => void;
  onItem: (c: Candidate, on: boolean) => void;
}) {
  const selectable = g.green + g.yellow;
  const needsAdmin = g.requiresAdmin && !elevated;
  return (
    <li>
      <div className="flex items-center gap-3 px-5 py-3 hover:bg-hover">
        <Checkbox checked={selectable > 0 && selectedHere >= selectable} indeterminate={selectedHere > 0 && selectedHere < selectable} disabled={selectable === 0} onChange={onSelectGroup} />
        <button className="flex min-w-0 flex-1 items-center gap-2 text-left" onClick={onToggleExpand} aria-expanded={expanded}>
          <ChevronRight className={cx("size-4 shrink-0 text-muted transition-transform", expanded && "rotate-90")} />
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <span className="font-medium">{g.label}</span>
              {g.categoryLabel !== g.label && <Badge>{g.categoryLabel}</Badge>}
              {needsAdmin && <Badge tone="danger"><Lock className="size-3" /> Needs administrator</Badge>}
              {!g.accessible && <Badge tone="warn">No access</Badge>}
            </div>
            <div className="mt-0.5 truncate text-[12px] text-muted">{g.note ?? g.rootDisplay}</div>
          </div>
        </button>
        <div className="flex shrink-0 items-center gap-1.5 text-[12px]">
          {g.green > 0 && <Badge tone="ok">{num(g.green)}</Badge>}
          {g.yellow > 0 && <Badge tone="warn">{num(g.yellow)}</Badge>}
          {g.red > 0 && <Badge tone="danger">{num(g.red)}</Badge>}
        </div>
        <div className="tabular w-24 shrink-0 text-right font-medium">{isFolderGroup(g.key) ? "—" : bytes(g.bytes)}</div>
      </div>
      <Collapse open={expanded}><GroupItems groupKey={g.key} version={version} sel={sel} onItem={onItem} /></Collapse>
    </li>
  );
}

function GroupItems({ groupKey, version, sel, onItem }: { groupKey: string; version: ScanSummary; sel: Sel; onItem: (c: Candidate, on: boolean) => void }) {
  const [items, setItems] = useState<Candidate[]>([]);
  const [total, setTotal] = useState(0);
  const [offset, setOffset] = useState(0);
  const [search, setSearch] = useState("");
  const [safety, setSafety] = useState<Safety | "all">("all");
  const [loading, setLoading] = useState(true);

  // A new summary arrives after every scan and cleanup; the list then starts over.
  useEffect(() => setOffset(0), [version]);

  useEffect(() => {
    setLoading(true);
    const h = window.setTimeout(() => {
      api
        .scanItems({ locationKey: groupKey, safety: safety === "all" ? undefined : safety, search: search || undefined, offset, limit: PAGE })
        .then((p) => { setItems(p.items); setTotal(p.total); })
        .finally(() => setLoading(false));
    }, 150);
    return () => window.clearTimeout(h);
  }, [groupKey, version, offset, search, safety]);

  return (
    <div className="border-t border-line bg-surface-2 px-5 py-3">
      <div className="mb-2 flex flex-wrap items-center gap-3">
        <SearchInput value={search} onChange={(v) => { setOffset(0); setSearch(v); }} placeholder="Filter by name" />
        <Segmented value={safety} onChange={(v) => { setOffset(0); setSafety(v); }} options={[{ value: "all", label: "All" }, { value: "green", label: "Green" }, { value: "yellow", label: "Yellow" }, { value: "red", label: "Red" }]} />
        <span className="text-[12px] text-muted">{loading ? "Loading…" : `${num(total)} items`}</span>
      </div>
      <div className="overflow-x-auto rounded-md border border-line bg-surface">
        <table className="w-full text-[12.5px]">
          <thead className="text-left text-[11.5px] text-muted">
            <tr className="border-b border-line">
              <th className="w-9 px-3 py-1.5" />
              <th className="px-2 py-1.5 font-medium">Name</th>
              <th className="px-2 py-1.5 text-right font-medium">Size</th>
              <th className="px-2 py-1.5 font-medium">Modified</th>
              <th className="px-2 py-1.5 font-medium">Safety</th>
              <th className="px-3 py-1.5 font-medium">Reason</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-line">
            {items.map((c) => {
              const locked = c.safety === "red" || c.kind === "protectedFolder";
              return (
                <tr key={c.id} className="hover:bg-hover">
                  <td className="px-3 py-1.5"><Checkbox checked={sel.has(c.id)} disabled={locked} onChange={(v) => onItem(c, v)} title={locked ? "Protected — never deleted" : undefined} /></td>
                  <td className="max-w-[290px] px-2 py-1.5 2xl:max-w-[420px]">
                    <div className="truncate font-medium">{c.fileName}{c.excluded && <Badge tone="accent" className="ml-1.5">Excluded</Badge>}</div>
                    <div className="selectable truncate font-mono text-[11px] text-muted" title={c.displayPath}>{c.displayPath}</div>
                  </td>
                  <td className="tabular px-2 py-1.5 text-right">{c.kind === "protectedFolder" || c.kind === "emptyFolder" ? "—" : bytes(c.size)}</td>
                  <td className="whitespace-nowrap px-2 py-1.5 text-muted">{unixDate(c.modified)}</td>
                  <td className="whitespace-nowrap px-2 py-1.5"><SafetyBadge safety={c.safety} /></td>
                  <td className="max-w-[260px] truncate px-3 2xl:max-w-[420px] py-1.5 text-muted" title={c.reason}>{c.reason}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
      {total > PAGE && (
        <div className="mt-2 flex items-center justify-end gap-2 text-[12px]">
          <span className="text-muted">{num(offset + 1)}–{num(Math.min(offset + PAGE, total))} of {num(total)}</span>
          <Button size="sm" disabled={offset === 0} onClick={() => setOffset(Math.max(0, offset - PAGE))}>Previous</Button>
          <Button size="sm" disabled={offset + PAGE >= total} onClick={() => setOffset(offset + PAGE)}>Next</Button>
        </div>
      )}
    </div>
  );
}
