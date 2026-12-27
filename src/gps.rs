//! GPS monitoring: listens for NMEA 0183 sentences that a Cradlepoint router sends over UDP
//! (default port 17335) and keeps the latest fix.
//!
//! GPS is "Online" only while the router delivers a VALID POSITION FIX.  A router that is up
//! and broadcasting but has no fix (RMC status V) is Offline.  The proprietary `$PCPTI`
//! sentence proves the router is alive but says nothing about the fix, so it does not count.

use crate::config::{Config, SoundDef};
use crate::timeutil::{fmt_dur, now};
use std::collections::HashSet;
#[allow(unused_imports)]
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const MAX_SENTENCES: usize = 16; // per datagram: bounds the work any one packet can cause
pub const MAX_SENTENCE_LEN: usize = 200;
const BIND_RETRY_SEC: u64 = 10;

#[derive(Clone, Debug, Default)]
pub struct Outage { pub start: f64, pub duration: f64 }

/// Record an outage, keeping the list bounded on a link that flaps for weeks.
pub fn push_outage(v: &mut Vec<Outage>, start: f64, end: f64) {
    if v.len() >= 500 { v.remove(0); }
    v.push(Outage { start, duration: end - start });
}

/// The newest 60 outages as display lines (WAN Log and GPS tabs).
pub fn outage_lines(v: &[Outage]) -> Vec<String> {
    let mut out = vec![format!("{:<4} {:<22} {:<14}", "#", "Start", "Duration"), "─".repeat(42)];
    out.extend(v.iter().rev().take(60).enumerate()
        .map(|(i, ev)| format!("{:<4} {:<22} {:<14}", i + 1, crate::timeutil::fmt_ts(ev.start), fmt_dur(ev.duration))));
    out
}

#[derive(Clone, Debug, Default)]
pub struct GpsState {
    pub online: Option<bool>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub speed_knots: Option<f64>,
    pub heading: Option<f64>,
    pub altitude_m: Option<f64>,
    pub satellites: Option<u32>,
    pub fix_quality: Option<u32>,
    pub fix_type: Option<String>,
    pub utc_time: Option<String>,
    pub device_id: Option<String>,
    pub last_rx: f64,  // last valid sentence of ANY kind (incl. $PCPTI)
    pub last_fix: f64, // last sentence carrying a VALID position fix
    pub disc_count: u32,
    pub disc_events: Vec<Outage>,
    down_start: Option<f64>,
}

impl GpsState {
    pub fn lat_str(&self) -> String { self.lat.map(|l| dm(l, 2, "N", "S")).unwrap_or_else(|| "—".into()) }
    pub fn lon_str(&self) -> String { self.lon.map(|l| dm(l, 3, "E", "W")).unwrap_or_else(|| "—".into()) }
    pub fn speed_mph(&self) -> Option<f64> { self.speed_knots.map(|k| (k * 1.15078 * 10.0).round() / 10.0) }
}

fn dm(v: f64, deg_width: usize, pos: &str, neg: &str) -> String {
    let total_min = v.abs() * 60.0;
    let d = (total_min / 60.0).floor();
    let m = total_min - d * 60.0;
    format!("{:0w$}°{:07.4}' {}", d as u32, m, if v >= 0.0 { pos } else { neg }, w = deg_width)
}

/// NMEA checksum: XOR of the bytes between `$` and `*` must equal the hex suffix.
pub fn checksum_ok(sentence: &str) -> bool {
    let s = sentence.trim();
    let Some((body, chk)) = s.trim_start_matches('$').rsplit_once('*') else { return true }; // no checksum field: accept
    let calc = body.bytes().fold(0u8, |a, b| a ^ b);
    chk.get(..2).and_then(|h| u8::from_str_radix(h, 16).ok()) == Some(calc)
}

