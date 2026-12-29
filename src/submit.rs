//! Submit Logs: build a zip (system info + recent logs), then copy it to a UNC share and/or
//! e-mail it.  The system-info report is written straight into the archive and never left on
//! disk as a loose file (it contains serial numbers, MACs and ipconfig output).

use crate::config::LogSubmit;
use crate::json::Value;
use crate::timeutil;
use std::path::{Path, PathBuf};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Default, Debug, Clone)]
pub struct Nic { pub name: String, pub mac: String, pub conn: String }
#[derive(Default, Debug, Clone)]
pub struct Disk { pub id: String, pub size: u64, pub free: u64 }
#[derive(Default, Debug, Clone)]
pub struct SysInfo {
    pub os: Option<String>, pub version: Option<String>, pub build: Option<String>, pub cpu: Option<String>,
    pub cores: Option<u64>, pub logical: Option<u64>, pub load: Option<u64>,
    pub total_kb: Option<u64>, pub free_kb: Option<u64>,
    pub serial: Option<String>, pub model: Option<String>, pub manufacturer: Option<String>,
    pub nics: Vec<Nic>, pub disks: Vec<Disk>,
}

// One PowerShell call (wmic.exe is not installed by default on Windows 11 24H2+).
pub const PS_SYSINFO: &str = r#"
$ErrorActionPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$o = Get-CimInstance Win32_OperatingSystem
$c = Get-CimInstance Win32_Processor | Select-Object -First 1
$b = Get-CimInstance Win32_BIOS
$s = Get-CimInstance Win32_ComputerSystem
$n = @(Get-CimInstance Win32_NetworkAdapter -Filter 'NetEnabled=TRUE' | ForEach-Object {
    [pscustomobject]@{ name=$_.Name; mac=$_.MACAddress; conn=$_.NetConnectionID } })
$d = @(Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=3' | ForEach-Object {
    [pscustomobject]@{ id=$_.DeviceID; size=$_.Size; free=$_.FreeSpace } })
[pscustomobject]@{
    os=$o.Caption; version=$o.Version; build=$o.BuildNumber
    free_kb=$o.FreePhysicalMemory; total_kb=$o.TotalVisibleMemorySize
    cpu=$c.Name; cores=$c.NumberOfCores; logical=$c.NumberOfLogicalProcessors; load=$c.LoadPercentage
    serial=$b.SerialNumber; model=$s.Model; manufacturer=$s.Manufacturer
    nics=$n; disks=$d
} | ConvertTo-Json -Compress -Depth 4
"#;

