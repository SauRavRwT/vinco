import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  FolderOpen,
  Gamepad2,
  Lock,
  Plus,
  RefreshCw,
  ShieldCheck,
  ShieldOff,
  Trash2,
} from "lucide-react";
import { useState } from "react";
import { useToast } from "../components/Toast";
import {
  Badge,
  Banner,
  Button,
  Card,
  ConfirmDialog,
  EmptyState,
  Modal,
  PageHeader,
  SearchInput,
  Spinner,
  TextInput,
  Toggle,
} from "../components/ui";
import { api, errorText } from "../lib/api";
import { bytes, dateTime } from "../lib/format";
import { useAsync } from "../lib/hooks";
import type { GameView } from "../lib/types";

export function GameProtection() {
  const toast = useToast();
  const { data, setData, loading, error } = useAsync(api.games);
  const [scanning, setScanning] = useState(false);
  const [q, setQ] = useState("");
  const [pending, setPending] = useState<GameView | null>(null);
  const [removing, setRemoving] = useState<GameView | null>(null);
  const [adding, setAdding] = useState(false);
  const [sizes, setSizes] = useState<Record<string, number | "loading">>({});
  const [busy, setBusy] = useState(false);

  const games = (data?.games ?? []).filter(
    (g) =>
      !q ||
      g.name.toLowerCase().includes(q.toLowerCase()) ||
      g.launcherName.toLowerCase().includes(q.toLowerCase()),
  );
  const protectedCount = (data?.games ?? []).filter((g) => g.protected).length;

  const rescan = async () => {
    setScanning(true);
    try {
      const r = await api.scanGames();
      setData(r);
      toast(
        "ok",
        `${r.games.length} game(s) detected`,
        "All newly detected games are protected by default.",
      );
    } catch (e) {
      toast("error", "Game scan failed", errorText(e));
    } finally {
      setScanning(false);
    }
  };

  const changeProtection = async (g: GameView, value: boolean) => {
    setBusy(true);
    try {
      setData(await api.setGameProtection(g.id, value));
      toast(
        "ok",
        value
          ? `${g.name} is protected`
          : `${g.name}: process protection removed`,
        value
          ? undefined
          : "Its installation folder remains protected from cleanup.",
      );
    } catch (e) {
      toast("error", "Could not change protection", errorText(e));
    } finally {
      setBusy(false);
      setPending(null);
    }
  };

  const size = async (g: GameView) => {
    setSizes((s) => ({ ...s, [g.id]: "loading" }));
    try {
      const v = await api.computeGameSize(g.id);
      setSizes((s) => ({ ...s, [g.id]: v }));
    } catch {
      setSizes((s) => {
        const n = { ...s };
        delete n[g.id];
        return n;
      });
    }
  };

  return (
    <>
      <PageHeader
        title="Game Protection Center"
        subtitle="Every detected game is protected by default. Installation folders, saves, mods, shaders, launchers and anti-cheat are never cleaned or stopped."
        actions={
          <>
            <Button
              icon={<Plus className="size-4" />}
              onClick={() => setAdding(true)}
            >
              Add game manually
            </Button>
            <Button
              variant="primary"
              icon={<RefreshCw className="size-4" />}
              loading={scanning}
              onClick={() => void rescan()}
            >
              Scan again
            </Button>
          </>
        }
      />

      <div className="mb-5 grid grid-cols-1 gap-5 lg:grid-cols-3">
        <Card>
          <div className="flex items-center gap-4">
            <div className="flex size-11 items-center justify-center rounded-full bg-ok-soft text-ok">
              <ShieldCheck className="size-6" />
            </div>
            <div>
              <div className="tabular font-display text-[26px] font-semibold leading-none">
                {protectedCount}
                <span className="text-[16px] text-muted">
                  {" "}
                  / {data?.games.length ?? 0}
                </span>
              </div>
              <div className="mt-1 text-[12.5px] text-muted">
                games fully protected
              </div>
            </div>
          </div>
          <div className="mt-3 text-[12px] text-muted">
            Last scan: {dateTime(data?.scannedAt)}
          </div>
        </Card>
        <Card className="lg:col-span-2">
          <div className="text-[13px] font-semibold">Protection rules</div>
          <ul className="mt-2 grid grid-cols-1 gap-x-6 gap-y-1 text-[12.5px] text-muted md:grid-cols-2">
            <li>• Installation folders are always excluded from cleanup</li>
            <li>
              • Saves, configs, mods, shaders and assets are never removed
            </li>
            <li>• Launcher libraries and manifests are never modified</li>
            <li>• Anti-cheat and gaming services are never stopped</li>
            <li>• Protected games' processes cannot be closed</li>
            <li>
              • Files are re-checked against game folders before every cleanup
            </li>
          </ul>
        </Card>
      </div>

      {error && (
        <div className="mb-4">
          <Banner tone="danger" title="Could not load games">
            {error}
          </Banner>
        </div>
      )}
      {data && data.warnings.length > 0 && (
        <div className="mb-4">
          <Banner
            tone="info"
            title={`${data.warnings.length} registered game(s) could not be found on disk`}
          >
            {data.warnings.slice(0, 4).join(" · ")}
            {data.warnings.length > 4 ? " …" : ""}
          </Banner>
        </div>
      )}

      <div className="mb-3 flex items-center justify-between">
        <SearchInput
          value={q}
          onChange={setQ}
          placeholder="Search games or launchers"
        />
      </div>

      {loading && !data ? (
        <div className="flex items-center gap-2 text-muted">
          <Spinner /> Detecting installed games…
        </div>
      ) : games.length === 0 ? (
        <Card>
          <EmptyState
            icon={<Gamepad2 className="size-9" />}
            title="No games found"
            action={
              <Button onClick={() => setAdding(true)}>
                Add a game manually
              </Button>
            }
          >
            No installed games were detected from Steam, Epic, Xbox, GOG, EA,
            Ubisoft, Battle.net, Riot or common game folders.
          </EmptyState>
        </Card>
      ) : (
        <div className="grid grid-cols-1 gap-4 xl:grid-cols-2">
          {games.map((g) => {
            const sz = sizes[g.id];
            return (
              <Card key={g.id}>
                <div className="flex items-start justify-between gap-3">
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2">
                      <h3 className="truncate font-display text-[16px] font-semibold">
                        {g.name}
                      </h3>
                      <Badge tone="accent">{g.launcherName}</Badge>
                      {g.runningPids.length > 0 && (
                        <Badge tone="warn">Running</Badge>
                      )}
                    </div>
                    <div
                      className="selectable mt-1 truncate font-mono text-[11.5px] text-muted"
                      title={g.installDir}
                    >
                      {g.installDir}
                    </div>
                  </div>
                  <div className="flex shrink-0 flex-col items-end gap-1">
                    <Toggle
                      checked={g.protected}
                      onChange={(v) =>
                        v ? void changeProtection(g, true) : setPending(g)
                      }
                    />
                    <span
                      className={`text-[11.5px] font-medium ${g.protected ? "text-ok" : "text-warn"}`}
                    >
                      {g.protected ? "Protected" : "Partly protected"}
                    </span>
                  </div>
                </div>

                <div className="mt-3 grid grid-cols-2 gap-x-6 gap-y-2 text-[12.5px]">
                  <Info label="Installation size">
                    {g.sizeBytes != null ? (
                      bytes(g.sizeBytes)
                    ) : typeof sz === "number" ? (
                      bytes(sz)
                    ) : sz === "loading" ? (
                      <Spinner className="size-3" />
                    ) : (
                      <button
                        className="text-accent hover:underline"
                        onClick={() => void size(g)}
                      >
                        Calculate
                      </button>
                    )}
                  </Info>
                  <Info label="Folder">
                    <span className="inline-flex items-center gap-1 text-ok">
                      <Lock className="size-3" /> Always excluded from cleanup
                    </span>
                  </Info>
                  <Info label="Anti-cheat">
                    {g.antiCheat.length
                      ? g.antiCheat.join(", ")
                      : "None detected"}
                  </Info>
                  <Info label="Source">{g.source}</Info>
                </div>
                <Chips
                  label="Associated services (never stopped)"
                  items={g.services}
                />
                <Chips label="Associated processes" items={g.processes} />
                <div className="mt-3 flex items-center justify-between gap-2 border-t border-line pt-3 text-[12px]">
                  <span className="text-muted">{g.protectionStatus}</span>
                  {g.manual && (
                    <Button
                      size="sm"
                      variant="ghost"
                      icon={<Trash2 className="size-3.5" />}
                      onClick={() => setRemoving(g)}
                    >
                      Remove
                    </Button>
                  )}
                </div>
              </Card>
            );
          })}
        </div>
      )}

      {data && data.launchers.length > 0 && (
        <Card className="mt-6" padded={false}>
          <div className="border-b border-line px-5 py-4">
            <h3 className="font-display text-[15px] font-semibold">
              Launchers and gaming platforms
            </h3>
            <p className="mt-0.5 text-[12.5px] text-muted">
              Always protected: their folders, libraries, services and processes
              are never cleaned, closed or stopped.
            </p>
          </div>
          <ul className="divide-y divide-line">
            {data.launchers.map((l) => (
              <li key={l.name} className="px-5 py-3">
                <div className="flex items-center gap-2">
                  <ShieldCheck className="size-4 text-ok" />
                  <span className="font-medium">{l.name}</span>
                </div>
                <div className="selectable mt-0.5 truncate font-mono text-[11.5px] text-muted">
                  {l.installDir ?? "—"}
                </div>
                <div className="mt-1.5 flex flex-wrap gap-1">
                  {[...l.services, ...l.processes].map((x) => (
                    <Badge key={x}>{x}</Badge>
                  ))}
                </div>
              </li>
            ))}
          </ul>
        </Card>
      )}

      <ConfirmDialog
        open={!!pending}
        title={`Remove protection from ${pending?.name}?`}
        confirmLabel="Remove process protection"
        danger
        busy={busy}
        acknowledge="I understand and want to change this game's protection status"
        onCancel={() => setPending(null)}
        onConfirm={() => pending && void changeProtection(pending, false)}
      >
        <p>
          The game's own processes could then be closed from the Process Manager
          (always with your confirmation). It will never be suggested for
          closing automatically.
        </p>
        <Banner tone="ok" title="Still protected">
          Its installation folder, saves and settings stay excluded from
          cleanup, and its launcher, anti-cheat and services stay protected.
        </Banner>
      </ConfirmDialog>

      <ConfirmDialog
        open={!!removing}
        title={`Remove ${removing?.name} from the list?`}
        confirmLabel="Remove"
        onCancel={() => setRemoving(null)}
        onConfirm={async () => {
          if (!removing) return;
          try {
            setData(await api.removeManualGame(removing.id));
            toast("ok", `${removing.name} removed`);
          } catch (e) {
            toast("error", "Could not remove", errorText(e));
          }
          setRemoving(null);
        }}
      >
        <p>
          This only removes the manual entry from vinco. No files are deleted.
        </p>
      </ConfirmDialog>

      <AddGameModal
        open={adding}
        onClose={() => setAdding(false)}
        onAdded={(r) => {
          setData(r);
          setAdding(false);
        }}
      />
    </>
  );
}

