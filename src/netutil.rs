//! Network helpers: default gateway discovery, public-IP lookup (HTTPS via the OS TLS stack).

use std::net::IpAddr;

#[cfg(windows)]
const NO_WINDOW: u32 = 0x0800_0000;

/// Absolute path to a System32 tool so a bare name is never resolved against the current
/// directory or a user-writable PATH entry.
pub fn sys32(exe: &str) -> std::path::PathBuf {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    std::path::Path::new(&root).join("System32").join(exe)
}

/// Run a command with no console window flash; returns stdout.
pub fn run_capture(mut cmd: std::process::Command, timeout_secs: u64) -> Option<String> {
    use std::process::Stdio;
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; cmd.creation_flags(NO_WINDOW); }
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || { use std::io::Read; let mut b = Vec::new(); let _ = out.read_to_end(&mut b); b });
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed().as_secs() >= timeout_secs => { let _ = child.kill(); let _ = child.wait(); break; }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(50)),
            Err(_) => return None,
        }
    }
    let bytes = reader.join().ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Run a command to completion; (success, combined stdout/stderr text).  No console window.
pub fn run_status(mut cmd: std::process::Command) -> (bool, String) {
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; cmd.creation_flags(NO_WINDOW); }
    match cmd.stdin(std::process::Stdio::null()).output() {
        Ok(o) => {
            let mut t = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if t.is_empty() { t = String::from_utf8_lossy(&o.stderr).trim().to_string(); }
            (o.status.success(), t)
        }
        Err(e) => (false, e.to_string()),
    }
}

pub fn parse_route_print(out: &str) -> Option<String> {
    // "  0.0.0.0   0.0.0.0   192.168.1.1   192.168.1.50   35"  (last column: metric, lowest wins)
    let mut best: Option<(u32, String)> = None;
    for line in out.lines() {
        let t: Vec<&str> = line.split_whitespace().collect();
        if t.len() >= 3 && t[0] == "0.0.0.0" && t[1] == "0.0.0.0" {
            if let Ok(IpAddr::V4(ip)) = t[2].parse::<IpAddr>() {
                let metric = t.get(4).and_then(|m| m.parse().ok()).unwrap_or(u32::MAX);
                if !ip.is_loopback() && !ip.is_unspecified() && best.as_ref().map_or(true, |b| metric < b.0) { best = Some((metric, ip.to_string())); }
            }
        }
    }
    best.map(|b| b.1)
}

pub fn parse_ipconfig(out: &str) -> Option<String> {
    for line in out.lines() {
        if line.contains("Default Gateway") {
            if let Some((_, rest)) = line.split_once(':') {
                if let Ok(IpAddr::V4(ip)) = rest.trim().parse::<IpAddr>() {
                    if !ip.is_loopback() && !ip.is_unspecified() { return Some(ip.to_string()); }
                }
            }
        }
    }
    None
}

/// Default gateway of the active interface; falls back to 192.168.1.1.
pub fn default_gateway() -> String {
    #[cfg(windows)]
    {
        let mut c = std::process::Command::new(sys32("route.exe")); c.args(["print", "0.0.0.0"]);
        if let Some(g) = run_capture(c, 10).and_then(|o| parse_route_print(&o)) { return g; }
        let c = std::process::Command::new(sys32("ipconfig.exe"));
        if let Some(g) = run_capture(c, 10).and_then(|o| parse_ipconfig(&o)) { return g; }
    }
    #[cfg(not(windows))]
    {
        let mut c = std::process::Command::new("ip"); c.args(["route", "show", "default"]);
        if let Some(o) = run_capture(c, 5) {
            if let Some(g) = o.split_whitespace().skip_while(|w| *w != "via").nth(1) { if g.parse::<std::net::Ipv4Addr>().is_ok() { return g.to_string(); } }
        }
    }
    // Socket trick: learn the local address, assume the gateway is .1 on that /24.
    if let Ok(s) = std::net::UdpSocket::bind("0.0.0.0:0") {
        if s.connect("8.8.8.8:80").is_ok() {
            if let Ok(std::net::SocketAddr::V4(a)) = s.local_addr() {
                let o = a.ip().octets();
                return format!("{}.{}.{}.1", o[0], o[1], o[2]);
            }
        }
    }
    "192.168.1.1".into()
}

/// The reply must be a real IP address: the string is shown in the UI and written to the log,
/// so arbitrary text from the network is never trusted there.
pub fn validate_ip(s: &str) -> Option<String> { s.trim().parse::<IpAddr>().ok().map(|i| i.to_string()) }

pub fn parse_ipify(http_response: &str) -> Option<String> {
    let body = http_response.split("\r\n\r\n").nth(1)?;
    // body may be chunked ("1f\r\n{...}\r\n0"): find the JSON object
    let start = body.find('{')?;
    let end = body.rfind('}')?;
    let v = crate::json::parse(&body[start..=end]).ok()?;
    validate_ip(v.get("ip")?.as_str()?)
}

#[cfg(feature = "tls")]
pub fn public_ip() -> Option<String> {
    use std::io::{Read, Write};
    use std::net::ToSocketAddrs;
    use std::time::Duration;
    let host = "api.ipify.org";
    // Try each address: the first may be IPv6 on a network where IPv6 doesn't work.
    let tcp = (host, 443).to_socket_addrs().ok()?.take(4)
        .find_map(|a| std::net::TcpStream::connect_timeout(&a, Duration::from_secs(5)).ok())?;
    tcp.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    tcp.set_write_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut tls = native_tls::TlsConnector::new().ok()?.connect(host, tcp).ok()?; // verifies the certificate + hostname
    tls.write_all(format!("GET /?format=json HTTP/1.1\r\nHost: {}\r\nUser-Agent: NetWatchPro\r\nConnection: close\r\n\r\n", host).as_bytes()).ok()?;
    let mut buf = Vec::new();
    let _ = tls.take(16 * 1024).read_to_end(&mut buf); // bounded read
    parse_ipify(&String::from_utf8_lossy(&buf))
}

#[cfg(not(feature = "tls"))]
pub fn public_ip() -> Option<String> { None }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gateway_parsing() {
        let rp = "Network Destination Netmask Gateway Interface Metric\n   0.0.0.0   0.0.0.0   192.168.50.1   192.168.50.23   25\n  127.0.0.0 255.0.0.0 On-link 127.0.0.1 331";
        assert_eq!(parse_route_print(rp).as_deref(), Some("192.168.50.1"));
        let two = "0.0.0.0 0.0.0.0 10.8.0.1 10.8.0.2 500\n0.0.0.0 0.0.0.0 192.168.1.1 192.168.1.5 35";
        assert_eq!(parse_route_print(two).as_deref(), Some("192.168.1.1"), "lowest metric wins");
        assert_eq!(parse_ipconfig("   Default Gateway . . . . . . . . . : 10.1.2.254").as_deref(), Some("10.1.2.254"));
        assert_eq!(parse_ipconfig("   Default Gateway . . . . . . . . . : 0.0.0.0"), None);
    }
    #[test]
    fn ip_validation() {
        assert_eq!(validate_ip(" 203.0.113.9 ").as_deref(), Some("203.0.113.9"));
        assert_eq!(validate_ip("<script>alert(1)</script>"), None);
        let resp = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"ip\":\"198.51.100.7\"}";
        assert_eq!(parse_ipify(resp).as_deref(), Some("198.51.100.7"));
        assert_eq!(parse_ipify("HTTP/1.1 200 OK\r\n\r\n{\"ip\":\"evil\\nline\"}"), None);
    }
}