fn vs(v: &Value, k: &str) -> Option<String> {
    match v.get(k)? { Value::Str(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
                      Value::Num(n) => Some(format!("{}", *n as i64)), _ => None }
}
fn vn(v: &Value, k: &str) -> Option<u64> { v.get(k).and_then(|x| x.as_f64()).filter(|n| *n >= 0.0).map(|n| n as u64) }
/// PowerShell 5.1 unrolls single-element arrays into a bare object.
fn as_list(v: Option<&Value>) -> Vec<&Value> {
    match v { Some(Value::Arr(a)) => a.iter().collect(), Some(o @ Value::Obj(_)) => vec![o], _ => vec![] }
}

impl SysInfo {
    pub fn merge_powershell(&mut self, json_text: &str) {
        let Ok(v) = crate::json::parse(json_text.trim()) else { return };
        if !v.is_obj() { return; }
        macro_rules! s { ($f:ident, $k:expr) => { if let Some(x) = vs(&v, $k) { self.$f = Some(x); } } }
        macro_rules! n { ($f:ident, $k:expr) => { if let Some(x) = vn(&v, $k) { self.$f = Some(x); } } }
        s!(os, "os"); s!(version, "version"); s!(build, "build"); s!(cpu, "cpu"); s!(serial, "serial");
        s!(model, "model"); s!(manufacturer, "manufacturer");
        n!(cores, "cores"); n!(logical, "logical"); n!(load, "load"); n!(total_kb, "total_kb"); n!(free_kb, "free_kb");
        let nics: Vec<Nic> = as_list(v.get("nics")).into_iter().map(|n| Nic {
            name: vs(n, "name").unwrap_or_default(), mac: vs(n, "mac").unwrap_or_default(), conn: vs(n, "conn").unwrap_or_default() }).collect();
        if !nics.is_empty() { self.nics = nics; }
        let disks: Vec<Disk> = as_list(v.get("disks")).into_iter().map(|d| Disk {
            id: vs(d, "id").unwrap_or_default(), size: vn(d, "size").unwrap_or(0), free: vn(d, "free").unwrap_or(0) }).collect();
        if !disks.is_empty() { self.disks = disks; }
    }

    pub fn format(&self, hostname: &str, when: &timeutil::Dt) -> String {
        let g = |o: &Option<String>| o.clone().unwrap_or_else(|| "(unavailable)".into());
        let q = |o: Option<u64>| o.map(|n| n.to_string()).unwrap_or_else(|| "?".into());
        let mut l: Vec<String> = vec![
            "=".repeat(60), "NetWatch Pro – System Information Report".into(), format!("Generated: {}", when.full()),
            format!("App version: {}", VERSION), "=".repeat(60),
            format!("Hostname:          {}", hostname), format!("OS:                {}", g(&self.os)),
            format!("OS Version:        {} (Build {})", g(&self.version), self.build.clone().unwrap_or_else(|| "?".into())),
            format!("CPU:               {}", g(&self.cpu)),
            format!("CPU Cores/Threads: {} cores / {} logical", q(self.cores), q(self.logical)),
        ];
        if let Some(ld) = self.load { l.push(format!("CPU Load:          {}%", ld)); }
        match (self.total_kb, self.free_kb) {
            (Some(t), Some(f)) if t > 0 => {
                let used = t.saturating_sub(f);
                l.push(format!("RAM Total:         {:.1} GB", (t / 1024) as f64 / 1024.0));
                l.push(format!("RAM Used:          {:.1} GB  ({}%)", (used / 1024) as f64 / 1024.0, (used as f64 * 100.0 / t as f64).round() as u64));
            }
            _ => l.push("RAM:               (unavailable)".into()),
        }
        l.push("Storage:".into());
        let gib = 1_073_741_824f64;
        let mut shown = false;
        for d in &self.disks {
            if d.size > 0 {
                let used = d.size.saturating_sub(d.free);
                l.push(format!("  {}  {:.1} / {:.1} GB  ({}% used)", if d.id.is_empty() { "?" } else { &d.id },
                               used as f64 / gib, d.size as f64 / gib, (used as f64 * 100.0 / d.size as f64).round() as u64));
                shown = true;
            }
        }
        if !shown { l.push("  (unavailable)".into()); }
        if let Some(s) = &self.serial { l.push(format!("Serial Number:     {}", s)); }
        if self.model.is_some() || self.manufacturer.is_some() {
            l.push(format!("System Model:      {} {}", self.manufacturer.clone().unwrap_or_default(), self.model.clone().unwrap_or_default()).trim_end().to_string());
        }
        l.push("Network Adapters:".into());
        if self.nics.is_empty() { l.push("  (unavailable)".into()); }
        for n in &self.nics {
            let f = |s: &str, d: &str| if s.is_empty() { d.to_string() } else { s.to_string() };
            l.push(format!("  [{}] {}  MAC: {}", f(&n.conn, "-"), f(&n.name, "?"), f(&n.mac, "?")));
        }
        l.join("\n")
    }
}

#[cfg(any(windows, nwp_check))]
fn native_baseline() -> SysInfo {
    use crate::win32::*;
    let mut si = SysInfo { os: Some("Windows".into()), cpu: std::env::var("PROCESSOR_IDENTIFIER").ok(),
                           logical: std::thread::available_parallelism().ok().map(|n| n.get() as u64), ..Default::default() };
    unsafe {
        let mut ms: MEMORYSTATUSEX = std::mem::zeroed();
        ms.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut ms) != 0 { si.total_kb = Some(ms.ullTotalPhys / 1024); si.free_kb = Some(ms.ullAvailPhys / 1024); }
        for letter in b'C'..=b'Z' {
            let root = wide(&format!("{}:\\", letter as char));
            if GetDriveTypeW(root.as_ptr()) == 3 {
                let (mut _avail, mut total, mut free) = (0u64, 0u64, 0u64);
                if GetDiskFreeSpaceExW(root.as_ptr(), &mut _avail, &mut total, &mut free) != 0 {
                    si.disks.push(Disk { id: format!("{}:", letter as char), size: total, free });
                }
            }
        }
    }
    si
}
#[cfg(not(any(windows, nwp_check)))]
fn native_baseline() -> SysInfo {
    SysInfo { os: Some(std::env::consts::OS.into()), logical: std::thread::available_parallelism().ok().map(|n| n.get() as u64), ..Default::default() }
}

