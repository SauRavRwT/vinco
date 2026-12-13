//! Real-time system statistics (RAM, CPU, disks, processes).

use std::time::{Duration, Instant};

use serde::Serialize;
use sysinfo::{Disks, ProcessesToUpdate, System};

use crate::process_manager::{self, ProcessCategory, ProcessInfo};
use crate::safety_manager::SafetyManager;
use crate::service_manager::{self, ServiceInfo};
use crate::winutil::PublisherCache;

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct MemoryStats {
    pub total: u64,
    pub used: u64,
    pub available: u64,
    pub percent: f32,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DiskStats {
    pub name: String,
    pub mount: String,
    pub total: u64,
    pub available: u64,
    pub used_percent: f32,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProcessSummary {
    pub total: usize,
    pub background: usize,
    pub user_apps: usize,
    pub protected: usize,
    pub running_games: Vec<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SystemStats {
    pub memory: MemoryStats,
    pub cpu_percent: f32,
    pub cpu_cores: usize,
    pub cpu_name: String,
    pub disks: Vec<DiskStats>,
    pub system_disk: Option<DiskStats>,
    pub processes: ProcessSummary,
    pub uptime_secs: u64,
    pub os_version: String,
    pub host_name: String,
    pub timestamp_ms: i64,
}

pub struct Monitor {
    pub sys: System,
    disks: Disks,
    disks_at: Instant,
    pub publishers: PublisherCache,
    services: Vec<ServiceInfo>,
    services_at: Option<Instant>,
    processes: Vec<ProcessInfo>,
    processes_at: Option<Instant>,
}

impl Monitor {
    pub fn new() -> Self {
        let mut sys = System::new().expect("system information is unavailable on this platform");
        sys.refresh_memory();
        sys.refresh_cpu_usage();
        Monitor {
            sys,
            disks: Disks::new_with_refreshed_list().unwrap_or_else(|_| Disks::new().expect("disk information unavailable")),
            disks_at: Instant::now(),
            publishers: PublisherCache::default(),
            services: Vec::new(),
            services_at: None,
            processes: Vec::new(),
            processes_at: None,
        }
    }

    pub fn memory(&mut self) -> MemoryStats {
        self.sys.refresh_memory();
        memory_from(&self.sys)
    }

    pub fn services(&mut self, max_age: Duration) -> &[ServiceInfo] {
        if self.services_at.is_none_or(|t| t.elapsed() > max_age) {
            self.services = service_manager::list_services();
            self.services_at = Some(Instant::now());
        }
        &self.services
    }

    /// Classified process list; refreshed when older than `max_age`.
    pub fn processes(&mut self, safety: &SafetyManager, max_age: Duration) -> Vec<ProcessInfo> {
        self.processes_ref(safety, max_age).to_vec()
    }

    fn processes_ref(&mut self, safety: &SafetyManager, max_age: Duration) -> &[ProcessInfo] {
        if self.processes_at.is_some_and(|t| t.elapsed() <= max_age) {
            return &self.processes;
        }
        let svc_map = service_manager::services_by_pid(self.services(Duration::from_secs(30)));
        self.sys.refresh_processes_specifics(ProcessesToUpdate::All, true, process_manager::refresh_kind());
        self.processes = process_manager::build_list(&self.sys, safety, &mut self.publishers, &svc_map);
        self.processes_at = Some(Instant::now());
        &self.processes
    }

    pub fn invalidate_processes(&mut self) {
        self.processes_at = None;
    }

    pub fn service_map(&mut self) -> std::collections::HashMap<u32, Vec<String>> {
        service_manager::services_by_pid(self.services(Duration::from_secs(30)))
    }

    /// Drop every cache. Called when the UI is unloaded; all of it is rebuilt on
    /// demand.
    pub fn release(&mut self) {
        *self = Monitor::new();
    }

    /// Live statistics. The process list is the expensive part, so it may be up
    /// to `process_age` old.
    pub fn stats(&mut self, safety: &SafetyManager, process_age: Duration) -> SystemStats {
        self.sys.refresh_memory();
        self.sys.refresh_cpu_usage();
        if self.disks_at.elapsed() > Duration::from_secs(10) {
            self.disks.refresh(true);
            self.disks_at = Instant::now();
        }
        let procs = self.processes_ref(safety, process_age);
        let mut running_games: Vec<String> = procs.iter().filter_map(|p| p.game_name.clone()).collect();
        running_games.sort();
        running_games.dedup();
        let summary = ProcessSummary {
            total: procs.len(),
            background: procs.iter().filter(|p| p.category == ProcessCategory::BackgroundApplication).count(),
            user_apps: procs.iter().filter(|p| p.category == ProcessCategory::UserApplication).count(),
            protected: procs.iter().filter(|p| p.protected).count(),
            running_games,
        };
        let sys_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()).to_lowercase();
        let disks: Vec<DiskStats> = self
            .disks
            .iter()
            .filter(|d| d.total_space() > 0)
            .map(|d| {
                let total = d.total_space();
                let avail = d.available_space();
                DiskStats {
                    name: d.name().to_string_lossy().to_string(),
                    mount: d.mount_point().to_string_lossy().to_string(),
                    total,
                    available: avail,
                    used_percent: if total > 0 { ((total - avail.min(total)) as f64 / total as f64 * 100.0) as f32 } else { 0.0 },
                }
            })
            .collect();
        let system_disk = disks.iter().find(|d| d.mount.to_lowercase().starts_with(&sys_drive)).cloned();
        SystemStats {
            memory: memory_from(&self.sys),
            cpu_percent: self.sys.global_cpu_usage().clamp(0.0, 100.0),
            cpu_cores: self.sys.cpus().len(),
            cpu_name: self.sys.cpus().first().map(|c| c.brand().trim().to_string()).unwrap_or_default(),
            disks,
            system_disk,
            processes: summary,
            uptime_secs: System::uptime().unwrap_or(0),
            os_version: System::long_os_version().unwrap_or_else(|_| "Windows".into()),
            host_name: System::host_name().unwrap_or_default(),
            timestamp_ms: chrono::Utc::now().timestamp_millis(),
        }
    }
}

impl Default for Monitor {
    fn default() -> Self {
        Self::new()
    }
}

pub fn memory_from(sys: &System) -> MemoryStats {
    let total = sys.total_memory();
    let available = sys.available_memory();
    let used = total.saturating_sub(available);
    MemoryStats { total, used, available, percent: if total > 0 { (used as f64 / total as f64 * 100.0) as f32 } else { 0.0 } }
}