/// ddmm.mmmm / dddmm.mmmm + hemisphere -> signed decimal degrees.
pub fn parse_coord(value: &str, hemi: &str) -> Option<f64> {
    let v = value.trim();
    let dot = v.find('.')?;
    if dot < 2 { return None; }
    // Digits only: this comes straight off the network, and f64 parsing also accepts "inf" and "nan".
    if !v.bytes().all(|b| b.is_ascii_digit() || b == b'.') { return None; }
    let deg: f64 = if dot == 2 { 0.0 } else { v[..dot - 2].parse().ok()? };
    let min: f64 = v[dot - 2..].parse().ok()?;
    let mut dd = deg + min / 60.0;
    let hemi = hemi.trim().to_ascii_uppercase();
    if min >= 60.0 || dd > if matches!(hemi.as_str(), "N" | "S") { 90.0 } else { 180.0 } { return None; }
    if matches!(hemi.as_str(), "S" | "W") { dd = -dd; }
    Some((dd * 1e6).round() / 1e6)
}

fn hms(utc: &str) -> Option<String> {
    let u = utc.trim();
    (u.len() >= 6 && u.as_bytes()[..6].iter().all(|b| b.is_ascii_digit()))
        .then(|| format!("{}:{}:{}", &u[..2], &u[2..4], &u[4..6]))
}

fn num(s: &str) -> Option<f64> { let t = s.trim(); if t.is_empty() { None } else { t.parse().ok().filter(|n: &f64| n.is_finite()) } }

/// Cradlepoint joins sentences with ".." (not CR/LF): turn every ".." run into a line break.
pub fn split_sentences(data: &[u8]) -> Vec<String> {
    // NMEA is ASCII.  Keeping the text single-byte also keeps every later slice on a char boundary.
    let text: String = data.iter().map(|&b| if b < 0x80 { b as char } else { '?' }).collect();
    let mut norm = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '.' && chars.peek() == Some(&'.') {
            while chars.peek() == Some(&'.') { chars.next(); }
            while matches!(chars.peek(), Some(w) if w.is_whitespace() && *w != '\n' && *w != '\r') { chars.next(); }
            norm.push('\n');
        } else { norm.push(c); }
    }
    norm.lines().take(MAX_SENTENCES).map(|l| l.trim().to_string()).collect()
}

/// Parser + state machine.  All side effects (log lines, sounds) happen in `set_online`.
pub struct GpsCore {
    pub state: GpsState,
    pub started_at: f64,
    sound_offline: SoundDef,
    sound_online: SoundDef,
    bad_cs_logged: HashSet<String>,
    rogue_logged: HashSet<IpAddr>,
    devices_logged: HashSet<String>,
    pub on_change: Option<Arc<dyn Fn(bool) + Send + Sync>>,
}

impl GpsCore {
    pub fn new(cfg: &Config) -> GpsCore {
        GpsCore { state: GpsState::default(), started_at: now(),
                  sound_offline: cfg.gps_sound_offline.clone(), sound_online: cfg.gps_sound_online.clone(),
                  bad_cs_logged: HashSet::new(), rogue_logged: HashSet::new(), devices_logged: HashSet::new(), on_change: None }
    }

    pub fn handle_datagram(&mut self, data: &[u8], src: IpAddr, allowed: &Option<HashSet<IpAddr>>, t: f64) {
        if let Some(a) = allowed {
            if !a.contains(&src) {
                // Anyone on the LAN can send UDP here; this keeps spoofed "GPS Online" packets out.
                if self.rogue_logged.len() < 20 && self.rogue_logged.insert(src) {
                    crate::log_warn!("GPS: ignoring datagram from unexpected source {}", src);
                }
                return;
            }
        }
        for raw in split_sentences(data) {
            if !raw.starts_with('$') || raw.len() > MAX_SENTENCE_LEN { continue; }
            if checksum_ok(&raw) {
                self.parse(&raw, t);
            } else {
                let typ = raw.split(',').next().unwrap_or("").trim_start_matches('$').to_string();
                if self.bad_cs_logged.len() < 20 && self.bad_cs_logged.insert(typ.clone()) {
                    crate::log_debug!("GPS: checksum fail [{}]: {}", typ, raw.chars().take(60).collect::<String>());
                }
            }
        }
    }