function Info({
  label,
  children,
}: {
  label: string;
  children: React.ReactNode;
}) {
  return (
    <div>
      <div className="text-[11.5px] text-muted">{label}</div>
      <div className="mt-0.5">{children}</div>
    </div>
  );
}

function Chips({ label, items }: { label: string; items: string[] }) {
  if (!items.length) return null;
  return (
    <div className="mt-3">
      <div className="text-[11.5px] text-muted">{label}</div>
      <div className="mt-1 flex flex-wrap gap-1">
        {items.slice(0, 14).map((x) => (
          <Badge key={x}>{x}</Badge>
        ))}
        {items.length > 14 && <Badge>+{items.length - 14}</Badge>}
      </div>
    </div>
  );
}

function AddGameModal({
  open,
  onClose,
  onAdded,
}: {
  open: boolean;
  onClose: () => void;
  onAdded: (r: Awaited<ReturnType<typeof api.addManualGame>>) => void;
}) {
  const toast = useToast();
  const [name, setName] = useState("");
  const [dir, setDir] = useState("");
  const [busy, setBusy] = useState(false);
  const browse = async () => {
    const picked = await openDialog({
      directory: true,
      multiple: false,
      title: "Select the game's installation folder",
    });
    if (typeof picked === "string") {
      setDir(picked);
      if (!name) setName(picked.split(/[\\/]/).filter(Boolean).pop() ?? "");
    }
  };
  const add = async () => {
    setBusy(true);
    try {
      const r = await api.addManualGame(name, dir);
      toast("ok", `${name} added and protected`);
      setName("");
      setDir("");
      onAdded(r);
    } catch (e) {
      toast("error", "Could not add game", errorText(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Modal
      open={open}
      onClose={onClose}
      title="Add a game manually"
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            loading={busy}
            disabled={!name.trim() || !dir.trim()}
            onClick={() => void add()}
          >
            Add and protect
          </Button>
        </>
      }
    >
      <p className="mb-4 text-muted">
        Use this for games that were not detected automatically. The folder will
        be protected from cleanup and the game's processes from closing.
      </p>
      <label className="mb-1 block text-[12.5px] font-medium">Game name</label>
      <TextInput
        value={name}
        onChange={(e) => setName(e.target.value)}
        placeholder="e.g. My Indie Game"
      />
      <label className="mb-1 mt-4 block text-[12.5px] font-medium">
        Installation folder
      </label>
      <div className="flex gap-2">
        <TextInput
          value={dir}
          onChange={(e) => setDir(e.target.value)}
          placeholder="D:\Games\My Indie Game"
        />
        <Button
          icon={<FolderOpen className="size-4" />}
          onClick={() => void browse()}
        >
          Browse
        </Button>
      </div>
      <div className="mt-4">
        <Banner tone="info">
          <ShieldOff className="mr-1 inline size-3.5" />
          Whole drives, the Windows folder and your user folder cannot be
          registered as a game folder.
        </Banner>
      </div>
    </Modal>
  );
}
