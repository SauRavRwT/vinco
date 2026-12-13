import { invoke } from "@tauri-apps/api/core";
import type {
  AppInfo,
  CandidateRef,
  CleanupReport,
  CloseRequest,
  CloseResult,
  DashboardData,
  GamesResponse,
  ItemPage,
  LogCategory,
  LogEntry,
  OptimizationReport,
  ProcessInfo,
  ProfileConfig,
  ProfileKind,
  ProfilesResponse,
  ProtectedPath,
  RamAnalysis,
  RegBackup,
  RegCleanReport,
  RegRestoreReport,
  RegScan,
  Safety,
  ScanSummary,
  SelfStartupStatus,
  ServiceInfo,
  Settings,
  StartupEntry,
  SystemStats,
} from "./types";

/** Typed wrappers around the Rust commands. All system work happens in Rust. */
export const api = {
  dashboard: () => invoke<DashboardData>("get_dashboard"),
  systemStats: () => invoke<SystemStats>("get_system_stats"),

  processes: (forceRefresh = false) => invoke<ProcessInfo[]>("get_processes", { forceRefresh }),
  services: () => invoke<ServiceInfo[]>("get_services"),
  closeProcesses: (requests: CloseRequest[], force: boolean) =>
    invoke<CloseResult[]>("close_processes", { requests, force, confirmed: true }),
  setProcessExclusion: (name: string, excluded: boolean) => invoke<Settings>("set_process_exclusion", { name, excluded }),

  ramAnalysis: () => invoke<RamAnalysis>("get_ram_analysis"),
  optimizeRam: (graceful: CloseRequest[], endWindowless: CloseRequest[]) =>
    invoke<OptimizationReport>("optimize_ram", { graceful, endWindowless, confirmed: true }),

  games: () => invoke<GamesResponse>("get_games"),
  scanGames: () => invoke<GamesResponse>("scan_games"),
  setGameProtection: (id: string, isProtected: boolean) =>
    invoke<GamesResponse>("set_game_protection", { id, protected: isProtected, confirmed: true }),
  addManualGame: (name: string, installDir: string) => invoke<GamesResponse>("add_manual_game", { name, installDir }),
  removeManualGame: (id: string) => invoke<GamesResponse>("remove_manual_game", { id, confirmed: true }),
  computeGameSize: (id: string) => invoke<number>("compute_game_size", { id }),
  protectedPaths: () => invoke<ProtectedPath[]>("get_protected_paths"),

  startScan: () => invoke<ScanSummary>("start_junk_scan"),
  scanSummary: () => invoke<ScanSummary | null>("get_scan_summary"),
  scanItems: (query: { locationKey?: string; safety?: Safety; search?: string; offset: number; limit: number }) =>
    invoke<ItemPage>("get_scan_items", { query }),
  candidateIds: (safety?: Safety, locationKey?: string) => invoke<CandidateRef[]>("get_candidate_ids", { safety, locationKey }),
  cleanJunk: (scanId: number, ids: number[], approveYellow: boolean) =>
    invoke<CleanupReport>("clean_junk", { request: { scanId, ids, approveYellow }, confirmed: true }),
  cancel: () => invoke<void>("cancel_operation"),

  scanRegistry: () => invoke<RegScan>("scan_registry"),
  registryScan: () => invoke<RegScan | null>("get_registry_scan"),
  cleanRegistry: (scanId: number, ids: number[], approveYellow: boolean) =>
    invoke<RegCleanReport>("clean_registry", { request: { scanId, ids, approveYellow }, confirmed: true }),
  registryBackups: () => invoke<RegBackup[]>("get_registry_backups"),
  restoreRegistryBackup: (id: string) => invoke<RegRestoreReport>("restore_registry_backup", { id, confirmed: true }),

  accentPalette: () => invoke<string[]>("get_accent_palette"),
  windowAppearance: (dark: boolean | null, backdrop: boolean) => invoke<void>("set_window_appearance", { dark, backdrop }),
  uiReady: () => invoke<void>("ui_ready"),

  startupEntries: () => invoke<StartupEntry[]>("get_startup_entries"),
  setStartupEntry: (id: string, enabled: boolean) => invoke<StartupEntry>("set_startup_entry", { id, enabled }),
  selfStartup: () => invoke<SelfStartupStatus>("get_self_startup"),
  setSelfStartup: (enabled: boolean, minimized: boolean) => invoke<SelfStartupStatus>("set_self_startup", { enabled, minimized }),

  profiles: () => invoke<ProfilesResponse>("get_profiles"),
  setProfile: (kind: ProfileKind) => invoke<ProfilesResponse>("set_profile", { kind }),
  updateCustomProfile: (config: ProfileConfig) => invoke<ProfilesResponse>("update_custom_profile", { config }),

  logs: (limit = 500, category?: LogCategory) => invoke<LogEntry[]>("get_logs", { limit, category }),
  clearLogs: () => invoke<void>("clear_logs", { confirmed: true }),

  settings: () => invoke<Settings>("get_settings"),
  updateSettings: (settings: Settings) => invoke<Settings>("update_settings", { settings }),
  restoreDefaults: () => invoke<Settings>("restore_default_settings", { confirmed: true }),
  appInfo: () => invoke<AppInfo>("get_app_info"),
  restartAsAdmin: () => invoke<void>("restart_as_admin"),
};

export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return "Something went wrong";
}