    pub fn check_offline(&mut self, timeout: f64, t: f64) {
        let st = &self.state;
        let reference = if st.last_fix > 0.0 { st.last_fix } else { self.started_at };
        if t - reference > timeout && st.online != Some(false) {
            let why = if st.last_rx > 0.0 && t - st.last_rx <= timeout { "router is broadcasting but reports no GPS fix".to_string() }
                      else if st.last_rx > 0.0 { format!("no data from router for {}s", (t - st.last_rx) as u64) }
                      else { "no GPS data received".to_string() };
            self.set_online(false, &why, t);
        }
    }

    pub fn parse(&mut self, sentence: &str, t: f64) {
        let body = sentence.split('*').next().unwrap_or(sentence);
        let f: Vec<&str> = body.split(',').collect();
        let typ = f[0].trim_start_matches('$').to_ascii_uppercase();
        // Talker-agnostic: GP/GN/GL/GA/GB/GQ + 3-letter sentence id.
        let id = if typ.len() == 5 && !typ.starts_with('P') { &typ[2..] } else { typ.as_str() };
        match id {
            "GGA" => self.gga(&f, t),
            "RMC" => self.rmc(&f, t),
            "GSA" => self.gsa(&f),
            "GSV" => self.gsv(&f),
            "VTG" => self.vtg(&f),
            "PCPTI" => self.pcpti(&f, t),
            _ => {}
        }
    }

    fn mark_fix(&mut self, t: f64) {
        self.state.last_rx = t;
        self.state.last_fix = t;
        if self.state.online != Some(true) { self.set_online(true, "", t); }
    }

    // $xGGA,hhmmss.ss,llll.ll,a,yyyyy.yy,a,q,nn,p.p,alt,M,...
    fn gga(&mut self, f: &[&str], t: f64) {
        if f.len() < 10 { return; }
        self.state.last_rx = t;
        if let Some(u) = hms(f[1]) { self.state.utc_time = Some(u); }
        let lat = parse_coord(f[2], f[3]);
        let lon = parse_coord(f[4], f[5]);
        if lat.is_some() { self.state.lat = lat; } // never overwrite a good position with "no data"
        if lon.is_some() { self.state.lon = lon; }
        self.state.fix_quality = Some(f[6].trim().parse().unwrap_or(0));
        self.state.satellites = f[7].trim().parse().ok();
        self.state.altitude_m = num(f[9]);
        if self.state.fix_quality.unwrap_or(0) > 0 && lat.is_some() && lon.is_some() { self.mark_fix(t); }
    }

    // $xRMC,hhmmss,A,lat,N,lon,W,speed,course,ddmmyy,magvar,E[,faa[,navstatus]]
    // NMEA 4.1 adds f[12]=FAA mode (A/D/E/N/S) and f[13]=nav status (informational).
    fn rmc(&mut self, f: &[&str], t: f64) {
        if f.len() < 9 { return; }
        self.state.last_rx = t;
        let mut status = f[2].trim().to_ascii_uppercase();
        if let Some(u) = hms(f[1]) { self.state.utc_time = Some(u); }
        self.state.speed_knots = num(f[7]);
        self.state.heading = num(f[8]);
        if f.len() >= 13 {
            let faa = f[12].trim().to_ascii_uppercase();
            let (q, label) = match faa.as_str() {
                "A" => (Some(1), "GPS"), "D" => (Some(2), "DGPS"), "E" => (Some(6), "Estimated"),
                "N" => (Some(0), "No fix"), "S" => (Some(0), "Simulated"), _ => (None, ""),
            };
            if let Some(q) = q {
                self.state.fix_quality = Some(q);
                if !matches!(self.state.fix_type.as_deref(), Some("2D") | Some("3D")) {
                    self.state.fix_type = Some(label.to_string());
                }
                if faa == "N" { status = "V".into(); } // receiver itself says the data is not valid
            }
        }
        if status == "A" {
            let lat = parse_coord(f[3], f[4]);
            let lon = parse_coord(f[5], f[6]);
            if lat.is_some() { self.state.lat = lat; }
            if lon.is_some() { self.state.lon = lon; }
            if lat.is_some() && lon.is_some() { self.mark_fix(t); }
        } else {
            // Void fix: speed/heading are unreliable, don't show stale values.
            self.state.speed_knots = None;
            self.state.heading = None;
        }
    }

