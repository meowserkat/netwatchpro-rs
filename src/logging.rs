//! Logging: daily-rotated file (`netwatchpro.log` -> `netwatchpro_YYYY-MM-DD.log`),
//! optional UDP syslog, an in-memory ring for the Live Log tab, and log retention.

use crate::timeutil;
use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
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
    syslog: Option<Syslog>,
    config_no: u64, // tells a syslog lookup that settings changed while it was running
    mem: VecDeque<String>,
    version: u64,
}

struct Syslog {
    sock: UdpSocket,
    addr: Option<SocketAddr>,    // None until the server name resolves
    waiting: VecDeque<Vec<u8>>,  // messages logged before that
}

static LOGGER: OnceLock<Mutex<Inner>> = OnceLock::new();

fn lock() -> Option<std::sync::MutexGuard<'static, Inner>> {
    LOGGER.get().map(|m| m.lock().unwrap_or_else(|e| e.into_inner()))
}

pub fn init(dir: &Path, host: &str) {
    let _ = LOGGER.set(Mutex::new(Inner {
        dir: dir.to_path_buf(), host: host.to_string(), to_file: false, file: None, syslog: None, config_no: 0,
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
    g.config_no += 1;
    if let Some((host, port)) = syslog {
        let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else { return };
        let addr = host.parse::<Ipv4Addr>().ok().map(|ip| SocketAddr::from((ip, port)));
        g.syslog = Some(Syslog { sock, addr, waiting: VecDeque::new() });
        if addr.is_none() {
            let (host, no) = (host.to_string(), g.config_no);
            let _ = std::thread::Builder::new().name("syslog-dns".into()).spawn(move || resolve_syslog(&host, port, no));
        }
    }
}

/// Look the syslog server up in the background until it resolves.  DNS is often not available yet
/// when Windows has just started, and a slow lookup must not hold up logging or the UI.
fn resolve_syslog(host: &str, port: u16, config_no: u64) {
    loop {
        let addr = (host, port).to_socket_addrs().ok().and_then(|mut a| a.find(|a| a.is_ipv4()));
        {
            let Some(mut g) = lock() else { return };
            if g.config_no != config_no { return; }
            if let (Some(a), Some(s)) = (addr, g.syslog.as_mut()) {
                s.addr = Some(a);
                for m in std::mem::take(&mut s.waiting) { let _ = s.sock.send_to(&m, a); }
                return;
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(15));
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
    // One entry is one line: text that came from the network must not be able to forge entries.
    let msg: String = msg.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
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
        if let Some((f, _)) = g.file.as_mut() { let _ = f.write_all((line + "\n").as_bytes()); }
    }
    if g.syslog.is_some() {
        let m = format!("<{}>NetWatchPro[{}]: {} [{}] {}", 8 + level.syslog_sev(), g.host, now.full(), level.name(), msg).into_bytes();
        if let Some(s) = g.syslog.as_mut() {
            match s.addr {
                Some(a) => { let _ = s.sock.send_to(&m, a); }
                None => { if s.waiting.len() >= 200 { s.waiting.pop_front(); } s.waiting.push_back(m); }
            }
        }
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
            // Only our own files: ordinary users can write here, and this may run with higher rights.
            let ours = p.file_name().is_some_and(|n| n.to_string_lossy().to_ascii_lowercase().starts_with("netwatchpro"));
            if ours && p.extension().map(|x| x.eq_ignore_ascii_case("log")).unwrap_or(false) {
                if let Ok(md) = e.metadata() {
                    if e.file_type().is_ok_and(|t| t.is_file()) { v.push((p, md.len(), md.modified().unwrap_or(std::time::UNIX_EPOCH))); }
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
/// The live file (`netwatchpro.log`) is open for writing, so it is never deleted; it is rotated daily.
pub fn purge(dir: &Path, max_mb: u32) {
    let cutoff = std::time::SystemTime::now() - std::time::Duration::from_secs(RETENTION_DAYS * 86_400);
    let max_bytes = if max_mb == 0 { u64::MAX } else { max_mb as u64 * 1_048_576 };
    let mut files = log_files(dir);
    files.sort_by_key(|f| f.2);
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    let newest = files.last().map(|f| f.0.clone());
    for (p, size, modified) in files {
        if p.file_name().is_some_and(|n| n == BASE_NAME) { continue; }
        let too_big = total > max_bytes && Some(&p) != newest.as_ref();
        if (modified < cutoff || too_big) && std::fs::remove_file(&p).is_ok() { total -= size; }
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
        log(Level::Info, "fake\r\n2026-01-01 [ERROR] forged");
        // Other tests log to the same global logger, so look for our lines and never count them all.
        let text = std::fs::read_to_string(dir.join(BASE_NAME)).unwrap();
        assert!(!text.lines().any(|l| l.starts_with("2026-01-01")), "forged entry");
        assert!(text.lines().any(|l| l.contains("fake") && l.ends_with("forged")));
        // retention: old archives go; the live file and other programs' files stay
        configure(false, None, 50); // or other tests' lines would refresh the live file's date
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(40 * 86_400);
        std::fs::write(dir.join("other.log"), "x").unwrap();
        for n in [BASE_NAME, "other.log", "netwatchpro_2026-01-04.log"] { OpenOptions::new().write(true).open(dir.join(n)).unwrap().set_modified(old).unwrap(); }
        purge(&dir, 50);
        assert!(dir.join(BASE_NAME).exists() && dir.join("other.log").exists() && !dir.join("netwatchpro_2026-01-04.log").exists());
        // syslog by name: resolved in the background, messages logged meanwhile are delivered
        let rx = UdpSocket::bind("127.0.0.1:0").unwrap();
        rx.set_read_timeout(Some(std::time::Duration::from_millis(100))).unwrap();
        configure(false, Some(("localhost", rx.local_addr().unwrap().port())), 50);
        // Tests running alongside can log thousands of lines here and UDP then drops some: resend.
        let mut b = [0u8; 300];
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let sent = loop {
            assert!(std::time::Instant::now() < deadline, "nothing reached the syslog server");
            log(Level::Warn, "to syslog");
            let found = std::iter::from_fn(|| rx.recv(&mut b).ok().map(|n| String::from_utf8_lossy(&b[..n]).into_owned()))
                .take(1000).find(|m| m.contains("to syslog"));
            if let Some(m) = found { break m; }
        };
        assert!(sent.starts_with("<12>NetWatchPro[TESTPC]: "));
        assert_eq!(recent_logs(&dir).len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }
}
