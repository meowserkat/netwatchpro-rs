//! Monitoring engine: pings public + internal targets, derives WAN online/offline, tracks
//! outages, logs transitions and triggers sounds.

use crate::config::{Config, Target};
use crate::gps::{outage_lines, push_outage, Outage};
use crate::ping::Pinger;
use crate::timeutil::{fmt_dur, local_from_unix, now, to_unix};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct TargetState {
    pub cfg: Target,
    pub up: Option<bool>,
    pub latency_ms: Option<f64>,
    pub history: VecDeque<f64>,
    pub down_count: u32,
    pub last_up_ts: f64,
    down_start: f64,
    hist_max: usize,
}

impl TargetState {
    pub fn new(cfg: Target, hist_max: usize) -> Self {
        TargetState { cfg, up: None, latency_ms: None, history: VecDeque::new(),
                      down_count: 0, last_up_ts: now(), down_start: 0.0, hist_max }
    }
    pub fn host(&self) -> &str { &self.cfg.host }
    pub fn label(&self) -> &str { &self.cfg.label }

    /// Returns true when the up/down state changed.
    pub fn update(&mut self, latency: Option<f64>, mute: bool, t: f64) -> bool {
        let was = self.up;
        match latency {
            Some(ms) => {
                self.latency_ms = Some(ms);
                self.history.push_back(ms);
                while self.history.len() > self.hist_max { self.history.pop_front(); }
                self.up = Some(true);
                if was == Some(false) {
                    let dur = t - self.down_start;
                    self.last_up_ts = t;
                    crate::log_warn!("[{}] UP after {} | {:.0}ms", self.cfg.label, fmt_dur(dur), ms);
                    if !mute { crate::sound::play(self.cfg.sound_up.as_ref()); }
                    return true;
                } else if was.is_none() {
                    self.last_up_ts = t;
                    return true;
                }
            }
            None => {
                self.latency_ms = None;
                self.up = Some(false);
                if was != Some(false) {
                    self.down_count += 1;
                    self.down_start = t;
                    crate::log_error!("[{}] DOWN #{} at {}", self.cfg.label, self.down_count,
                                      local_from_unix(to_unix(t)).hms());
                    if !mute { crate::sound::play(self.cfg.sound_down.as_ref()); }
                    return true;
                }
            }
        }
        false
    }

    pub fn uptime_since_last_down(&self, t: f64) -> f64 { if self.up == Some(true) { t - self.last_up_ts } else { 0.0 } }
}

pub struct EngineState {
    pub pub_states: Vec<TargetState>,
    pub int_states: Vec<TargetState>,
    pub wan_online: Option<bool>,
    pub wan_last_online: f64,
    pub wan_disc_count: u32,
    pub wan_disc_events: Vec<Outage>,
    wan_down_start: f64,
    pub public_ip: String,
    pub session_start: f64,
    ip_ts: f64,
}

impl EngineState {
    fn new(cfg: &Config) -> Self {
        let mk = |ts: &Vec<Target>| ts.iter().map(|t| TargetState::new(t.clone(), cfg.latency_history_max)).collect();
        EngineState { pub_states: mk(&cfg.public_targets), int_states: mk(&cfg.internal_targets), wan_online: None,
                      wan_last_online: now(), wan_disc_count: 0, wan_disc_events: vec![], wan_down_start: 0.0,
                      public_ip: "...".into(), session_start: now(), ip_ts: 0.0 }
    }
    pub fn wan_uptime(&self, t: f64) -> f64 { if self.wan_online == Some(true) { t - self.wan_last_online } else { 0.0 } }
    pub fn best_public_latency(&self) -> Option<f64> {
        self.pub_states.iter().filter_map(|s| s.latency_ms).filter(|l| *l > 0.0).fold(None, |a: Option<f64>, l| Some(a.map_or(l, |x| x.min(l))))
    }
    pub fn wan_disc_log(&self) -> Vec<String> { outage_lines(&self.wan_disc_events) }
}