pub fn collect_sysinfo(hostname: &str) -> String {
    #[allow(unused_mut)]
    let mut si = native_baseline();
    #[cfg(windows)]
    {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let ps = Path::new(&root).join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe");
        let mut c = std::process::Command::new(ps);
        c.args(["-NoProfile", "-NonInteractive", "-Command", PS_SYSINFO]);
        if let Some(out) = crate::netutil::run_capture(c, 45) { si.merge_powershell(&out); }
    }
    let mut text = si.format(hostname, &timeutil::local_now());
    #[cfg(windows)]
    {
        let mut c = std::process::Command::new(crate::netutil::sys32("ipconfig.exe")); c.arg("/all");
        let ip = crate::netutil::run_capture(c, 15).map(|s| s.trim_end().to_string()).unwrap_or_else(|| "  (unavailable)".into());
        text.push_str(&format!("\nIP Configuration:\n{}\n{}", ip, "=".repeat(60)));
    }
    #[cfg(not(windows))]
    { text.push_str(&format!("\n{}", "=".repeat(60))); }
    text
}

pub fn safe_name(s: &str) -> String { s.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' }).collect() }

/// Build the bundle zip in `log_dir`.  Old bundles (> 7 days) are removed first.
pub fn build_log_bundle(log_dir: &Path, hostname: &str) -> Result<PathBuf, String> {
    let now = timeutil::local_now();
    let zip_path = log_dir.join(format!("NetWatchPro_{}_{}.zip", safe_name(hostname), now.stamp()));
    if let Ok(rd) = std::fs::read_dir(log_dir) {
        let week = std::time::SystemTime::now() - std::time::Duration::from_secs(7 * 86_400);
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("NetWatchPro_") && n.ends_with(".zip") {
                if e.metadata().and_then(|m| m.modified()).map(|m| m < week).unwrap_or(false) { let _ = std::fs::remove_file(e.path()); }
            }
        }
    }
    let sysinfo = collect_sysinfo(hostname);
    let result = (|| -> std::io::Result<()> {
        let f = std::io::BufWriter::new(std::fs::File::create(&zip_path)?);
        let mut z = crate::zip::ZipWriter::new(f);
        z.add("sysinfo.txt", sysinfo.as_bytes(), &now)?;
        for p in crate::logging::recent_logs(log_dir) {
            if let (Ok(data), Some(name)) = (std::fs::read(&p), p.file_name()) {
                z.add(&format!("logs/{}", name.to_string_lossy()), &data, &now)?;
            }
        }
        z.finish()?;
        Ok(())
    })();
    match result {
        Ok(()) => Ok(zip_path),
        Err(e) => { let _ = std::fs::remove_file(&zip_path); Err(e.to_string()) }
    }
}

pub fn submit_to_unc(zip: &Path, unc: &str) -> Result<String, String> {
    let dir = Path::new(unc);
    if !dir.is_absolute() { return Err(format!("unc_path must be an absolute or UNC path: {}", unc)); }
    if !dir.is_dir() { return Err(format!("UNC path not reachable: {}", unc)); }
    let dest = dir.join(zip.file_name().ok_or("bad zip name")?);
    std::fs::copy(zip, &dest).map_err(|e| e.to_string())?;
    Ok(format!("Copied to: {}", dest.display()))
}

