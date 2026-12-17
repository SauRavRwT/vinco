// Types mirror the Rust structs (serde camelCase).

export interface MemoryStats {
  total: number;
  used: number;
  available: number;
  percent: number;
}

export interface DiskStats {
  name: string;
  mount: string;
  total: number;
  available: number;
  usedPercent: number;
}

export interface ProcessSummary {
  total: number;
  background: number;
  userApps: number;
  protected: number;
  runningGames: string[];
}

export interface SystemStats {
  memory: MemoryStats;
  cpuPercent: number;
  cpuCores: number;
  cpuName: string;
  disks: DiskStats[];
  systemDisk: DiskStats | null;
  processes: ProcessSummary;
  uptimeSecs: number;
  osVersion: string;
  hostName: string;
  timestampMs: number;
}

export type ProfileKind = "balanced" | "gaming" | "performance" | "custom";

export interface ScanTotals {
  count: number;
  bytes: number;
  green: number;
  yellow: number;
  red: number;
  greenBytes: number;
  yellowBytes: number;
  reclaimableBytes: number;
}

export interface DashboardData {
  stats: SystemStats;
  junk: ScanTotals | null;
  lastScanAt: string | null;
  startupCount: number;
  startupEnabled: number;
  gamesCount: number;
  protectedGames: number;
  profile: ProfileKind;
  optimizationStatus: string;
  elevated: boolean;
  scanRunning: boolean;
  cleanupRunning: boolean;
}

export type ProcessCategory =
  | "windowsSystem"
  | "security"
  | "userApplication"
  | "gamingApplication"
  | "gamingService"
  | "backgroundApplication"
  | "unknown";

export interface ProcessInfo {
  pid: number;
  parentPid: number | null;
  name: string;
  exePath: string | null;
  memoryBytes: number;
  cpuPercent: number;
  publisher: string | null;
  category: ProcessCategory;
  categoryLabel: string;
  protected: boolean;
  protectionReason: string | null;
  excluded: boolean;
  hasWindow: boolean;
  status: string;
  startTime: number;
  gameName: string | null;
  services: string[];
  sessionId: number | null;
}

export interface CloseRequest {
  pid: number;
  startTime: number;
}

export type CloseOutcome = "closed" | "stillRunning" | "needsForce" | "refused" | "notFound" | "failed";

export interface CloseResult {
  pid: number;
  name: string;
  outcome: CloseOutcome;
  message: string;
  freedEstimateBytes: number;
}

export interface ServiceInfo {
  name: string;
  displayName: string;
  state: string;
  pid: number;
  startType: string | null;
  binaryPath: string | null;
  category: "windows" | "security" | "gaming" | "thirdParty";
  protectedReason: string;
}

export interface Suggestion {
  key: string;
  name: string;
  publisher: string | null;
  category: ProcessCategory;
  categoryLabel: string;
  memoryBytes: number;
  processCount: number;
  targets: CloseRequest[];
  hasWindow: boolean;
  reason: string;
}

export interface RamAnalysis {
  memory: MemoryStats;
  topProcesses: ProcessInfo[];
  suggestions: Suggestion[];
  suggestedBytes: number;
  profile: ProfileKind;
  thresholdMb: number;
  notes: string[];
  auto: AutoStatus;
}

export interface AutoRun {
  at: string;
  memoryPercentBefore: number;
  closed: string[];
  notClosed: string[];
  availableChangeBytes: number;
}

export interface AutoStatus {
  enabled: boolean;
  atPercent: number;
  lastRun: AutoRun | null;
}

export interface OptimizationReport {
  before: MemoryStats;
  after: MemoryStats;
  availableChangeBytes: number;
  results: CloseResult[];
  note: string;
}

export type Launcher =
  | "steam"
  | "epic"
  | "xbox"
  | "gog"
  | "ea"
  | "ubisoft"
  | "battleNet"
  | "riot"
  | "rockstar"
  | "other"
  | "manual";

export interface GameView {
  id: string;
  name: string;
  installDir: string;
  launcher: Launcher;
  launcherName: string;
  sizeBytes: number | null;
  executables: string[];
  antiCheat: string[];
  services: string[];
  processes: string[];
  source: string;
  manual: boolean;
  protected: boolean;
  installDirProtected: boolean;
  protectionStatus: string;
  runningPids: number[];
}

export interface LauncherInfo {
  launcher: Launcher;
  name: string;
  installDir: string | null;
  dataDirs: string[];
  services: string[];
  processes: string[];
}

export interface GamesResponse {
  games: GameView[];
  launchers: LauncherInfo[];
  warnings: string[];
  scannedAt: string | null;
}

export type Safety = "green" | "yellow" | "red";

export type JunkCategory =
  | "tempFiles"
  | "recycleBin"
  | "crashDumps"
  | "errorReports"
  | "thumbnailCache"
  | "logFiles"
  | "appTemp"
  | "browserCache"
  | "deliveryOptimization"
  | "windowsUpdate"
  | "emptyFolders";

export type CandidateKind = "file" | "emptyFolder" | "protectedFolder" | "recycleBin" | "deliveryOptimization" | "componentCleanup";

export interface Candidate {
  id: number;
  kind: CandidateKind;
  displayPath: string;
  fileName: string;
  locationKey: string;
  locationLabel: string;
  category: JunkCategory;
  size: number;
  modified: number | null;
  safety: Safety;
  reason: string;
  excluded: boolean;
  requiresAdmin: boolean;
}

export interface GroupSummary {
  key: string;
  label: string;
  category: JunkCategory | null;
  categoryLabel: string;
  rootDisplay: string;
  count: number;
  bytes: number;
  green: number;
  yellow: number;
  red: number;
  greenBytes: number;
  yellowBytes: number;
  requiresAdmin: boolean;
  accessible: boolean;
  note: string | null;
}