pub type IpFetcher = Arc<dyn Fn() -> Option<String> + Send + Sync>;

pub struct Engine {
    pub state: Arc<Mutex<EngineState>>,
    cfg: Mutex<Config>,
    pinger: Pinger,
    ip_fetch: IpFetcher,
    stop: Mutex<Option<Arc<AtomicBool>>>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    ip_busy: Arc<AtomicBool>,
    pub on_tick: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    pub on_wan: Mutex<Option<Arc<dyn Fn(bool) + Send + Sync>>>,
}

fn lk<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }

impl Engine {
    pub fn new(cfg: &Config, pinger: Pinger, ip_fetch: IpFetcher) -> Arc<Engine> {
        Arc::new(Engine { state: Arc::new(Mutex::new(EngineState::new(cfg))), cfg: Mutex::new(cfg.clone()), pinger, ip_fetch,
                          stop: Mutex::new(None), thread: Mutex::new(None), ip_busy: Arc::new(AtomicBool::new(false)),
                          on_tick: Mutex::new(None), on_wan: Mutex::new(None) })
    }

    pub fn start(self: &Arc<Self>) {
        // Every run gets its OWN stop flag.  (The Python version swapped a shared Event on every
        // Apply and leaked a monitor thread per save.)
        let stop = Arc::new(AtomicBool::new(false));
        *lk(&self.stop) = Some(stop.clone());
        let me = self.clone();
        let h = std::thread::Builder::new().name("MonitorEngine".into()).spawn(move || me.run(stop)).ok();
        *lk(&self.thread) = h;
    }

    pub fn stop(&self, join: bool) {
        if let Some(s) = lk(&self.stop).take() { s.store(true, Ordering::SeqCst); }
        if let Some(h) = lk(&self.thread).take() {
            h.thread().unpark(); // it may be sleeping until the next cycle
            if join { let _ = h.join(); }
        }
    }

    /// Apply new settings: restart the loop, keep WAN history and the state of unchanged targets.
    /// Doesn't wait for pings in flight (this runs on the UI thread, and a dead host or DNS server can
    /// take many seconds): the old loop sees its stop flag and discards those results.
    pub fn reconfigure(self: &Arc<Self>, cfg: &Config) {
        self.stop(false);
        *lk(&self.cfg) = cfg.clone();
        {
            let mut st = lk(&self.state);
            let rebuild = |old: &mut Vec<TargetState>, new: &Vec<Target>| {
                let mut pool: HashMap<(String, String), TargetState> =
                    old.drain(..).map(|s| ((s.cfg.host.clone(), s.cfg.label.clone()), s)).collect();
                *old = new.iter().map(|t| match pool.remove(&(t.host.clone(), t.label.clone())) {
                    Some(mut s) => { s.cfg = t.clone(); s.hist_max = cfg.latency_history_max; s }
                    None => TargetState::new(t.clone(), cfg.latency_history_max),
                }).collect();
            };
            rebuild(&mut st.pub_states, &cfg.public_targets);
            rebuild(&mut st.int_states, &cfg.internal_targets);
        }
        self.start();
    }

    /// Clear counters/history (the "Reset Session" button).
    pub fn reset_session(&self) {
        let cfg = lk(&self.cfg).clone();
        let mut st = lk(&self.state);
        let ip = st.public_ip.clone();
        let (online, down_start) = (st.wan_online, st.wan_down_start);
        *st = EngineState::new(&cfg);
        st.wan_down_start = down_start; // reset during an outage: its length is still reported correctly
        st.public_ip = ip;
        st.wan_online = online;
        st.ip_ts = now();
    }