    // $xGSA,a,m,sv...  m: 1=none 2=2D 3=3D
    fn gsa(&mut self, f: &[&str]) {
        if f.len() < 3 { return; }
        match f[2].trim() { "1" => self.state.fix_type = Some("None".into()), "2" => self.state.fix_type = Some("2D".into()),
                            "3" => self.state.fix_type = Some("3D".into()), _ => {} }
        if self.state.satellites.is_none() {
            let n = f.iter().skip(3).take(12).filter(|x| !x.trim().is_empty()).count() as u32;
            if n > 0 { self.state.satellites = Some(n); }
        }
    }

    // $xGSV,msgs,msgno,numsv,...
    fn gsv(&mut self, f: &[&str]) {
        if f.len() < 4 { return; }
        if let Ok(n) = f[3].trim().parse::<u32>() {
            if self.state.satellites.map_or(true, |s| n > s) { self.state.satellites = Some(n); }
        }
    }

    // $xVTG,hdg_true,T,hdg_mag,M,spd_knots,N,spd_kph,K  — backup for heading/speed
    fn vtg(&mut self, f: &[&str]) {
        if f.len() < 7 { return; }
        if self.state.heading.is_none() { self.state.heading = num(f[1]); }
        if self.state.speed_knots.is_none() { self.state.speed_knots = num(f[5]); }
    }

    // $PCPTI,<device_id>,<utc>,<utc2>
    fn pcpti(&mut self, f: &[&str], t: f64) {
        if f.len() < 3 { return; }
        self.state.last_rx = t;
        let dev: String = f[1].trim().chars().take(48).collect();
        if !dev.is_empty() && self.state.device_id.as_deref() != Some(dev.as_str()) {
            // Two routers on one subnet alternate on every packet: log each device once, not each switch.
            if self.devices_logged.len() < 20 && self.devices_logged.insert(dev.clone()) {
                crate::log_info!("GPS: Cradlepoint device identified: {}", dev);
            }
            self.state.device_id = Some(dev);
        }
        if self.state.utc_time.is_none() { self.state.utc_time = hms(f[2]); }
    }

    fn set_online(&mut self, online: bool, reason: &str, t: f64) {
        let prev = self.state.online;
        self.state.online = Some(online);
        if online {
            if prev == Some(false) {
                let started = self.state.down_start.unwrap_or(t);
                let dur = t - started;
                push_outage(&mut self.state.disc_events, started, t);
                self.state.down_start = None;
                crate::log_warn!("GPS ONLINE restored after {}", fmt_dur(dur));
                crate::sound::play(Some(&self.sound_online));
            } else {
                crate::log_info!("GPS monitoring started — signal acquired");
            }
        } else {
            self.state.disc_count += 1;
            self.state.down_start = Some(if self.state.last_fix > 0.0 { self.state.last_fix } else { self.started_at });
            self.state.speed_knots = None;
            self.state.heading = None;
            crate::log_error!("GPS OFFLINE – signal lost (#{}){}", self.state.disc_count,
                              if reason.is_empty() { String::new() } else { format!(" – {}", reason) });
            crate::sound::play(Some(&self.sound_offline));
        }
        if let Some(cb) = &self.on_change { cb(online); }
    }
}

// ── Listener thread ──────────────────────────────────────────────────────────

pub fn parse_allowed(src: &str) -> Option<HashSet<IpAddr>> {
    let toks: Vec<&str> = src.split(|c: char| c == ',' || c == ';' || c.is_whitespace()).filter(|t| !t.is_empty()).collect();
    if toks.is_empty() { return None; }
    let mut out = HashSet::new();
    for t in toks {
        match t.parse::<IpAddr>() { Ok(ip) => { out.insert(ip); } Err(_) => crate::log_error!("GPS: invalid source IP in settings: {:?}", t) }
    }
    Some(out) // may be empty: fail CLOSED rather than silently accepting everyone
}

