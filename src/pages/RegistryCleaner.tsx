import { ArchiveRestore, ChevronRight, DatabaseZap, Lock, Search, ShieldAlert, ShieldCheck, Trash2 } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { useToast } from "../components/Toast";
import {
  Badge,
  Banner,
  Button,
  Card,
  Checkbox,
  Collapse,
  ConfirmDialog,
  EmptyState,
  Modal,
  PageHeader,
  SafetyBadge,
  SelectionBar,
  Spinner,
  Stat,
  cx,
} from "../components/ui";
import { api, errorText } from "../lib/api";
import { useApp } from "../lib/app-context";
import { dateTime, num, plural } from "../lib/format";
import { useAsync } from "../lib/hooks";
import type { RegBackup, RegCleanReport, RegFinding, RegGroup, RegScan } from "../lib/types";

const selectable = (f: RegFinding) => f.safety !== "red" && !f.requiresAdmin;

export function RegistryCleaner() {
  const toast = useToast();
  const { info } = useApp();
  const [scan, setScan] = useState<RegScan | null>(null);
  const [loaded, setLoaded] = useState(false);
  const [busy, setBusy] = useState<"scan" | "clean" | "restore" | null>(null);
  const [sel, setSel] = useState<Set<number>>(new Set());
  const [open, setOpen] = useState<Set<string>>(new Set());
  const [confirm, setConfirm] = useState(false);
  const [report, setReport] = useState<RegCleanReport | null>(null);
  const [restoring, setRestoring] = useState<RegBackup | null>(null);
  const backups = useAsync(api.registryBackups);

  const show = (s: RegScan | null) => {
    setScan(s);
    setSel(new Set());
    // Anything potentially harmful should be seen without another click.
    setOpen(new Set(s?.harmful ? ["harmful"] : []));
  };

  useEffect(() => {
    api
      .registryScan()
      .then(show)
      .catch(() => {})
      .finally(() => setLoaded(true));
  }, []);

  const runScan = async () => {
    setBusy("scan");
    try {
      show(await api.scanRegistry());
    } catch (e) {
      toast("error", "Scan failed", errorText(e));
    } finally {
      setBusy(null);
    }
  };

  const all = useMemo(() => scan?.groups.flatMap((g) => g.findings) ?? [], [scan]);
  const chosen = all.filter((f) => sel.has(f.id));
  const optional = chosen.filter((f) => f.safety === "yellow").length;
  const harmfulChosen = chosen.filter((f) => f.category === "harmful").length;
  const needAdmin = all.filter((f) => f.requiresAdmin).length;
  const safeIds = all.filter((f) => f.safety === "green" && selectable(f)).map((f) => f.id);

  const select = (ids: number[], on: boolean) =>
    setSel((old) => {
      const next = new Set(old);
      for (const id of ids) {
        if (on) next.add(id);
        else next.delete(id);
      }
      return next;
    });

  const toggleGroup = (category: string) =>
    setOpen((old) => {
      const next = new Set(old);
      if (!next.delete(category)) next.add(category);
      return next;
    });

  const clean = async () => {
    if (!scan) return;
    setBusy("clean");
    try {
      const r = await api.cleanRegistry(scan.scanId, [...sel], optional > 0);
      setReport(r);
      setScan(await api.registryScan());
      setSel(new Set());
      void backups.reload();
    } catch (e) {
      toast("error", "The registry was not cleaned", errorText(e));
    } finally {
      setBusy(null);
      setConfirm(false);
    }
  };

  const restore = async (b: RegBackup) => {
    setBusy("restore");
    try {
      const r = await api.restoreRegistryBackup(b.id);
      if (r.failed.length) {
        toast("error", `${plural(r.failed.length, "entry", "entries")} could not be restored`, r.failed[0].reason);
      } else {
        toast("ok", `${plural(r.restored, "entry", "entries")} restored`, r.kept ? `${num(r.kept)} already existed and stayed as they are.` : undefined);
      }
      show(null);
      void backups.reload();
    } catch (e) {
      toast("error", "Could not restore the backup", errorText(e));
    } finally {
      setBusy(null);
      setRestoring(null);
    }
  };

  return (
    <>
      <PageHeader
        title="Registry Cleaner"
        subtitle="Finds empty, unused and potentially harmful registry entries. You choose what goes, and a backup is saved first."
        actions={
          scan && (
            <Button variant="primary" icon={<Search className="size-4" />} loading={busy === "scan"} onClick={() => void runScan()}>
              Scan again
            </Button>
          )
        }
      />

      {!loaded ? (
        <Spinner />
      ) : !scan ? (
        <Card className="mb-5">
          <EmptyState
            icon={<DatabaseZap className="size-9" />}
            title="Check the registry"
            action={
              <Button variant="primary" onClick={() => void runScan()} loading={busy === "scan"}>
                Scan registry
              </Button>
            }
          >
            Scanning only reads. Cleaning removes clutter left by uninstalled programs; it will not make Windows noticeably faster.
          </EmptyState>
        </Card>
      ) : (
        <>
          <div className="mb-5 grid grid-cols-2 gap-4 xl:grid-cols-4">
            <Stat label="Safe to remove" value={num(scan.safe)} sub="GREEN entries" tone="ok" />
            <Stat label="Optional" value={num(scan.optional)} sub="YELLOW entries need your approval" tone="warn" />
            <Stat
              label="Potentially harmful"
              value={num(scan.harmful)}
              sub={scan.harmful ? "Review these first" : "No known hijacks found"}
              tone={scan.harmful ? "danger" : undefined}
            />
            <Stat label="Left alone" value={num(scan.protectedSkipped)} sub="Games, launchers, security, drivers" />
          </div>

          {scan.harmful > 0 && (
            <div className="mb-4">
              <Banner tone="danger" title={`${plural(scan.harmful, "setting")} may be the work of malware`}>
                Removing a setting does not remove the program behind it. Run a full scan with Windows Security as well.
              </Banner>
            </div>
          )}
          {needAdmin > 0 && (
            <div className="mb-4">
              <Banner tone="info">
                {plural(needAdmin, "entry needs", "entries need")} administrator rights to remove. Use "Restart as administrator" in the sidebar to include{" "}
                {needAdmin === 1 ? "it" : "them"}.
              </Banner>
            </div>
          )}

          {scan.total === 0 ? (
            <Card className="mb-5">
              <EmptyState icon={<ShieldCheck className="size-9 text-ok" />} title="Nothing to clean">
                No empty, unused or potentially harmful entries were found.
              </EmptyState>
            </Card>
          ) : (
            <>
              <div className="mb-3 flex items-center gap-2">
                <Button icon={<ShieldCheck className="size-4" />} disabled={!safeIds.length} onClick={() => select(safeIds, true)}>
                  Select all safe entries
                </Button>
                <Button variant="ghost" disabled={!sel.size} onClick={() => setSel(new Set())}>
                  Clear selection
                </Button>
                <span className="ml-auto text-[12px] text-muted">Scanned {dateTime(scan.finishedAt)}</span>
              </div>
              <Card padded={false} className="mb-5">
                <ul className="divide-y divide-line">
                  {scan.groups.map((g) => (
                    <Group key={g.category} g={g} sel={sel} onSelect={select} expanded={open.has(g.category)} onToggle={() => toggleGroup(g.category)} />
                  ))}
                </ul>
              </Card>
            </>
          )}
        </>
      )}

      {!!backups.data?.length && (
        <Card padded={false}>
          <div className="border-b border-line px-5 py-4">
            <h3 className="font-display text-[15px] font-semibold">Backups</h3>
            <p className="mt-0.5 text-[12.5px] text-muted">
              Saved in <span className="selectable font-mono text-[11.5px]">{info?.registryBackupDir}</span>, also as .reg files that Windows can open.
            </p>
          </div>
          <ul className="divide-y divide-line">
            {backups.data.map((b) => (
              <li key={b.id} className="flex items-center gap-4 px-5 py-3">
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2 text-[13px] font-medium">
                    {dateTime(b.createdAt)} {b.restoredAt && <Badge tone="ok">Restored</Badge>}
                  </div>
                  <div className="truncate text-[12px] text-muted" title={b.titles.slice(0, 30).join("\n")}>
                    {plural(b.count, "entry", "entries")}: {b.titles.slice(0, 4).join(", ")}
                    {b.count > 4 && " …"}
                  </div>
                </div>
                <Button size="sm" icon={<ArchiveRestore className="size-3.5" />} disabled={busy !== null} onClick={() => setRestoring(b)}>
                  Restore
                </Button>
              </li>
            ))}
          </ul>
        </Card>
      )}
      {/* Room to scroll the last row out from under the selection bar. */}
      {sel.size > 0 && <div className="h-16" />}

      <SelectionBar
        open={sel.size > 0}
        actions={
          <>
            <Button variant="ghost" onClick={() => setSel(new Set())}>
              Clear
            </Button>
            <Button variant="primary" icon={<Trash2 className="size-4" />} disabled={busy !== null} onClick={() => setConfirm(true)}>
              Remove selected
            </Button>
          </>
        }
      >
        <span className="font-semibold">{num(sel.size)} selected</span>
        {optional > 0 && <Badge tone="warn">{num(optional)} optional</Badge>}
      </SelectionBar>

      <ConfirmDialog
        open={confirm}
        title={`Remove ${plural(chosen.length, "registry entry", "registry entries")}?`}
        confirmLabel="Back up and remove"
        busy={busy === "clean"}
        acknowledge={optional > 0 ? `I reviewed the ${plural(optional, "optional (YELLOW) entry", "optional (YELLOW) entries")}` : undefined}
        onCancel={() => setConfirm(false)}
        onConfirm={() => void clean()}
      >
        <p>A backup is saved first, so you can restore these entries from this page at any time. Each entry is checked again right before it is removed.</p>
        <ul className="max-h-52 space-y-1 overflow-y-auto rounded-md border border-line bg-surface-2 p-3 text-[12.5px]">
          {chosen.map((f) => (
            <li key={f.id} className="truncate" title={`${f.location}\n${f.reason}`}>
              {f.title} <span className="text-muted">· {f.valueName || f.location}</span>
            </li>
          ))}
        </ul>
        {harmfulChosen > 0 && (
          <Banner tone="warn">If your school or workplace manages this PC, ask them before removing settings marked as potentially harmful.</Banner>
        )}
      </ConfirmDialog>

      <ConfirmDialog
        open={!!restoring}
        title="Restore this backup?"
        confirmLabel="Restore"
        busy={busy === "restore"}
        onCancel={() => setRestoring(null)}
        onConfirm={() => restoring && void restore(restoring)}
      >
        <p>
          {plural(restoring?.count ?? 0, "entry", "entries")} from {dateTime(restoring?.createdAt)} will be put back. Entries that exist again stay as they are.
        </p>
      </ConfirmDialog>

      <Modal
        open={!!report}
        onClose={() => setReport(null)}
        title={report?.removed ? `${plural(report.removed, "entry", "entries")} removed` : "Nothing was removed"}
        footer={
          <Button variant="primary" onClick={() => setReport(null)}>
            Done
          </Button>
        }
      >
        {report && (
          <div className="space-y-3">
            {report.backupId && <Banner tone="ok">A backup was saved. You can restore it from this page.</Banner>}
            {report.skipped.length > 0 && (
              <div>
                <div className="mb-1 text-[12px] font-medium text-muted">Kept ({num(report.skipped.length)})</div>
                <ul className="max-h-60 divide-y divide-line overflow-y-auto rounded-md border border-line text-[12px]">
                  {report.skipped.map((s, i) => (
                    <li key={i} className="px-3 py-1.5">
                      <div className="selectable break-all font-mono text-[11.5px]">{s.location}</div>
                      <div className="text-muted">{s.reason}</div>
                    </li>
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

function Group({
  g,
  sel,
  onSelect,
  expanded,
  onToggle,
}: {
  g: RegGroup;
  sel: Set<number>;
  onSelect: (ids: number[], on: boolean) => void;
  expanded: boolean;
  onToggle: () => void;
}) {
  const ids = g.findings.filter(selectable).map((f) => f.id);
  const on = ids.filter((id) => sel.has(id)).length;
  const harmful = g.category === "harmful";
  return (
    <li>
      <div className="flex items-center gap-3 px-5 py-3.5 hover:bg-hover">
        <Checkbox
          checked={ids.length > 0 && on === ids.length}
          indeterminate={on > 0 && on < ids.length}
          disabled={!ids.length}
          onChange={(v) => onSelect(ids, v)}
          title={`Select all: ${g.label}`}
        />
        <button className="flex min-w-0 flex-1 items-center gap-2.5 text-left" onClick={onToggle} aria-expanded={expanded}>
          <ChevronRight className={cx("size-4 shrink-0 text-muted transition-transform", expanded && "rotate-90")} />
          <div className="min-w-0">
            <div className="flex items-center gap-2 font-medium">
              {harmful && <ShieldAlert className="size-4 text-danger" />}
              {g.label}
            </div>
            <div className="mt-0.5 text-[12px] text-muted">{g.description}</div>
          </div>
        </button>
        <Badge tone={harmful ? "danger" : "neutral"}>{num(g.findings.length)}</Badge>
      </div>
      <Collapse open={expanded}>
        <ul className="divide-y divide-line border-t border-line bg-surface-2">
          {g.findings.map((f) => (
            <li key={f.id} className="flex items-start gap-3 py-2.5 pl-12 pr-5">
              <div className="pt-0.5">
                <Checkbox
                  checked={sel.has(f.id)}
                  disabled={!selectable(f)}
                  title={f.safety === "red" ? "Shown for information only" : f.requiresAdmin ? "Needs administrator" : `Select ${f.title}`}
                  onChange={(v) => onSelect([f.id], v)}
                />
              </div>
              <div className="min-w-0 flex-1">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-[13px] font-medium">{f.title}</span>
                  {f.requiresAdmin && (
                    <Badge>
                      <Lock className="size-3" /> Needs administrator
                    </Badge>
                  )}
                </div>
                <div className="text-[12.5px] text-muted">{f.reason}</div>
                <div className="selectable mt-0.5 break-all font-mono text-[11px] text-subtle">
                  {f.location}
                  {f.valueName && ` → ${f.valueName}`}
                  {f.data && f.data !== f.valueName && <div>{f.data}</div>}
                </div>
              </div>
              <SafetyBadge safety={f.safety} />
            </li>
          ))}
        </ul>
      </Collapse>
    </li>
  );
}
