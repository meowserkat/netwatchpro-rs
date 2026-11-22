//! Logging: daily-rotated file (`netwatchpro.log` -> `netwatchpro_YYYY-MM-DD.log`),
//! optional UDP syslog, an in-memory ring for the Live Log tab, and log retention.

use crate::timeutil;
use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::net::{ToSocketAddrs, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Level { Debug, Info, Warn, Error }
impl Level {
    fn name(self) -> &'static str { match self { Level::Debug => "DEBUG", Level::Info => "INFO", Level::Warn => "WARNING", Level::Error => "ERROR" } }
    fn syslog_sev(self) -> u8 { match self { Level::Debug => 7, Level::Info => 6, Level::Warn => 4, Level::Error => 3 } }
}

pub const RETENTION_DAYS: u64 = 30;
const MEM_MAX: usize = 500;
const BASE_NAME: &str = "netwatchpro.log";

struct Inner {
    dir: PathBuf,
    host: String,
    to_file: bool,
    file: Option<(File, String)>, // handle + the date (YYYY-MM-DD) its first line was written
    syslog: Option<(UdpSocket, std::net::SocketAddr)>,
    mem: VecDeque<String>,
    version: u64,
}

static LOGGER: OnceLock<Mutex<Inner>> = OnceLock::new();

fn lock() -> Option<std::sync::MutexGuard<'static, Inner>> {
    LOGGER.get().map(|m| m.lock().unwrap_or_else(|e| e.into_inner()))
}

pub fn init(dir: &Path, host: &str) {
    let _ = LOGGER.set(Mutex::new(Inner {
        dir: dir.to_path_buf(), host: host.to_string(), to_file: false, file: None, syslog: None,
        mem: VecDeque::new(), version: 0,
    }));
}

/// (Re)apply logging settings.  The old file handle / syslog socket are dropped first (closed).
pub fn configure(to_file: bool, syslog: Option<(&str, u16)>, max_mb: u32) {
    let Some(mut g) = lock() else { return };
    g.file = None;
    g.syslog = None;
    g.to_file = to_file;
    if to_file {
        let dir = g.dir.clone();
        rotate_stale_base(&dir);
        purge(&dir, max_mb);
    }
    if let Some((host, port)) = syslog {
        if let Ok(mut addrs) = (host, port).to_socket_addrs() {
            if let Some(a) = addrs.find(|a| a.is_ipv4()) {
                if let Ok(s) = UdpSocket::bind("0.0.0.0:0") { g.syslog = Some((s, a)); }
            }
        }
    }
}

/// If the base file was last written on an earlier day (app was closed over midnight),
/// give it its dated name now so today's entries start a fresh file.
fn rotate_stale_base(dir: &Path) {
    let base = dir.join(BASE_NAME);
    if let Ok(md) = std::fs::metadata(&base) {
        if md.len() == 0 { return; }
        if let Ok(mt) = md.modified().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))) {
            let day = timeutil::local_from_unix(mt.as_secs() as i64).ymd();
            if day != timeutil::local_now().ymd() { let _ = archive(&base, dir, &day); }
        }
    }
}

fn archive(base: &Path, dir: &Path, day: &str) -> std::io::Result<()> {
    let mut dest = dir.join(format!("netwatchpro_{}.log", day));
    let mut n = 1;
    while dest.exists() { dest = dir.join(format!("netwatchpro_{}_{}.log", day, n)); n += 1; }
    std::fs::rename(base, dest)
}

pub fn log(level: Level, msg: &str) {
    let Some(mut g) = lock() else { return };
    let now = timeutil::local_now();
    let line = format!("{} [{}] [{}] {}", now.full(), g.host, level.name(), msg);
    g.mem.push_back(line.clone());
    while g.mem.len() > MEM_MAX { g.mem.pop_front(); }
    g.version += 1;

    if g.to_file {
        let today = now.ymd();
        let rotate = matches!(&g.file, Some((_, d)) if *d != today);
        if rotate {
            let (old_day, dir) = (g.file.as_ref().map(|(_, d)| d.clone()).unwrap_or_default(), g.dir.clone());
            g.file = None; // close before rename (required on Windows)
            let _ = archive(&dir.join(BASE_NAME), &dir, &old_day);
        }
        if g.file.is_none() {
            let p = g.dir.join(BASE_NAME);
            if let Ok(f) = OpenOptions::new().create(true).append(true).open(&p) { g.file = Some((f, today)); }
        }
        if let Some((f, _)) = g.file.as_mut() { let _ = writeln!(f, "{}", line); }
    }
    if let Some((sock, addr)) = &g.syslog {
        let m = format!("<{}>NetWatchPro[{}]: {} [{}] {}", 8 + level.syslog_sev(), g.host, now.full(), level.name(), msg);
        let _ = sock.send_to(m.as_bytes(), addr);
    }
}