/// Strip CR/LF so a config value can never inject extra mail headers.
pub fn clean_hdr(s: &str) -> String { s.split(|c| c == '\r' || c == '\n').map(str::trim).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ") }

pub fn split_recipients(s: &str) -> Vec<String> {
    clean_hdr(s).split(|c| c == ',' || c == ';').map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect()
}

/// Validation shared by the real sender and the tests: never send credentials without TLS.
pub fn smtp_preflight(ls: &LogSubmit) -> Result<(), String> {
    if clean_hdr(&ls.smtp_host).is_empty() || split_recipients(&ls.smtp_to).is_empty() {
        return Err("smtp_host and smtp_to must be set in config.json log_submit section".into());
    }
    let encrypted = ls.smtp_tls || ls.smtp_port == 465;
    if !ls.smtp_user.is_empty() && !ls.smtp_password.is_empty() && !encrypted {
        return Err("Refusing to send SMTP credentials without TLS (set smtp_tls to true or use port 465)".into());
    }
    Ok(())
}

#[cfg(feature = "tls")]
pub fn submit_via_email(zip: &Path, ls: &LogSubmit, hostname: &str) -> Result<String, String> {
    use lettre::message::{header::ContentType, Attachment, Mailbox, MultiPart, SinglePart};
    use lettre::transport::smtp::authentication::Credentials;
    use lettre::transport::smtp::client::{Tls, TlsParameters};
    use lettre::{Message, SmtpTransport, Transport};

    smtp_preflight(ls)?;
    let host = clean_hdr(&ls.smtp_host);
    let rcpts = split_recipients(&ls.smtp_to);
    let frm = { let f = clean_hdr(&ls.smtp_from); if f.is_empty() { clean_hdr(&ls.smtp_user) } else { f } };
    let from: Mailbox = frm.parse().map_err(|e| format!("bad smtp_from {:?}: {}", frm, e))?;
    let when = timeutil::local_now().full();
    let mut mb = Message::builder().from(from)
        .subject(clean_hdr(&format!("NetWatch Pro Log Bundle – {} – {}", hostname, when)));
    for r in &rcpts { mb = mb.to(r.parse::<Mailbox>().map_err(|e| format!("bad recipient {:?}: {}", r, e))?); }
    let name = zip.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "logs.zip".into());
    let data = std::fs::read(zip).map_err(|e| e.to_string())?;
    let body = format!("NetWatch Pro log submission from {}\nTimestamp: {}\nApp version: {}\n\nLog bundle attached: {}", hostname, when, VERSION, name);
    let msg = mb.multipart(MultiPart::mixed().singlepart(SinglePart::plain(body))
        .singlepart(Attachment::new(name).body(data, ContentType::parse("application/zip").map_err(|e| e.to_string())?)))
        .map_err(|e| e.to_string())?;

    let mut tp = TlsParameters::builder(host.clone());
    if !ls.smtp_verify_tls {
        crate::log_warn!("SMTP TLS certificate verification is DISABLED (smtp_verify_tls=false)");
        tp = tp.dangerous_accept_invalid_certs(true).dangerous_accept_invalid_hostnames(true);
    }
    let tls = if ls.smtp_port == 465 { Tls::Wrapper(tp.build_native().map_err(|e| e.to_string())?) }
              else if ls.smtp_tls { Tls::Required(tp.build_native().map_err(|e| e.to_string())?) } else { Tls::None };
    let mut tb = SmtpTransport::builder_dangerous(host.as_str()).port(ls.smtp_port).tls(tls)
        .timeout(Some(std::time::Duration::from_secs(30)));
    if !ls.smtp_user.is_empty() && !ls.smtp_password.is_empty() {
        tb = tb.credentials(Credentials::new(ls.smtp_user.clone(), ls.smtp_password.clone()));
    }
    tb.build().send(&msg).map_err(|e| e.to_string())?;
    Ok(format!("Email sent to: {}", rcpts.join(", ")))
}

#[cfg(not(feature = "tls"))]
pub fn submit_via_email(_zip: &Path, ls: &LogSubmit, _hostname: &str) -> Result<String, String> {
    smtp_preflight(ls)?;
    Err("this build has no TLS support (built with --no-default-features); e-mail is unavailable".into())
}

pub struct Report { pub results: Vec<String>, pub errors: Vec<String> }

