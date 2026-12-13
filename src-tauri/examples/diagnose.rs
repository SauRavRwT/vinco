//! Read-only diagnostics: `cargo run --example diagnose`
//! Prints detected games, a junk-scan summary and process classification
//! counts. Nothing is deleted, closed or changed.

use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use vinco_lib::junk_scanner::{self, ScanOptions};
use vinco_lib::paths::{redact, KnownDirs};
use vinco_lib::safety_manager::{SafetyConfig, SafetyManager};
use vinco_lib::registry_cleaner::{self, Roots};
use vinco_lib::{game_detector, startup_manager, system_monitor};

fn main() {
    let k = KnownDirs::detect();
    let det = game_detector::detect_all();
    println!("== Games ({}) ==", det.games.len());
    for g in &det.games {
        println!("  [{}] {} -> {} | anti-cheat: {:?}", g.launcher_name, g.name, redact(&g.install_dir), g.anti_cheat);
    }
    println!("== Launchers ({}) ==", det.launchers.len());
    for l in &det.launchers {
        println!("  {} -> {:?}", l.name, l.install_dir.as_deref().map(redact));
    }
    for w in &det.warnings {
        println!("  warning: {w}");
    }

    let mut cfg = SafetyConfig::for_system(&k);
    cfg.game_dirs = det
        .games
        .iter()
        .map(|g| vinco_lib::safety_manager::GameDirRule { game_id: g.id.clone(), game_name: g.name.clone(), dir: g.install_dir.clone(), protected: true })
        .collect();
    let safety = SafetyManager::new(cfg);

    let r = junk_scanner::scan(1, &safety, &ScanOptions { include_browser_caches: true, include_special: true }, &AtomicBool::new(false), &|_| {});
    let t = &r.summary.totals;
    println!("== Junk scan: {} items in {} ms ==", t.count, r.summary.duration_ms);
    println!("  GREEN {} ({} MB) | YELLOW {} ({} MB) | RED {}", t.green, t.green_bytes >> 20, t.yellow, t.yellow_bytes >> 20, t.red);
    for g in &r.summary.groups {
        println!("  {:<45} {:>6} items {:>7} MB  G{} Y{} R{}{}", g.label, g.count, g.bytes >> 20, g.green, g.yellow, g.red, if g.accessible { "" } else { "  (no access)" });
    }
    for e in &r.summary.errors {
        println!("  note: {e}");
    }

    let mut mon = system_monitor::Monitor::new();
    std::thread::sleep(Duration::from_millis(300));
    let stats = mon.stats(&safety, Duration::ZERO);
    println!("== System ==");
    println!("  RAM {:.1}% of {} MB | CPU {:.1}% | {} processes", stats.memory.percent, stats.memory.total >> 20, stats.cpu_percent, stats.processes.total);
    let procs = mon.processes(&safety, Duration::ZERO);
    let mut by_cat: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for p in &procs {
        let e = by_cat.entry(p.category_label.clone()).or_default();
        e.0 += 1;
        if p.protected {
            e.1 += 1;
        }
    }
    for (c, (n, prot)) in by_cat {
        println!("  {c:<24} {n:>4} ({prot} protected)");
    }
    let reg = registry_cleaner::scan(1, &Roots::system(), &safety, vinco_lib::winutil::is_elevated());
    println!("== Registry scan: {} entries in {} ms ({} safe, {} optional, {} protected entries skipped) ==", reg.total, reg.duration_ms, reg.safe, reg.optional, reg.protected_skipped);
    for g in &reg.groups {
        println!("  {} ({})", g.label, g.findings.len());
        for f in g.findings.iter().take(12) {
            println!("    {:?}{} {} | {} {} | {} | {}", f.safety, if f.requires_admin { " [admin]" } else { "" }, f.title, f.location, f.value_name.as_deref().unwrap_or(""), f.data, f.reason);
        }
    }

    let st = startup_manager::list_entries();
    println!("== Startup entries: {} ({} enabled, {} protected) ==", st.len(), st.iter().filter(|e| e.enabled).count(), st.iter().filter(|e| !e.eligible).count());
}
