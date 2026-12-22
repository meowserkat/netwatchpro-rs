//! NetWatch Pro (Rust).  Core modules are platform neutral and unit-tested on any OS;
//! the Windows shell (window, tray, registry, Win32 sound) lives behind cfg(windows).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))] // Windows-only paths are unused on dev/test platforms

mod config;
mod engine;
mod gps;
mod json;
mod logging;
mod netutil;
mod paths;
mod ping;
mod sound;
mod submit;
mod timeutil;
mod zip;

#[cfg(any(windows, nwp_check))]
mod win32;
#[cfg(any(windows, nwp_check))]
mod ui;

use std::sync::Arc;

fn hostname() -> String {
    std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME"))
        .or_else(|_| std::fs::read_to_string("/etc/hostname").map(|s| s.trim().to_string()))
        .unwrap_or_else(|_| "unknown".into())
}

fn main() {
    #[cfg(any(windows, nwp_check))]
    if !ui::claim_single_instance() { return; }

    let paths = paths::init();
    let host = hostname();
    logging::init(&paths.log_dir, &host);
    // A panic on any thread must leave a trace: the Windows build has no console.
    std::panic::set_hook(Box::new(|info| { log_error!("PANIC: {}", info); }));

    let loaded = config::load(&paths.config_file, netutil::default_gateway);
    let cfg = loaded.cfg;
    let saved = if loaded.can_save { config::save(&paths.config_file, &cfg) } else { Ok(()) };
    logging::configure(cfg.log_to_file, cfg.log_to_syslog.then(|| (cfg.syslog_host.as_str(), cfg.syslog_port)), cfg.log_max_mb);
    if let Some(w) = loaded.warning { log_warn!("{}", w); }
    if let Err(e) = saved { log_error!("Could not write config.json: {}", e); }

    let engine = engine::Engine::new(&cfg, ping::system_pinger(), Arc::new(netutil::public_ip));
    engine.start();
    let gps = gps::GpsMonitor::new(&cfg);
    if cfg.gps_enabled { gps.start(&cfg); }

    #[cfg(any(windows, nwp_check))]
    ui::run(Arc::new(ui::App { cfg: std::sync::Mutex::new(cfg), engine, gps, hostname: host, cfg_on_disk: loaded.can_save.into() }));

    // Development builds on other platforms: `NetWatchPro --headless [seconds]` runs the engine and
    // prints the live log, which is handy for checking pings / GPS without the Windows UI.
    #[cfg(not(any(windows, nwp_check)))]
    {
        let secs = std::env::args().skip_while(|a| a != "--headless").nth(1).and_then(|s| s.parse::<u64>().ok()).unwrap_or(10);
        let mut seen = 0u64;
        for _ in 0..secs * 2 {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let (v, lines) = logging::mem_snapshot();
            if v != seen { for l in lines.iter().skip(lines.len().saturating_sub((v - seen) as usize)) { println!("{}", l); } seen = v; }
        }
        engine.stop(true);
        gps.stop(true);
    }
}