    fn run(self: Arc<Self>, stop: Arc<AtomicBool>) {
        let mut last_purge = now();
        while !stop.load(Ordering::SeqCst) {
            let began = Instant::now();
            // One bad poll must not silently end monitoring for the rest of the session.
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| { self.poll(now(), &stop); self.maybe_refresh_ip(); }));
            if r.is_err() { crate::log_error!("Monitor loop error (recovered)"); }
            if let Some(cb) = lk(&self.on_tick).clone() { cb(); }
            if now() - last_purge > 3600.0 {
                last_purge = now();
                if let Some(d) = crate::paths::try_log_dir() { crate::logging::purge(&d, lk(&self.cfg).log_max_mb); }
            }
            // Keep to the configured interval: time spent waiting for dead hosts counts towards it.
            let interval = Duration::from_secs(lk(&self.cfg).check_interval_sec.max(1) as u64);
            let next = interval.max(began.elapsed() + Duration::from_millis(500));
            while !stop.load(Ordering::SeqCst) {
                let left = next.saturating_sub(began.elapsed());
                if left.is_zero() { break; }
                std::thread::park_timeout(left);
            }
        }
    }

    /// Ping every host concurrently -> {host: latency}.  Sequential pinging meant N dead targets
    /// cost N x timeout per cycle; now a cycle costs about one timeout regardless of N.
    fn ping_many(&self, hosts: Vec<String>, timeout: f64) -> HashMap<String, Option<f64>> {
        let (next, out) = (AtomicUsize::new(0), Mutex::new(HashMap::with_capacity(hosts.len())));
        std::thread::scope(|s| {
            // Each worker takes the next host, so one slow host never holds up the rest.
            let work = || while let Some(h) = hosts.get(next.fetch_add(1, Ordering::Relaxed)) {
                let r = (self.pinger)(h, timeout);
                lk(&out).insert(h.clone(), r);
            };
            for _ in 1..hosts.len().min(32) {
                let _ = std::thread::Builder::new().name("ping".into()).stack_size(512 * 1024).spawn_scoped(s, work);
            }
            work(); // this thread takes a share too, so every host is pinged even if no thread could start
        });
        out.into_inner().unwrap_or_else(|e| e.into_inner())
    }

    #[cfg(test)]
    pub fn poll_once(self: &Arc<Self>, t: f64) { self.poll(t, &AtomicBool::new(false)); }

    fn poll(self: &Arc<Self>, t: f64, stop: &AtomicBool) {
        let cfg = lk(&self.cfg).clone();
        let mut hosts: Vec<String> = {
            let st = lk(&self.state);
            st.pub_states.iter().chain(st.int_states.iter()).map(|s| s.cfg.host.clone()).collect()
        };
        hosts.sort(); hosts.dedup();
        let res = self.ping_many(hosts, cfg.ping_timeout_sec); // no lock held while pinging

        let mut wan_cb: Option<bool> = None;
        let mut need_ip_refresh = false;
        {
            let mut st = lk(&self.state);
            if stop.load(Ordering::SeqCst) { return; } // settings changed while pinging: stale results
            let mut up_count = 0;
            for s in st.pub_states.iter_mut() {
                s.update(res.get(&s.cfg.host).cloned().flatten(), true, t); // public sounds disabled: WAN sounds handle alerts
                if s.up == Some(true) { up_count += 1; }
            }
            for s in st.int_states.iter_mut() {
                s.update(res.get(&s.cfg.host).cloned().flatten(), cfg.mute_all_internal, t);
            }
            let was = st.wan_online;
            let new = up_count > 0;
            if was != Some(new) {
                st.wan_online = Some(new);
                if new {
                    if was == Some(false) {
                        let dur = t - st.wan_down_start;
                        let start = st.wan_down_start;
                        push_outage(&mut st.wan_disc_events, start, t);
                        st.wan_last_online = t;
                        crate::log_warn!("WAN ONLINE restored after {}", fmt_dur(dur));
                        need_ip_refresh = true;
                        crate::sound::play(Some(&cfg.wan_sound_online));
                    } else {
                        st.wan_last_online = t;
                        crate::log_info!("WAN monitoring started");
                    }
                } else {
                    st.wan_disc_count += 1;
                    st.wan_down_start = t;
                    crate::log_error!("WAN OFFLINE – disconnect #{}", st.wan_disc_count);
                    crate::sound::play(Some(&cfg.wan_sound_offline));
                }
                wan_cb = Some(new);
            }
        }
        if let (Some(v), Some(cb)) = (wan_cb, lk(&self.on_wan).clone()) { cb(v); }
        if need_ip_refresh { self.refresh_ip_async(); }
    }

    fn maybe_refresh_ip(self: &Arc<Self>) {
        let due = { let st = lk(&self.state); now() - st.ip_ts > lk(&self.cfg).ip_refresh_interval_sec as f64 };
        if due { self.refresh_ip_async(); }
    }

    /// Off-thread: the lookup can take seconds and must not stall pinging.
    pub fn refresh_ip_async(self: &Arc<Self>) {
        if self.ip_busy.swap(true, Ordering::SeqCst) { return; }
        let me = self.clone();
        let spawned = std::thread::Builder::new().name("ip-refresh".into()).spawn(move || {
            let ip = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (me.ip_fetch)())).unwrap_or(None);
            {
                let mut st = lk(&me.state);
                if let Some(ip) = &ip { if *ip != st.public_ip { crate::log_info!("Public IP: {}", ip); } st.public_ip = ip.clone(); }
                else { st.public_ip = "unavailable".into(); }
                st.ip_ts = now();
            }
            me.ip_busy.store(false, Ordering::SeqCst);
        });
        if spawned.is_err() { self.ip_busy.store(false, Ordering::SeqCst); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        let mut c = Config::default_with_gateway("10.0.0.1");
        c.internal_targets.push(Target::internal("Printer", "10.0.0.9"));
        c
    }

    #[test]
    fn wan_and_target_transitions() {
        let up = Arc::new(AtomicBool::new(true));
        let u2 = up.clone();
        let pinger: Pinger = Arc::new(move |h, _| {
            if h == "10.0.0.9" { return None; } // printer always down
            if u2.load(Ordering::SeqCst) { Some(12.0) } else { None }
        });
        let e = Engine::new(&cfg(), pinger, Arc::new(|| Some("203.0.113.5".into())));
        let wan_events = Arc::new(Mutex::new(vec![]));
        let w2 = wan_events.clone();
        *e.on_wan.lock().unwrap() = Some(Arc::new(move |v| w2.lock().unwrap().push(v)));

        e.poll_once(100.0);
        { let s = e.state.lock().unwrap();
          assert_eq!(s.wan_online, Some(true));
          assert_eq!(s.int_states[0].up, Some(true));
          assert_eq!(s.int_states[1].up, Some(false));
          assert_eq!(s.int_states[1].down_count, 1); }
        e.poll_once(103.0); // steady: no duplicate transitions
        assert_eq!(e.state.lock().unwrap().int_states[1].down_count, 1);

        up.store(false, Ordering::SeqCst);
        e.poll_once(110.0);
        assert_eq!(e.state.lock().unwrap().wan_online, Some(false));
        assert_eq!(e.state.lock().unwrap().wan_disc_count, 1);
        up.store(true, Ordering::SeqCst);
        e.poll_once(140.0);
        let s = e.state.lock().unwrap();
        assert_eq!(s.wan_online, Some(true));
        assert_eq!(s.wan_disc_events.len(), 1);
        assert!((s.wan_disc_events[0].duration - 30.0).abs() < 1e-9);
        assert!(s.wan_disc_log().join("\n").contains("30s"));
        assert_eq!(*wan_events.lock().unwrap(), vec![true, false, true]);
        assert_eq!(s.best_public_latency(), Some(12.0));
    }

    #[test]
    fn reset_during_outage_keeps_its_real_length() {
        let up = Arc::new(AtomicBool::new(false));
        let u2 = up.clone();
        let e = Engine::new(&cfg(), Arc::new(move |_, _| u2.load(Ordering::SeqCst).then_some(9.0)), Arc::new(|| None));
        e.poll_once(1000.0);
        e.reset_session();
        up.store(true, Ordering::SeqCst);
        e.poll_once(1060.0);
        assert_eq!(e.state.lock().unwrap().wan_disc_events[0].duration, 60.0);
    }

    #[test]
    fn saving_settings_does_not_wait_for_pings_or_keep_their_results() {
        let started = Arc::new(AtomicUsize::new(0));
        let s2 = started.clone();
        let e = Engine::new(&cfg(), Arc::new(move |_, _| { s2.fetch_add(1, Ordering::SeqCst); std::thread::sleep(Duration::from_millis(700)); None }), Arc::new(|| None));
        e.start();
        while started.load(Ordering::SeqCst) == 0 { std::thread::sleep(Duration::from_millis(5)); }
        let (old, t0) = (lk(&e.stop).clone().unwrap(), Instant::now());
        e.reconfigure(&cfg());
        assert!(t0.elapsed() < Duration::from_millis(300), "blocked {:?}", t0.elapsed());
        e.stop(false);
        assert!(old.load(Ordering::SeqCst));
        std::thread::sleep(Duration::from_millis(900));
        assert_eq!(e.state.lock().unwrap().wan_online, None, "stale results discarded");
    }

    #[test]
    fn pings_run_in_parallel() {
        let calls = Arc::new(AtomicUsize::new(0));
        let c2 = calls.clone();
        let pinger: Pinger = Arc::new(move |_, _| { c2.fetch_add(1, Ordering::SeqCst); std::thread::sleep(Duration::from_millis(300)); None });
        let mut c = cfg();
        for i in 0..6 { c.internal_targets.push(Target::internal("x", &format!("10.1.0.{}", i))); }
        let e = Engine::new(&c, pinger, Arc::new(|| None));
        let t0 = std::time::Instant::now();
        e.poll_once(1.0);
        let n = calls.load(Ordering::SeqCst);
        assert!(n >= 10);
        assert!(t0.elapsed() < Duration::from_millis(900), "{} pings took {:?} — not parallel", n, t0.elapsed());
    }

    #[test]
    fn reconfigure_does_not_leak_threads_and_keeps_history() {
        let count = Arc::new(AtomicUsize::new(0));
        let c2 = count.clone();
        let pinger: Pinger = Arc::new(move |_, _| { c2.fetch_add(1, Ordering::SeqCst); Some(5.0) });
        let mut c = cfg();
        c.check_interval_sec = 1;
        let e = Engine::new(&c, pinger, Arc::new(|| None));
        e.start();
        std::thread::sleep(Duration::from_millis(300));
        for _ in 0..3 { e.reconfigure(&c); } // Apply Settings x3
        std::thread::sleep(Duration::from_millis(200));
        let before = count.load(Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(2200));
        let per_sec = (count.load(Ordering::SeqCst) - before) as f64 / 2.2;
        // 5 hosts/cycle (3 public + 2 internal), 1 cycle/s.  A leak would multiply that by 4.
        assert!(per_sec < 8.0, "ping rate {} /s suggests leaked threads", per_sec);
        e.stop(true);
        let s = e.state.lock().unwrap();
        assert!(s.pub_states[0].history.len() >= 2, "history survives reconfigure");
    }

    #[test]
    fn public_ip_refresh_and_reset() {
        let pinger: Pinger = Arc::new(|_, _| Some(1.0));
        let e = Engine::new(&cfg(), pinger, Arc::new(|| Some("198.51.100.1".into())));
        e.refresh_ip_async();
        for _ in 0..50 { if e.state.lock().unwrap().public_ip != "..." { break; } std::thread::sleep(Duration::from_millis(20)); }
        assert_eq!(e.state.lock().unwrap().public_ip, "198.51.100.1");
        e.poll_once(1.0);
        e.reset_session();
        let s = e.state.lock().unwrap();
        assert_eq!(s.public_ip, "198.51.100.1");
        assert_eq!(s.int_states[0].history.len(), 0);
        assert_eq!(s.wan_online, Some(true));
    }
}