/// SO_REUSEADDR lets a CAD program share the port on Windows.  std can't set it before bind(),
/// so this goes through the platform socket API.
fn bind_shared(port: u16) -> std::io::Result<UdpSocket> {
    #[cfg(any(windows, nwp_check))]
    { crate::win32::bind_udp_reuse(port) }
    #[cfg(not(any(windows, nwp_check)))]
    { UdpSocket::bind(SocketAddr::from(([0, 0, 0, 0], port))) }
}

#[derive(Clone, PartialEq)]
struct Key { enabled: bool, port: u16, src: String, timeout: u32 }

pub struct GpsMonitor {
    pub core: Arc<Mutex<GpsCore>>,
    stop: Mutex<Option<Arc<AtomicBool>>>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    active_key: Mutex<Option<Key>>,
}

impl GpsMonitor {
    pub fn new(cfg: &Config) -> Arc<GpsMonitor> {
        Arc::new(GpsMonitor { core: Arc::new(Mutex::new(GpsCore::new(cfg))), stop: Mutex::new(None),
                              thread: Mutex::new(None), active_key: Mutex::new(None) })
    }
    pub fn snapshot(&self) -> GpsState { self.core.lock().unwrap_or_else(|e| e.into_inner()).state.clone() }
    pub fn set_on_change(&self, cb: Arc<dyn Fn(bool) + Send + Sync>) {
        self.core.lock().unwrap_or_else(|e| e.into_inner()).on_change = Some(cb);
    }

    fn key(cfg: &Config) -> Key { Key { enabled: cfg.gps_enabled, port: cfg.gps_udp_port, src: cfg.gps_source_ip.trim().to_string(), timeout: cfg.gps_timeout_sec } }

    pub fn start(&self, cfg: &Config) {
        let stop = Arc::new(AtomicBool::new(false)); // a fresh flag per run: an old thread can never be revived
        *self.stop.lock().unwrap_or_else(|e| e.into_inner()) = Some(stop.clone());
        *self.active_key.lock().unwrap_or_else(|e| e.into_inner()) = Some(Self::key(cfg));
        {
            let mut c = self.core.lock().unwrap_or_else(|e| e.into_inner());
            c.started_at = now();
            c.sound_offline = cfg.gps_sound_offline.clone();
            c.sound_online = cfg.gps_sound_online.clone();
        }
        let core = self.core.clone();
        let (port, timeout, allowed) = (cfg.gps_udp_port, cfg.gps_timeout_sec.max(3) as f64, parse_allowed(&cfg.gps_source_ip));
        let h = std::thread::Builder::new().name("GpsMonitor".into())
            .spawn(move || run(core, stop, port, timeout, allowed)).ok();
        *self.thread.lock().unwrap_or_else(|e| e.into_inner()) = h;
    }

    pub fn stop(&self, join: bool) {
        if let Some(s) = self.stop.lock().unwrap_or_else(|e| e.into_inner()).take() { s.store(true, Ordering::SeqCst); }
        let h = self.thread.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let (true, Some(h)) = (join, h) { let _ = h.join(); }
    }

    /// Hot-reload.  Unchanged reception settings only refresh the sounds, so saving an unrelated
    /// setting doesn't interrupt GPS.  History is reset when the port, filter or enabled flag changes.
    pub fn reconfigure(&self, cfg: &Config) {
        let (old, new) = (self.active_key.lock().unwrap_or_else(|e| e.into_inner()).clone(), Self::key(cfg));
        if cfg.gps_enabled && old.as_ref() == Some(&new) {
            let mut c = lock(&self.core);
            c.sound_offline = cfg.gps_sound_offline.clone();
            c.sound_online = cfg.gps_sound_online.clone();
            return;
        }
        self.stop(true);
        if old.map(|o| Key { timeout: new.timeout, ..o }).as_ref() != Some(&new) {
            let mut c = lock(&self.core);
            let cb = c.on_change.take();
            *c = GpsCore::new(cfg);
            c.on_change = cb;
        }
        *self.active_key.lock().unwrap_or_else(|e| e.into_inner()) = None;
        if cfg.gps_enabled { self.start(cfg); }
    }
}