export interface ScanSummary {
  scanId: number;
  finishedAt: string;
  durationMs: number;
  groups: GroupSummary[];
  totals: ScanTotals;
  errors: string[];
  truncated: boolean;
  cancelled: boolean;
  elevated: boolean;
  browserCachesIncluded: boolean;
}

export interface ScanProgress {
  location: string;
  index: number;
  total: number;
  found: number;
}

export interface CleanProgress {
  processed: number;
  total: number;
  deleted: number;
  bytes: number;
  current: string;
}

export interface CandidateRef {
  id: number;
  size: number;
  safety: Safety;
  locationKey: string;
}

export interface ItemPage {
  items: Candidate[];
  total: number;
}

export interface CleanupReport {
  scanId: number;
  requested: number;
  deletedCount: number;
  /** Deleted items that were empty folders; these are never in the Recycle Bin. */
  foldersRemoved: number;
  deletedBytes: number;
  skippedCount: number;
  failedCount: number;
  skipped: { displayPath: string; reason: string }[];
  specialResults: string[];
  cancelled: boolean;
  recycled: boolean;
  durationMs: number;
}

export type StartupSource =
  | "registryUser"
  | "registryMachine"
  | "registryMachine32"
  | "startupFolderUser"
  | "startupFolderCommon";

export interface StartupEntry {
  id: string;
  name: string;
  command: string;
  source: StartupSource;
  location: string;
  enabled: boolean;
  eligible: boolean;
  reason: string | null;
  requiresAdmin: boolean;
  publisher: string | null;
  impact: string;
  isSelf: boolean;
}

export interface SelfStartupStatus {
  registered: boolean;
  minimized: boolean;
  command: string | null;
  disabledInTaskManager: boolean;
}

export interface ProfileConfig {
  suggestProcessClosing: boolean;
  memoryThresholdMb: number;
  includeBackgroundApps: boolean;
  preselectSafeFiles: boolean;
  quietNotifications: boolean;
  pauseScansWhileGaming: boolean;
  autoOptimize: boolean;
  autoOptimizeAtPercent: number;
}

export interface ProfileInfo {
  kind: ProfileKind;
  name: string;
  description: string;
  config: ProfileConfig;
  behaviours: string[];
}

export interface ProfilesResponse {
  active: ProfileKind;
  profiles: ProfileInfo[];
}

export type LogCategory =
  | "ramOptimization"
  | "process"
  | "cleanup"
  | "registry"
  | "exclusion"
  | "gameDetection"
  | "gameProtection"
  | "startup"
  | "service"
  | "settings"
  | "profile"
  | "system";

export type LogResult = "success" | "partial" | "failed" | "skipped" | "info";

export interface LogEntry {
  id: number;
  timestamp: string;
  category: LogCategory;
  action: string;
  target: string;
  result: LogResult;
  details?: string;
  error?: string;
}

export type Theme = "system" | "dark" | "light";
export type Style = "default" | "accent" | "liquidGlass" | "frostedGlass";
export type LowResourceMode = "auto" | "on" | "off";

export interface NotificationSettings {
  enabled: boolean;
  onScanComplete: boolean;
  onCleanupComplete: boolean;
  suppressWhileGaming: boolean;
}

export interface Settings {
  version: number;
  launchOnStartup: boolean;
  startMinimized: boolean;
  minimizeToTray: boolean;
  autoScanOnLaunch: boolean;
  automaticCleanup: boolean;
  theme: Theme;
  style: Style;
  animations: boolean;
  lowResourceMode: LowResourceMode;
  refreshIntervalSecs: number;
  protectedApps: string[];
  excludedDirs: string[];
  notifications: NotificationSettings;
  useRecycleBin: boolean;
  includeBrowserCaches: boolean;
  activeProfile: ProfileKind;
  customProfile: ProfileConfig;
}

export interface ProtectedPath {
  path: string;
  kind: "system" | "userData" | "game" | "gameData" | "launcher" | "security" | "driver" | "userExcluded" | "applicationData";
  reason: string;
}

export interface AppInfo {
  version: string;
  elevated: boolean;
  configDir: string;
  logsDir: string;
  registryBackupDir: string;
  lowEndDevice: boolean;
}

export type RegCategory =
  | "harmful"
  | "emptyKey"
  | "startupLeftover"
  | "appPath"
  | "openWith"
  | "uninstallLeftover"
  | "sharedDll"
  | "muiCache"
  | "compatStore";

export interface RegFinding {
  id: number;
  category: RegCategory;
  safety: Safety;
  title: string;
  location: string;
  valueName: string | null;
  data: string;
  reason: string;
  requiresAdmin: boolean;
}

export interface RegGroup {
  category: RegCategory;
  label: string;
  description: string;
  findings: RegFinding[];
}

export interface RegScan {
  scanId: number;
  finishedAt: string;
  durationMs: number;
  groups: RegGroup[];
  total: number;
  safe: number;
  optional: number;
  harmful: number;
  protectedSkipped: number;
  elevated: boolean;
}

export interface RegSkipped {
  location: string;
  reason: string;
}

export interface RegCleanReport {
  requested: number;
  removed: number;
  skipped: RegSkipped[];
  failed: number;
  backupId: string | null;
}

export interface RegBackup {
  id: string;
  createdAt: string;
  restoredAt: string | null;
  count: number;
  titles: string[];
  regFile: string;
}

export interface RegRestoreReport {
  restored: number;
  kept: number;
  failed: RegSkipped[];
}
