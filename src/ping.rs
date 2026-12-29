//! ICMP echo.  On Windows this uses the OS IcmpSendEcho API (no admin rights, no external
//! process).  Elsewhere (dev / test builds) it shells out to `ping`.

use std::net::{IpAddr, Ipv4Addr, ToSocketAddrs};
use std::sync::Arc;

/// (host, timeout seconds) -> round-trip time in ms, or None when unreachable.
pub type Pinger = Arc<dyn Fn(&str, f64) -> Option<f64> + Send + Sync>;

pub fn system_pinger() -> Pinger { Arc::new(|h, t| ping(h, t)) }

pub fn resolve_v4(host: &str, timeout_sec: f64) -> Option<Ipv4Addr> {
    if let Ok(IpAddr::V4(ip)) = host.parse::<IpAddr>() { return Some(ip); }
    let host = host.to_string();
    within(timeout_sec, move || (host.as_str(), 0u16).to_socket_addrs().ok()?
        .find_map(|a| match a.ip() { IpAddr::V4(v) => Some(v), _ => None }))
}

/// `f`'s result, or None when it takes too long.  A name lookup can't be cancelled, and with a dead
/// DNS server it would hold up every other host's result.  The thread ends when the OS gives up.
fn within<T: Send + 'static>(timeout_sec: f64, f: impl FnOnce() -> Option<T> + Send + 'static) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new().name("resolve".into()).spawn(move || { let _ = tx.send(f()); }).ok()?;
    rx.recv_timeout(std::time::Duration::from_secs_f64(timeout_sec)).ok().flatten()
}

#[cfg(any(windows, nwp_check))]
pub fn ping(host: &str, timeout_sec: f64) -> Option<f64> {
    use crate::win32::*;
    let ip = resolve_v4(host, timeout_sec)?;
    unsafe {
        let h = IcmpCreateFile();
        if h == INVALID_HANDLE_VALUE || h == 0 { return None; }
        let payload = *b"NetWatchPro echo";
        let mut reply = [0u64; 64]; // u64: the API writes structs containing pointers
        // IPAddr is a u32 holding the four octets in memory order.
        let n = IcmpSendEcho(h, u32::from_ne_bytes(ip.octets()), payload.as_ptr() as *const _, payload.len() as u16,
                             std::ptr::null(), reply.as_mut_ptr() as *mut _, std::mem::size_of_val(&reply) as u32,
                             (timeout_sec * 1000.0).clamp(100.0, 30_000.0) as u32);
        IcmpCloseHandle(h);
        if n == 0 { return None; }
        // ICMP_ECHO_REPLY: Address u32 @0, Status u32 @4, RoundTripTime u32 @8
        let status = (reply[0] >> 32) as u32;
        let rtt = reply[1] as u32;
        if status != 0 { return None; } // IP_SUCCESS
        Some((rtt as f64).max(0.5))        // OS timer resolution is 1 ms; show sub-ms replies as 0.5
    }
}

#[cfg(not(any(windows, nwp_check)))]
pub fn ping(host: &str, timeout_sec: f64) -> Option<f64> {
    let ip = resolve_v4(host, timeout_sec)?;
    let mut c = std::process::Command::new("ping");
    c.args(["-c", "1", "-W", &format!("{}", timeout_sec.ceil() as u32), &ip.to_string()]);
    let out = crate::netutil::run_capture(c, timeout_sec.ceil() as u64 + 2)?;
    let i = out.find("time=")?;
    out[i + 5..].split(|c: char| !(c.is_ascii_digit() || c == '.')).next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slow_lookup_is_abandoned() {
        let t0 = std::time::Instant::now();
        assert_eq!(within(0.1, || { std::thread::sleep(std::time::Duration::from_secs(2)); Some(1) }), None);
        assert!(t0.elapsed().as_secs_f64() < 1.0);
        assert_eq!(within(1.0, || Some(1)), Some(1));
    }
}