fn lock(c: &Arc<Mutex<GpsCore>>) -> std::sync::MutexGuard<'_, GpsCore> { c.lock().unwrap_or_else(|e| e.into_inner()) }

fn run(core: Arc<Mutex<GpsCore>>, stop: Arc<AtomicBool>, port: u16, timeout: f64, allowed: Option<HashSet<IpAddr>>) {
    // Bind, retrying if another program owns the port.  While we can't listen GPS is (correctly)
    // reported Offline once the timeout elapses.
    let mut sock = None;
    let mut err_logged = false;
    while sock.is_none() && !stop.load(Ordering::SeqCst) {
        match bind_shared(port) {
            Ok(s) => { let _ = s.set_read_timeout(Some(Duration::from_secs(1))); sock = Some(s); }
            Err(e) => {
                if !err_logged { crate::log_error!("GPS: cannot listen on UDP port {}: {} (will keep retrying)", port, e); err_logged = true; }
                lock(&core).check_offline(timeout, now());
                for _ in 0..BIND_RETRY_SEC * 5 { if stop.load(Ordering::SeqCst) { break; } std::thread::sleep(Duration::from_millis(200)); }
            }
        }
    }
    let Some(sock) = sock else { return };
    let extra = match &allowed {
        Some(a) => { let mut v: Vec<String> = a.iter().map(|i| i.to_string()).collect(); v.sort();
                     format!(", accepting only {}", if v.is_empty() { "nothing (invalid source list)".into() } else { v.join(", ") }) }
        None => String::new(),
    };
    crate::log_info!("GPS monitoring started on UDP port {}{}", port, extra);

    let mut buf = vec![0u8; 65_536]; // a full datagram: Windows reports a truncated one as an error
    while !stop.load(Ordering::SeqCst) {
        let got = sock.recv_from(&mut buf);
        // Input comes from the network: whatever it contains, keep listening.
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut c = lock(&core);
            if let Ok((n, addr)) = &got { c.handle_datagram(&buf[..*n], addr.ip(), &allowed, now()); }
            c.check_offline(timeout, now());
        }));
        if r.is_err() { crate::log_error!("GPS: error while reading a packet (recovered)"); }
        match got {
            Err(e) if !matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) =>
                std::thread::sleep(Duration::from_millis(200)), // transient socket error: don't spin
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_cs(body: &str) -> String { let c = body.bytes().fold(0u8, |a, x| a ^ x); format!("${}*{:02X}", body, c) }
    fn core() -> GpsCore { GpsCore::new(&Config::default_with_gateway("1.1.1.1")) }
    fn ip(s: &str) -> IpAddr { s.parse().unwrap() }
    // What an IBR900 sends: two sentences joined by "..". The position is made up.
    const REAL: &[u8] = b"$GPRMC,164201.00,A,1234.567890,N,03412.345678,W,0.0,116.5,220726,2.1,W,A,V*42..$PCPTI,IBR900-236,164201,164201*08";

    #[test]
    fn checksums() {
        assert!(checksum_ok("$GPRMC,164201.00,A,1234.567890,N,03412.345678,W,0.0,116.5,220726,2.1,W,A,V*42"));
        assert!(checksum_ok("$PCPTI,IBR900-236,164201,164201*08"));
        assert!(!checksum_ok("$PCPTI,IBR900-236,164201,164201*09"));
        assert!(checksum_ok("$GPGGA,no,checksum"));
    }

    #[test]
    fn real_cradlepoint_payload() {
        let mut g = core();
        g.handle_datagram(REAL, ip("10.0.0.1"), &None, 1000.0);
        let s = &g.state;
        assert_eq!(s.online, Some(true));
        assert!((s.lat.unwrap() - 12.576132).abs() < 1e-5, "{:?}", s.lat);
        assert!((s.lon.unwrap() + 34.205761).abs() < 1e-5, "{:?}", s.lon);
        assert_eq!(s.speed_knots, Some(0.0));
        assert_eq!(s.heading, Some(116.5));
        assert_eq!(s.utc_time.as_deref(), Some("16:42:01"));
        assert_eq!(s.fix_type.as_deref(), Some("GPS"));
        assert_eq!(s.fix_quality, Some(1));
        assert_eq!(s.device_id.as_deref(), Some("IBR900-236"));
        assert_eq!(s.lat_str(), "12°34.5679' N");
        assert_eq!(s.lon_str(), "034°12.3457' W");
    }

    #[test]
    fn gga_gsa_gsv_vtg() {
        let mut g = core();
        let all = [
            with_cs("GNGGA,164201.00,1234.567890,N,03412.345678,W,1,09,0.9,215.4,M,-34.0,M,,"),
            with_cs("GNGSA,A,3,01,02,03,04,05,06,07,08,09,,,,1.8,0.9,1.5"),
            with_cs("GPGSV,3,1,11,01,40,083,46"),
            with_cs("GNVTG,54.7,T,,M,2.3,N,4.3,K,A"),
        ].join("..");
        g.handle_datagram(all.as_bytes(), ip("10.0.0.1"), &None, 5.0);
        let s = &g.state;
        assert_eq!(s.satellites, Some(11)); // GSV total in view wins over GGA's 9 when larger
        assert_eq!(s.altitude_m, Some(215.4));
        assert_eq!(s.fix_type.as_deref(), Some("3D"));
        assert_eq!(s.online, Some(true));
        assert_eq!(s.heading, Some(54.7), "VTG backfills heading when RMC gave none");
        assert_eq!(s.speed_knots, Some(2.3));
    }

    #[test]
    fn no_fix_is_offline_even_though_router_talks() {
        let mut g = core();
        g.started_at = 100.0;
        // RMC status V + PCPTI heartbeats keep arriving: router alive, no fix.
        let void_s = format!("{}..{}", with_cs("GPRMC,164201.00,V,,,,,,,220726,,,N"), with_cs("PCPTI,IBR900-236,164201,164201"));
        let void = void_s.as_bytes();
        for t in [101.0, 105.0, 109.0] { g.handle_datagram(void, ip("10.0.0.1"), &None, t); g.check_offline(10.0, t); }
        assert_eq!(g.state.online, None);
        g.handle_datagram(void, ip("10.0.0.1"), &None, 112.0);
        g.check_offline(10.0, 112.0);
        assert_eq!(g.state.online, Some(false), "heartbeat must not keep GPS online");
        assert_eq!(g.state.disc_count, 1);
    }

    #[test]
    fn online_offline_online_cycle_records_outage() {
        let mut g = core();
        g.started_at = 0.0;
        g.handle_datagram(REAL, ip("10.0.0.1"), &None, 1000.0);
        g.check_offline(10.0, 1005.0);
        assert_eq!(g.state.online, Some(true));
        g.check_offline(10.0, 1011.0);
        assert_eq!(g.state.online, Some(false));
        assert!(g.state.speed_knots.is_none() && g.state.heading.is_none(), "stale speed/heading cleared");
        g.handle_datagram(REAL, ip("10.0.0.1"), &None, 1030.0);
        assert_eq!(g.state.online, Some(true));
        assert_eq!(g.state.disc_events.len(), 1);
        assert!((g.state.disc_events[0].duration - 30.0).abs() < 1e-9, "outage starts at the last good fix");
        assert!(outage_lines(&g.state.disc_events).join("\n").contains("30s"));
    }

    #[test]
    fn never_any_data_goes_offline() {
        let mut g = core();
        g.started_at = 50.0;
        g.check_offline(10.0, 55.0);
        assert_eq!(g.state.online, None);
        g.check_offline(10.0, 61.0);
        assert_eq!(g.state.online, Some(false));
    }

    #[test]
    fn source_allow_list_blocks_spoofing() {
        let mut g = core();
        let allowed = parse_allowed("10.0.0.1, 10.0.0.2");
        g.handle_datagram(REAL, ip("10.9.9.9"), &allowed, 1.0);
        assert_eq!(g.state.online, None, "spoofed sender ignored");
        g.handle_datagram(REAL, ip("10.0.0.2"), &allowed, 2.0);
        assert_eq!(g.state.online, Some(true));
        assert!(parse_allowed("").is_none());
        assert_eq!(parse_allowed("garbage").unwrap().len(), 0, "invalid list fails closed");
    }

    #[test]
    fn bad_checksum_and_oversize_ignored() {
        let mut g = core();
        g.handle_datagram(b"$GPRMC,164201.00,A,1234.567890,N,03412.345678,W,0.0,116.5,220726,2.1,W,A,V*00", ip("1.1.1.1"), &None, 1.0);
        assert_eq!(g.state.online, None);
        let mut big = b"$GPRMC,".to_vec(); big.extend(vec![b'1'; 300]);
        g.handle_datagram(&big, ip("1.1.1.1"), &None, 1.0);
        assert_eq!(g.state.last_rx, 0.0);
        let many = "$PCPTI,A,1,1\n".repeat(100);
        assert_eq!(split_sentences(many.as_bytes()).len(), MAX_SENTENCES);
    }

    #[test]
    fn coordinates_are_range_checked() {
        assert_eq!(parse_coord("1234.567890", "N"), Some(12.576132));
        assert_eq!(parse_coord("00830.0", "W"), Some(-8.5));
        for (v, h) in [("9100.0", "N"), ("18100.0", "E"), ("4260.0", "N"), ("infinf.0", "N"), ("-1234.5", "N"), (".5", "N"), ("", "")] {
            assert_eq!(parse_coord(v, h), None, "{} {}", v, h);
        }
        assert_eq!(num("nan"), None);
    }

    #[test]
    fn malformed_bytes_never_panic() {
        // One such broadcast used to kill the listener thread and freeze the GPS status.
        for pkt in [&b"$GPRMC,1,A,\xff.0,N,\xff.0,W,0,0"[..], b"$\xffGG,1,2", b"$GPRMC,1,A,1\xff2.5,N,\xff\xff.1,W,\xff,\xff",
                    b"$GPGGA,\xff\xff\xff\xff,\xff.,N,.,W,1,1,1,\xff", b"$*\xff", b"$", b"$,,,,", b"$PCPTI,\xff,\xff\xff\xff\xff\xff\xff"] {
            let mut g = core();
            g.handle_datagram(pkt, ip("1.1.1.1"), &None, 1.0);
            assert_eq!(g.state.online, None);
        }
        // Cheap deterministic fuzz: mutate real sentences.
        let mut seed = 0x1234_5678u32;
        let mut rnd = || { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; seed };
        for _ in 0..20_000 {
            let mut d = REAL.to_vec();
            for _ in 0..1 + rnd() % 6 { let i = rnd() as usize % d.len(); d[i] = rnd() as u8; }
            let d: Vec<u8> = d.into_iter().filter(|b| *b != b'*').collect(); // no checksum: reaches the parser
            core().handle_datagram(&d, ip("1.1.1.1"), &None, 1.0);
        }
    }

    #[test]
    fn udp_end_to_end() {
        let mut cfg = Config::default_with_gateway("1.1.1.1");
        let probe = UdpSocket::bind("127.0.0.1:0").unwrap();
        cfg.gps_udp_port = probe.local_addr().unwrap().port();
        drop(probe);
        cfg.gps_timeout_sec = 3;
        let m = GpsMonitor::new(&cfg);
        m.start(&cfg);
        std::thread::sleep(Duration::from_millis(500));
        let tx = UdpSocket::bind("127.0.0.1:0").unwrap();
        tx.send_to(REAL, ("127.0.0.1", cfg.gps_udp_port)).unwrap();
        for _ in 0..30 { if m.snapshot().online == Some(true) { break; } std::thread::sleep(Duration::from_millis(100)); }
        let s = m.snapshot();
        assert_eq!(s.online, Some(true));
        assert_eq!(s.device_id.as_deref(), Some("IBR900-236"));
        // Hot reload with same settings keeps state; changing the port resets it.
        m.reconfigure(&cfg);
        assert_eq!(m.snapshot().online, Some(true));
        cfg.gps_enabled = false;
        m.reconfigure(&cfg);
        assert_eq!(m.snapshot().online, None);
        m.stop(true);
    }
}
