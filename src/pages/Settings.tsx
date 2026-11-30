import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  ChevronDown,
  ChevronRight,
  FolderOpen,
  Plus,
  RotateCcw,
  ShieldCheck,
  X,
} from "lucide-react";
import { useState } from "react";
import { useToast } from "../components/Toast";
import {
  Badge,
  Banner,
  Button,
  Card,
  ConfirmDialog,
  KeyValue,
  PageHeader,
  Segmented,
  Spinner,
  TextInput,
  Toggle,
} from "../components/ui";
import { api, errorText } from "../lib/api";
import { useApp } from "../lib/app-context";
import { useAsync } from "../lib/hooks";
import type { Settings, Theme } from "../lib/types";

function Section({
  title,
  description,
  children,
}: {
  title: string;
  description?: string;
  children: React.ReactNode;
}) {
  return (
    <Card className="mb-5">
      <h3 className="font-display text-[15px] font-semibold">{title}</h3>
      {description && (
        <p className="mt-0.5 text-[12.5px] text-muted">{description}</p>
      )}
      <div className="mt-2 divide-y divide-line">{children}</div>
    </Card>
  );
}

export function SettingsPage() {
  const toast = useToast();
  const { settings, saveSettings, setSettingsLocal, info, navigate } = useApp();
  const [confirmAuto, setConfirmAuto] = useState(false);
  const [confirmReset, setConfirmReset] = useState(false);
  const [newApp, setNewApp] = useState("");
  const [newDir, setNewDir] = useState("");
  const [showPaths, setShowPaths] = useState(false);
  const paths = useAsync(api.protectedPaths);
  const games = useAsync(api.games);

  if (!settings) return <Spinner />;

  const save = async (patch: Partial<Settings>, msg = "Settings saved") => {
    try {
      await saveSettings({ ...settings, ...patch });
      toast("ok", msg);
      if (patch.excludedDirs) void paths.reload();
    } catch (e) {
      toast("error", "Could not save settings", errorText(e));
    }
  };

  const addDir = async (d: string) => {
    const v = d.trim();
    if (!v) return;
    await save(
      { excludedDirs: [...settings.excludedDirs, v] },
      "Folder excluded",
    );
    setNewDir("");
  };

  return (
    <>
      <PageHeader title="Settings" />

      <Section title="General">
        <Toggle
          checked={settings.launchOnStartup}
          onChange={(v) =>
            void save(
              { launchOnStartup: v },
              v
                ? "Will launch when Windows starts"
                : "Automatic startup disabled",
            )
          }
          label="Launch vinco when Windows starts"
          description="Per-user registration; turn it off here at any time"
        />
        <Toggle
          checked={settings.startMinimized}
          onChange={(v) => void save({ startMinimized: v })}
          label="Start minimized"
          description="When launched with Windows, wait in the notification area"
        />
        <Toggle
          checked={settings.minimizeToTray}
          onChange={(v) => void save({ minimizeToTray: v })}
          label="Keep running in the tray when the window is closed"
        />
        <Toggle
          checked={settings.autoScanOnLaunch}
          onChange={(v) => void save({ autoScanOnLaunch: v })}
          label="Scan for junk automatically on launch"
          description="Scanning only reads files; nothing is cleaned"
        />
        <Toggle
          checked={settings.automaticCleanup}
          onChange={(v) =>
            v ? setConfirmAuto(true) : void save({ automaticCleanup: false })
          }
          label="Automatic cleanup"
          description="Off by default. When on, only GREEN (safe) files from the launch scan are cleaned"
        />
        <div className="flex items-center justify-between gap-6 py-2.5">
          <div>
            <div className="text-[13.5px]">Refresh interval</div>
            <div className="mt-0.5 text-[12.5px] text-muted">
              How often live statistics update
            </div>
          </div>
          <div className="flex items-center gap-3">
            <input
              type="range"
              min={1}
              max={10}
              value={settings.refreshIntervalSecs}
              onChange={(e) =>
                setSettingsLocal({
                  ...settings,
                  refreshIntervalSecs: Number(e.target.value),
                })
              }
              onMouseUp={() => void save({})}
              onKeyUp={() => void save({})}
              className="w-40 accent-[var(--app-accent)]"
              aria-label="Refresh interval"
            />
            <span className="tabular w-10 text-right text-[13px] font-medium">
              {settings.refreshIntervalSecs}s
            </span>
          </div>
        </div>
      </Section>

      <Section title="Appearance">
        <div className="flex items-center justify-between py-2.5">
          <div className="text-[13.5px]">Theme</div>
          <Segmented<Theme>
            value={settings.theme}
            onChange={(v) => void save({ theme: v }, "Theme changed")}
            options={[
              { value: "system", label: "System" },
              { value: "light", label: "Light" },
              { value: "dark", label: "Dark" },
            ]}
          />
        </div>
      </Section>

      <Section title="Cleanup">
        <Toggle
          checked={settings.useRecycleBin}
          onChange={(v) => void save({ useRecycleBin: v })}
          label="Move cleaned files to the Recycle Bin"
          description="Recommended: lets you restore anything that was cleaned"
        />
        <Toggle
          checked={settings.includeBrowserCaches}
          onChange={(v) => void save({ includeBrowserCaches: v })}
          label="Include browser caches in scans"
          description="Optional (YELLOW). Passwords, cookies, history and bookmarks are never touched"
        />
      </Section>

      <Section title="Notifications">
        <Toggle
          checked={settings.notifications.enabled}
          onChange={(v) =>
            void save({
              notifications: { ...settings.notifications, enabled: v },
            })
          }
          label="Show Windows notifications"
        />
        <Toggle
          checked={settings.notifications.onScanComplete}
          disabled={!settings.notifications.enabled}
          onChange={(v) =>
            void save({
              notifications: { ...settings.notifications, onScanComplete: v },
            })
          }
          label="When a scan finishes"
        />
        <Toggle
          checked={settings.notifications.onCleanupComplete}
          disabled={!settings.notifications.enabled}
          onChange={(v) =>
            void save({
              notifications: {
                ...settings.notifications,
                onCleanupComplete: v,
              },
            })
          }
          label="When a cleanup finishes"
        />
        <Toggle
          checked={settings.notifications.suppressWhileGaming}
          disabled={!settings.notifications.enabled}
          onChange={(v) =>
            void save({
              notifications: {
                ...settings.notifications,
                suppressWhileGaming: v,
              },
            })
          }
          label="Stay quiet while a game is running"
        />
      </Section>

      <Section
        title="Protected applications"
        description="Process names that are never suggested or closed (in addition to the built-in protection)."
      >
        <div className="py-3">
          <div className="mb-3 flex flex-wrap gap-1.5">
            {settings.protectedApps.length === 0 && (
              <span className="text-[12.5px] text-muted">
                None yet. You can also exclude apps from the Process Manager.
              </span>
            )}
            {settings.protectedApps.map((a) => (
              <span
                key={a}
                className="inline-flex items-center gap-1 rounded-md border border-line bg-surface-2 py-0.5 pl-2 pr-1 text-[12.5px]"
              >
                {a}
                <button
                  className="rounded p-0.5 text-muted hover:bg-hover"
                  aria-label={`Remove ${a}`}
                  onClick={() =>
                    void save(
                      {
                        protectedApps: settings.protectedApps.filter(
                          (x) => x !== a,
                        ),
                      },
                      "Exclusion removed",
                    )
                  }
                >
                  <X className="size-3" />
                </button>
              </span>
            ))}
          </div>
          <div className="flex max-w-md gap-2">
            <TextInput
              value={newApp}
              onChange={(e) => setNewApp(e.target.value)}
              placeholder="e.g. obs64.exe"
              onKeyDown={(e) => {
                if (e.key === "Enter" && newApp.trim()) {
                  void save(
                    { protectedApps: [...settings.protectedApps, newApp] },
                    "Application protected",
                  );
                  setNewApp("");
                }
              }}
            />
            <Button
              icon={<Plus className="size-4" />}
              disabled={!newApp.trim()}
              onClick={() => {
                void save(
                  { protectedApps: [...settings.protectedApps, newApp] },
                  "Application protected",
                );
                setNewApp("");
              }}
            >
              Add
            </Button>
          </div>
        </div>
      </Section>

      <Section title="Protected games">
        <div className="flex items-center justify-between py-3">
          <div className="text-[13px]">
            {games.data ? (
              <>
                <span className="font-semibold">
                  {games.data.games.filter((g) => g.protected).length}
                </span>{" "}
                of {games.data.games.length} detected games fully protected. All
                game folders are always excluded from cleanup.
              </>
            ) : (
              "Loading…"
            )}
          </div>
          <Button onClick={() => navigate("games")}>
            Open Game Protection Center
          </Button>
        </div>
      </Section>

      <Section
        title="Excluded folders"
        description="These folders and everything inside them are never scanned or cleaned."
      >
        <div className="py-3">
          <ul className="mb-3 space-y-1">
            {settings.excludedDirs.length === 0 && (
              <li className="text-[12.5px] text-muted">No folders excluded.</li>
            )}
            {settings.excludedDirs.map((d) => (
              <li
                key={d}
                className="flex items-center justify-between rounded-md border border-line bg-surface-2 px-3 py-1.5"
              >
                <span className="selectable truncate font-mono text-[12px]">
                  {d}
                </span>
                <button
                  className="rounded p-1 text-muted hover:bg-hover"
                  aria-label={`Remove ${d}`}
                  onClick={() =>
                    void save(
                      {
                        excludedDirs: settings.excludedDirs.filter(
                          (x) => x !== d,
                        ),
                      },
                      "Folder exclusion removed",
                    )
                  }
                >
                  <X className="size-3.5" />
                </button>
              </li>
            ))}
          </ul>
          <div className="flex max-w-xl gap-2">
            <TextInput
              value={newDir}
              onChange={(e) => setNewDir(e.target.value)}
              placeholder="D:\Keep\This"
              onKeyDown={(e) => e.key === "Enter" && void addDir(newDir)}
            />
            <Button
              icon={<FolderOpen className="size-4" />}
              onClick={async () => {
                const p = await openDialog({
                  directory: true,
                  multiple: false,
                  title: "Choose a folder to exclude",
                });
                if (typeof p === "string") void addDir(p);
              }}
            >
              Browse
            </Button>
            <Button
              icon={<Plus className="size-4" />}
              disabled={!newDir.trim()}
              onClick={() => void addDir(newDir)}
            >
              Add
            </Button>
          </div>
        </div>
        <div className="py-3">
          <button
            className="flex items-center gap-1.5 text-[13px] font-medium text-accent"
            onClick={() => setShowPaths((x) => !x)}
          >
            {showPaths ? (
              <ChevronDown className="size-4" />
            ) : (
              <ChevronRight className="size-4" />
            )}{" "}
            View all protected locations ({paths.data?.length ?? "…"})
          </button>
          {showPaths && paths.data && (
            <ul className="mt-2 max-h-80 divide-y divide-line overflow-y-auto rounded-md border border-line text-[12px]">
              {paths.data.map((p, i) => (
                <li
                  key={i}
                  className="flex items-center justify-between gap-3 px-3 py-1.5"
                >
                  <span className="selectable truncate font-mono">
                    {p.path}
                  </span>
                  <span className="flex shrink-0 items-center gap-2">
                    <span className="text-muted">{p.reason}</span>
                    <Badge
                      tone={
                        p.kind === "system" || p.kind === "applicationData"
                          ? "neutral"
                          : "ok"
                      }
                    >
                      {p.kind === "system" || p.kind === "applicationData"
                        ? "Broad"
                        : "Strict"}
                    </Badge>
                  </span>
                </li>
              ))}
            </ul>
          )}
        </div>
      </Section>

      <Section title="Privileges">
        <div className="flex items-center justify-between py-3">
          <div className="flex items-center gap-2 text-[13px]">
            <ShieldCheck className="size-4 text-ok" />
            {info?.elevated
              ? "Running as administrator"
              : "Running as a standard user (least privilege)"}
          </div>
          {!info?.elevated && (
            <Button
              onClick={async () => {
                try {
                  await api.restartAsAdmin();
                } catch (e) {
                  toast("error", "Not elevated", errorText(e));
                }
              }}
            >
              Restart as administrator
            </Button>
          )}
        </div>
        <div className="py-2 text-[12.5px] text-muted">
          Administrator rights are only needed for Windows-wide locations
          (Windows temp, system crash dumps and error reports, component
          cleanup) and for all-users startup entries.
        </div>
      </Section>

      <Section title="About">
        <div className="py-2">
          <KeyValue k="Version" v={info?.version ?? "—"} />
          <KeyValue
            k="Settings folder"
            v={
              <span className="selectable font-mono text-[12px]">
                {info?.configDir}
              </span>
            }
          />
          <KeyValue
            k="Log folder"
            v={
              <span className="selectable font-mono text-[12px]">
                {info?.logsDir}
              </span>
            }
          />
        </div>
        <div className="flex items-center justify-between py-3">
          <div className="text-[13px]">Restore default settings</div>
          <Button
            icon={<RotateCcw className="size-4" />}
            onClick={() => setConfirmReset(true)}
          >
            Restore defaults
          </Button>
        </div>
      </Section>

      <ConfirmDialog
        open={confirmAuto}
        title="Turn on automatic cleanup?"
        confirmLabel="Turn on"
        acknowledge="I understand that safe files will be cleaned without asking each time"
        onCancel={() => setConfirmAuto(false)}
        onConfirm={async () => {
          await save({ automaticCleanup: true }, "Automatic cleanup enabled");
          setConfirmAuto(false);
        }}
      >
        <p>
          After each launch scan, only GREEN (safe) temporary files are cleaned
          automatically. YELLOW and RED items are never cleaned automatically.
        </p>
        {settings.useRecycleBin ? (
          <Banner tone="ok">
            Cleaned files go to the Recycle Bin, so they can be restored.
          </Banner>
        ) : (
          <Banner tone="warn">
            The Recycle Bin option is off — automatically cleaned files are
            deleted permanently.
          </Banner>
        )}
        {!settings.autoScanOnLaunch && (
          <Banner tone="info">
            Automatic scanning on launch is off, so automatic cleanup only takes
            effect once you turn scanning on.
          </Banner>
        )}
      </ConfirmDialog>

      <ConfirmDialog
        open={confirmReset}
        title="Restore default settings?"
        confirmLabel="Restore defaults"
        onCancel={() => setConfirmReset(false)}
        onConfirm={async () => {
          try {
            const s = await api.restoreDefaults();
            setSettingsLocal(s);
            toast("ok", "Default settings restored");
          } catch (e) {
            toast("error", "Could not restore defaults", errorText(e));
          }
          setConfirmReset(false);
        }}
      >
        <p>
          All settings return to their defaults, automatic startup is turned
          off, and protected applications and excluded folders are cleared. Your
          game protection choices are kept.
        </p>
      </ConfirmDialog>
    </>
  );
}
