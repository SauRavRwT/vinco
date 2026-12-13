import { Cpu, Gamepad2, HardDrive, Layers, MemoryStick, Rocket, ShieldCheck, Sparkles, Trash2 } from "lucide-react";
import { useRef } from "react";
import { LineChart, RingGauge, StackBar } from "../components/charts";
import { Badge, Banner, Button, Card, CardTitle, KeyValue, PageHeader, Spinner } from "../components/ui";
import { api } from "../lib/api";
import { useApp } from "../lib/app-context";
import { bytes, num, pct, relative, uptime } from "../lib/format";
import { LOW_RESOURCE_INTERVAL, usePolling } from "../lib/hooks";
import type { DashboardData } from "../lib/types";

// Kept at module level so history survives page switches.
const history = { cpu: [] as number[], ram: [] as number[] };

function tone(v: number): "accent" | "warn" | "danger" {
  return v >= 90 ? "danger" : v >= 75 ? "warn" : "accent";
}

export function Dashboard() {
  const { settings, navigate, low } = useApp();
  const wanted = (settings?.refreshIntervalSecs ?? 2) * 1000;
  const interval = low ? Math.max(LOW_RESOURCE_INTERVAL, wanted) : wanted;
  const lastTs = useRef(0);
  const { data, error } = usePolling<DashboardData>(api.dashboard, interval, (d) => {
    if (d.stats.timestampMs === lastTs.current) return;
    lastTs.current = d.stats.timestampMs;
    history.cpu = [...history.cpu, d.stats.cpuPercent].slice(-60);
    history.ram = [...history.ram, d.stats.memory.percent].slice(-60);
  });

  if (!data) {
    return (
      <>
        <PageHeader title="Dashboard" subtitle="Live overview of your PC" />
        {error ? <Banner tone="danger" title="Could not read system information">{error}</Banner> : <div className="flex items-center gap-2 text-muted"><Spinner /> Reading system information…</div>}
      </>
    );
  }

  const s = data.stats;
  const mem = s.memory;
  const disk = s.systemDisk;
  const junk = data.junk;
  const running = s.processes.runningGames;

  return (
    <>
      <PageHeader
        title="Dashboard"
        subtitle={`${s.osVersion}${s.hostName ? ` · ${s.hostName}` : ""} · up ${uptime(s.uptimeSecs)}`}
        actions={
          <>
            <Button icon={<Trash2 className="size-4" />} onClick={() => navigate("junk")}>
              Junk Cleaner
            </Button>
            <Button variant="primary" icon={<Sparkles className="size-4" />} onClick={() => navigate("ram")}>
              Optimize RAM
            </Button>
          </>
        }
      />

      <Card className="mb-5">
        <div className="flex flex-wrap items-center justify-between gap-4">
          <div className="flex items-center gap-4">
            <div className="flex size-11 items-center justify-center rounded-full bg-ok-soft text-ok">
              <ShieldCheck className="size-6" />
            </div>
            <div>
              <div className="text-[12px] font-medium uppercase tracking-wide text-muted">Active optimization status</div>
              <div className="font-display text-[17px] font-semibold">{data.optimizationStatus}</div>
              <div className="mt-0.5 text-[12.5px] text-muted">
                Games, launchers, anti-cheat and Windows services are protected. Nothing is closed or deleted without your approval.
              </div>
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Badge tone="accent">Profile: {data.profile[0].toUpperCase() + data.profile.slice(1)}</Badge>
            <Badge tone="ok">
              <Gamepad2 className="size-3" /> {data.protectedGames}/{data.gamesCount} games protected
            </Badge>
            {running.length > 0 && <Badge tone="warn">Playing: {running.join(", ")}</Badge>}
            {data.scanRunning && <Badge tone="accent">Scanning…</Badge>}
            {data.cleanupRunning && <Badge tone="accent">Cleaning…</Badge>}
          </div>
        </div>
      </Card>

      <div className="mb-5 grid grid-cols-1 gap-5 md:grid-cols-2 xl:grid-cols-4">
        <Card>
          <CardTitle icon={<MemoryStick className="size-5" />} title="Memory" subtitle="RAM in use" />
          <div className="flex flex-col items-center gap-3 2xl:flex-row 2xl:gap-5">
            <RingGauge value={mem.percent} label={pct(mem.percent)} sublabel="used" tone={tone(mem.percent)} />
            <div className="w-full min-w-0 2xl:flex-1">
              <KeyValue k="Total" v={bytes(mem.total)} />
              <KeyValue k="Used" v={bytes(mem.used)} />
              <KeyValue k="Available" v={bytes(mem.available)} />
            </div>
          </div>
        </Card>
        <Card>
          <CardTitle icon={<Cpu className="size-5" />} title="Processor" subtitle={s.cpuName || "CPU usage"} />
          <div className="flex flex-col items-center gap-3 2xl:flex-row 2xl:gap-5">
            <RingGauge value={s.cpuPercent} label={pct(s.cpuPercent)} sublabel="load" tone={tone(s.cpuPercent)} />
            <div className="w-full min-w-0 2xl:flex-1">
              <KeyValue k="Logical cores" v={s.cpuCores} />
              <KeyValue k="Processes" v={num(s.processes.total)} />
              <KeyValue k="Background" v={num(s.processes.background)} />
            </div>
          </div>
        </Card>
        <Card>
          <CardTitle icon={<HardDrive className="size-5" />} title="System drive" subtitle={disk ? disk.mount : "Disk usage"} />
          {disk ? (
            <div className="flex flex-col items-center gap-3 2xl:flex-row 2xl:gap-5">
              <RingGauge value={disk.usedPercent} label={pct(disk.usedPercent)} sublabel="used" tone={tone(disk.usedPercent)} />
              <div className="w-full min-w-0 2xl:flex-1">
                <KeyValue k="Capacity" v={bytes(disk.total)} />
                <KeyValue k="Free" v={bytes(disk.available)} />
                <KeyValue k="Drives" v={s.disks.length} />
              </div>
            </div>
          ) : (
            <p className="text-muted">No disk information.</p>
          )}
        </Card>
        <Card>
          <CardTitle icon={<Layers className="size-5" />} title="Processes" subtitle="Running right now" />
          <div className="grid grid-cols-2 gap-3">
            {[
              ["Running", s.processes.total],
              ["Background", s.processes.background],
              ["Applications", s.processes.userApps],
              ["Protected", s.processes.protected],
            ].map(([k, v]) => (
              <div key={k as string} className="rounded-md bg-surface-2 px-3 py-2.5">
                <div className="tabular font-display text-[22px] font-semibold leading-none">{num(v as number)}</div>
                <div className="mt-1 text-[12px] text-muted">{k}</div>
              </div>
            ))}
          </div>
          <Button size="sm" variant="ghost" className="mt-3 -ml-2" onClick={() => navigate("processes")}>
            Open Process Manager →
          </Button>
        </Card>
      </div>

      <div className="mb-5 grid grid-cols-1 gap-5 xl:grid-cols-3">
        <Card className="xl:col-span-2">
          <CardTitle title="Live usage" subtitle={`Last ${history.cpu.length} samples · refreshes every ${interval / 1000}s`} />
          <LineChart
            series={[
              { name: "CPU", values: history.cpu, color: "var(--app-accent)" },
              { name: "Memory", values: history.ram, color: "#8b5cf6" },
            ]}
            height={170}
          />
        </Card>
        <Card>
          <CardTitle
            icon={<Trash2 className="size-5" />}
            title="Junk files"
            subtitle={junk ? `Last scan ${relative(data.lastScanAt)}` : "Not scanned yet"}
          />
          {junk ? (
            <>
              <div className="tabular font-display text-[30px] font-semibold leading-none">{bytes(junk.greenBytes)}</div>
              <div className="mt-1 text-[12.5px] text-muted">safe to reclaim · {bytes(junk.reclaimableBytes)} incl. optional</div>
              <div className="mt-4">
                <StackBar
                  parts={[
                    { value: junk.green, color: "var(--app-green)", label: `${junk.green} safe` },
                    { value: junk.yellow, color: "var(--app-yellow)", label: `${junk.yellow} optional` },
                    { value: junk.red, color: "var(--app-red)", label: `${junk.red} protected` },
                  ]}
                />
                <div className="mt-2 flex justify-between text-[12px] text-muted">
                  <span><span className="font-medium text-ok">{num(junk.green)}</span> safe</span>
                  <span><span className="font-medium text-warn">{num(junk.yellow)}</span> optional</span>
                  <span><span className="font-medium text-danger">{num(junk.red)}</span> protected</span>
                </div>
              </div>
              <div className="mt-2 text-[12px] text-muted">{num(junk.count)} items detected</div>
            </>
          ) : (
            <p className="text-[13px] text-muted">{data.scanRunning ? "A scan is in progress…" : "Run a scan to see how much space can be reclaimed safely."}</p>
          )}
          <Button className="mt-4" variant="primary" size="sm" onClick={() => navigate("junk")}>
            {junk ? "Review junk files" : "Scan for junk"}
          </Button>
        </Card>
      </div>

      <div className="grid grid-cols-1 gap-5 lg:grid-cols-3">
        <Card>
          <CardTitle icon={<Rocket className="size-5" />} title="Startup applications" />
          <div className="tabular font-display text-[28px] font-semibold leading-none">{data.startupEnabled}</div>
          <div className="mt-1 text-[12.5px] text-muted">enabled of {data.startupCount} startup entries</div>
          <Button size="sm" variant="ghost" className="mt-3 -ml-2" onClick={() => navigate("startup")}>
            Manage startup →
          </Button>
        </Card>
        <Card>
          <CardTitle icon={<Gamepad2 className="size-5" />} title="Game protection" />
          <div className="tabular font-display text-[28px] font-semibold leading-none">{data.gamesCount}</div>
          <div className="mt-1 text-[12.5px] text-muted">games detected · {data.protectedGames} fully protected</div>
          <Button size="sm" variant="ghost" className="mt-3 -ml-2" onClick={() => navigate("games")}>
            Open Game Protection Center →
          </Button>
        </Card>
        <Card>
          <CardTitle icon={<HardDrive className="size-5" />} title="All drives" />
          <div className="space-y-3">
            {s.disks.map((d) => (
              <div key={d.mount}>
                <div className="mb-1 flex justify-between text-[12.5px]">
                  <span className="font-medium">{d.mount}</span>
                  <span className="tabular text-muted">{bytes(d.available)} free of {bytes(d.total)}</span>
                </div>
                <StackBar parts={[{ value: d.usedPercent, color: d.usedPercent > 90 ? "var(--app-red)" : "var(--app-accent)", label: "used" }, { value: 100 - d.usedPercent, color: "transparent", label: "free" }]} height={6} />
              </div>
            ))}
          </div>
        </Card>
      </div>
    </>
  );
}