pub fn mem_snapshot() -> (u64, Vec<String>) {
    match lock() { Some(g) => (g.version, g.mem.iter().cloned().collect()), None => (0, vec![]) }
}
pub fn mem_version() -> u64 { lock().map(|g| g.version).unwrap_or(0) }

#[macro_export]
macro_rules! log_debug { ($($a:tt)*) => { $crate::logging::log($crate::logging::Level::Debug, &format!($($a)*)) } }
#[macro_export]
macro_rules! log_info  { ($($a:tt)*) => { $crate::logging::log($crate::logging::Level::Info,  &format!($($a)*)) } }
#[macro_export]
macro_rules! log_warn  { ($($a:tt)*) => { $crate::logging::log($crate::logging::Level::Warn,  &format!($($a)*)) } }
#[macro_export]
macro_rules! log_error { ($($a:tt)*) => { $crate::logging::log($crate::logging::Level::Error, &format!($($a)*)) } }

// ── Retention ────────────────────────────────────────────────────────────────

fn log_files(dir: &Path) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
    let mut v = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().map(|x| x.eq_ignore_ascii_case("log")).unwrap_or(false) {
                if let Ok(md) = e.metadata() {
                    if md.is_file() { v.push((p, md.len(), md.modified().unwrap_or(std::time::UNIX_EPOCH))); }
                }
            }
        }
    }
    v
}

pub fn dir_bytes(dir: &Path) -> u64 { log_files(dir).iter().map(|f| f.1).sum() }

pub fn fmt_bytes(b: u64) -> String {
    if b < 1024 { format!("{} B", b) } else if b < 1_048_576 { format!("{:.1} KB", b as f64 / 1024.0) }
    else { format!("{:.1} MB", b as f64 / 1_048_576.0) }
}

/// Delete logs older than the retention window, then oldest-first until under `max_mb`.
/// The live file (`netwatchpro.log`) is only removed by the size rule when nothing else is left to delete.
pub fn purge(dir: &Path, max_mb: u32) {
    let cutoff = std::time::SystemTime::now() - std::time::Duration::from_secs(RETENTION_DAYS * 86_400);
    for (p, _, mt) in log_files(dir) {
        if mt < cutoff { let _ = std::fs::remove_file(p); }
    }
    if max_mb == 0 { return; }
    let max_bytes = max_mb as u64 * 1_048_576;
    let mut files = log_files(dir);
    files.sort_by_key(|f| f.2);
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    while total > max_bytes && files.len() > 1 {
        let (p, sz, _) = files.remove(0);
        if std::fs::remove_file(&p).is_ok() { total -= sz; } else { break; }
    }
}

/// Log files for Submit Logs: modified in the last 48 h, or all of them on a fresh install.
pub fn recent_logs(dir: &Path) -> Vec<PathBuf> {
    let mut all = log_files(dir);
    all.sort_by(|a, b| a.0.cmp(&b.0));
    let cutoff = std::time::SystemTime::now() - std::time::Duration::from_secs(48 * 3600);
    let recent: Vec<_> = all.iter().filter(|f| f.2 >= cutoff).map(|f| f.0.clone()).collect();
    if recent.is_empty() { all.into_iter().map(|f| f.0).collect() } else { recent }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn purge_and_rotate() {
        let dir = std::env::temp_dir().join(format!("nwp_log_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..4 {
            let p = dir.join(format!("netwatchpro_2026-01-0{}.log", i + 1));
            std::fs::write(&p, vec![b'x'; 600_000]).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        purge(&dir, 1); // 4 x 0.6 MB -> must shrink to <= 1 MB (1 file)
        assert!(dir.join("netwatchpro_2026-01-04.log").exists(), "newest kept");
        assert_eq!(log_files(&dir).len(), 1);
        // dated-rotation of the live file
        std::fs::write(dir.join(BASE_NAME), "a").unwrap();
        archive(&dir.join(BASE_NAME), &dir, "2026-01-04").unwrap();
        assert!(dir.join("netwatchpro_2026-01-04_1.log").exists());
        // logger end-to-end
        init(&dir, "TESTPC");
        configure(true, None, 50);
        log(Level::Info, "hello");
        log(Level::Error, "boom");
        let text = std::fs::read_to_string(dir.join(BASE_NAME)).unwrap();
        assert!(text.contains("[TESTPC] [INFO] hello") && text.contains("[ERROR] boom"));
        assert_eq!(mem_snapshot().1.len(), 2);
        assert_eq!(recent_logs(&dir).len(), 3);
        std::fs::remove_dir_all(&dir).ok();
    }
}