/// Entry point (runs on a worker thread).  `status` receives progress text for the dialog.
pub fn submit_logs(ls: &LogSubmit, log_dir: &Path, hostname: &str, status: &dyn Fn(&str)) -> Report {
    let mut r = Report { results: vec![], errors: vec![] };
    status("Building log bundle…");
    let zip = match build_log_bundle(log_dir, hostname) {
        Ok(z) => { r.results.push(format!("Bundle created: {}", z.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())); z }
        Err(e) => { r.errors.push(format!("Bundle error: {}", e)); return r; }
    };
    let unc = ls.unc_path.trim();
    if !unc.is_empty() {
        status(&format!("Copying to {}…", unc));
        match submit_to_unc(&zip, unc) { Ok(m) => r.results.push(m), Err(e) => r.errors.push(format!("UNC error: {}", e)) }
    }
    let smtp = ls.smtp_host.trim();
    if !smtp.is_empty() {
        status(&format!("Sending email via {}…", smtp));
        match submit_via_email(&zip, ls, hostname) { Ok(m) => r.results.push(m), Err(e) => r.errors.push(format!("Email error: {}", e)) }
    }
    if unc.is_empty() && smtp.is_empty() {
        r.results.push("No destinations configured in config.json log_submit section.".into());
        r.results.push("Bundle saved locally — open Logs folder to retrieve it.".into());
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sysinfo_format_with_ps_json() {
        let mut si = SysInfo { os: Some("Windows".into()), logical: Some(4), total_kb: Some(8_000_000), free_kb: Some(2_000_000), ..Default::default() };
        // single NIC arrives as a bare object (PowerShell 5.1), disks as an array, numbers sometimes as strings
        si.merge_powershell(r#"{"os":"Microsoft Windows 11 Pro","version":"10.0.26100","build":"26100","cpu":"Intel i5","cores":4,"logical":8,"load":12,
            "serial":"ABC123","model":"Latitude 7420","manufacturer":"Dell Inc.","total_kb":16777216,"free_kb":"4194304",
            "nics":{"name":"Intel I219","mac":"AA:BB:CC:DD:EE:FF","conn":"Ethernet"},
            "disks":[{"id":"C:","size":500107862016,"free":250053931008}]}"#);
        let t = si.format("PC-01", &timeutil::utc_from_unix(1_700_000_000));
        for want in ["Hostname:          PC-01", "OS:                Microsoft Windows 11 Pro", "OS Version:        10.0.26100 (Build 26100)",
                     "CPU Cores/Threads: 4 cores / 8 logical", "CPU Load:          12%", "RAM Total:         16.0 GB", "RAM Used:          12.0 GB  (75%)",
                     "  C:  232.9 / 465.8 GB  (50% used)", "Serial Number:     ABC123", "System Model:      Dell Inc. Latitude 7420",
                     "  [Ethernet] Intel I219  MAC: AA:BB:CC:DD:EE:FF"] {
            assert!(t.contains(want), "missing {:?} in\n{}", want, t);
        }
        let empty = SysInfo::default().format("X", &timeutil::utc_from_unix(0));
        assert!(empty.contains("RAM:               (unavailable)") && empty.contains("Storage:\n  (unavailable)"));
        si.merge_powershell("garbage"); // tolerated
    }

    #[test]
    fn header_injection_and_preflight() {
        assert_eq!(clean_hdr("a@b.c\r\nBcc: evil@x.y"), "a@b.c Bcc: evil@x.y");
        assert_eq!(split_recipients("a@x.com; b@y.com,\n c@z.com"), vec!["a@x.com", "b@y.com", "c@z.com"]);
        let mut ls = LogSubmit { smtp_host: "mail".into(), smtp_to: "a@b.c".into(), smtp_user: "u".into(), smtp_password: "p".into(),
                                 smtp_tls: false, smtp_port: 25, ..Default::default() };
        assert!(smtp_preflight(&ls).unwrap_err().contains("without TLS"));
        ls.smtp_port = 465; assert!(smtp_preflight(&ls).is_ok());
        ls.smtp_port = 25; ls.smtp_tls = true; assert!(smtp_preflight(&ls).is_ok());
        ls.smtp_to.clear(); assert!(smtp_preflight(&ls).is_err());
    }

    #[test]
    fn bundle_and_unc_copy() {
        let base = std::env::temp_dir().join(format!("nwp_sub_{}", std::process::id()));
        let (logs, share) = (base.join("logs"), base.join("share"));
        std::fs::create_dir_all(&logs).unwrap(); std::fs::create_dir_all(&share).unwrap();
        std::fs::write(logs.join("netwatchpro.log"), "line1\nline2\n").unwrap();
        let ls = LogSubmit { unc_path: share.to_string_lossy().into_owned(), ..Default::default() };
        let steps = std::sync::Mutex::new(vec![]);
        let rep = submit_logs(&ls, &logs, "PC/01 bad:name", &|s| steps.lock().unwrap().push(s.to_string()));
        assert!(rep.errors.is_empty(), "{:?}", rep.errors);
        assert!(rep.results.iter().any(|r| r.starts_with("Copied to:")));
        let copied: Vec<_> = std::fs::read_dir(&share).unwrap().flatten().collect();
        assert_eq!(copied.len(), 1);
        assert!(copied[0].file_name().to_string_lossy().starts_with("NetWatchPro_PC_01_bad_name_"));
        if let Some(python) = crate::zip::test_python() {
            let out = std::process::Command::new(python).args(["-c", &format!(
                "import zipfile; z=zipfile.ZipFile(r'{}'); print(z.namelist(), z.read('logs/netwatchpro.log'))", copied[0].path().display())]).output().unwrap();
            let s = String::from_utf8_lossy(&out.stdout);
            assert!(s.contains("sysinfo.txt") && s.contains("logs/netwatchpro.log") && s.contains("line1"), "{} {:?}", s, out.stderr);
        }
        // relative / missing UNC rejected
        assert!(submit_to_unc(&copied[0].path(), "relative\\dir").is_err());
        assert!(submit_to_unc(&copied[0].path(), "/definitely/not/here").is_err());
        std::fs::remove_dir_all(&base).ok();
    }
}
