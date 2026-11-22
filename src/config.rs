//! Configuration: typed struct, tolerant loading (missing keys -> defaults), range
//! clamping, atomic save.  Mirrors the Python app's config.json so existing files and
//! PDQ-deployed configs keep working.

use crate::json::Value;
use std::path::{Path, PathBuf};

pub const SOUND_PRESETS: &[&str] = &[
    "None (silent)", "High beep (reconnect)", "Double beep (reconnect)", "Low beep (disconnect)",
    "Triple low (disconnect)", "Ascending (online)", "Descending (offline)", "Custom audio file",
];
pub const AUDIO_EXTS: &[&str] = &["wav", "mp3", "aac"];

#[derive(Debug, Clone, PartialEq)]
pub struct SoundDef { pub preset: String, pub wav: String, pub mute: bool }

impl SoundDef {
    pub fn new(preset: &str) -> Self { SoundDef { preset: preset.into(), wav: String::new(), mute: false } }
    fn from_value(v: Option<&Value>, default: &SoundDef) -> SoundDef {
        let Some(v) = v.filter(|v| v.is_obj()) else { return default.clone() };
        SoundDef {
            preset: v.get("preset").and_then(|x| x.as_str()).unwrap_or(&default.preset).to_string(),
            wav: v.get("wav").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            mute: v.get("mute").and_then(|x| x.as_bool()).unwrap_or(false),
        }
    }
    fn to_value(&self) -> Value {
        Value::obj(vec![("preset", Value::str(&self.preset)), ("wav", Value::str(&self.wav)),
                        ("mute", Value::Bool(self.mute))])
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub label: String,
    pub host: String,
    /// Only internal targets carry sounds; public targets are WAN-level only.
    pub sound_down: Option<SoundDef>,
    pub sound_up: Option<SoundDef>,
}

impl Target {
    pub fn public(label: &str, host: &str) -> Self { Target { label: label.into(), host: host.into(), sound_down: None, sound_up: None } }
    pub fn internal(label: &str, host: &str) -> Self {
        Target { label: label.into(), host: host.into(),
                 sound_down: Some(SoundDef::new("Low beep (disconnect)")), sound_up: Some(SoundDef::new("None (silent)")) }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LogSubmit {
    pub unc_path: String, pub smtp_host: String, pub smtp_port: u16, pub smtp_tls: bool,
    pub smtp_verify_tls: bool, pub smtp_user: String, pub smtp_password: String,
    pub smtp_from: String, pub smtp_to: String,
}
impl Default for LogSubmit {
    fn default() -> Self {
        LogSubmit { unc_path: String::new(), smtp_host: String::new(), smtp_port: 587, smtp_tls: true,
                    smtp_verify_tls: true, smtp_user: String::new(), smtp_password: String::new(),
                    smtp_from: String::new(), smtp_to: String::new() }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub check_interval_sec: u32,
    pub ping_timeout_sec: f64,
    pub ip_refresh_interval_sec: u32,
    pub latency_history_max: usize,
    pub log_to_file: bool,
    pub log_to_syslog: bool,
    pub syslog_host: String,
    pub syslog_port: u16,
    pub log_max_mb: u32,
    pub last_layout: String, // "main" | "deskband-row" | "deskband-col"
    pub public_targets: Vec<Target>,
    pub internal_targets: Vec<Target>,
    pub mute_all_public: bool,
    pub mute_all_internal: bool,
    pub wan_sound_offline: SoundDef,
    pub wan_sound_online: SoundDef,
    pub gps_enabled: bool,
    pub gps_udp_port: u16,
    pub gps_timeout_sec: u32,
    pub gps_source_ip: String,
    pub gps_sound_offline: SoundDef,
    pub gps_sound_online: SoundDef,
    pub log_submit: LogSubmit,
}

impl Config {
    pub fn default_with_gateway(gateway: &str) -> Config {
        Config {
            check_interval_sec: 3, ping_timeout_sec: 2.0, ip_refresh_interval_sec: 300, latency_history_max: 120,
            log_to_file: true, log_to_syslog: false, syslog_host: "localhost".into(), syslog_port: 514,
            log_max_mb: 50, last_layout: "main".into(),
            public_targets: default_public_targets(),
            internal_targets: vec![Target::internal("Default Gateway", gateway)],
            mute_all_public: false, mute_all_internal: false,
            wan_sound_offline: SoundDef::new("Descending (offline)"),
            wan_sound_online: SoundDef::new("Ascending (online)"),
            gps_enabled: true, gps_udp_port: 17335, gps_timeout_sec: 10, gps_source_ip: String::new(),
            gps_sound_offline: SoundDef::new("Descending (offline)"),
            gps_sound_online: SoundDef::new("Ascending (online)"),
            log_submit: LogSubmit::default(),
        }
    }

    /// Build a config from parsed JSON: every missing/invalid key falls back to `base`,
    /// so files written by older versions (or hand-trimmed deploy configs) still load.
    pub fn from_value(v: &Value, base: &Config) -> Config {
        let mut c = base.clone();
        let f = |k: &str| v.get(k).and_then(|x| x.as_f64());
        let b = |k: &str, d: bool| v.get(k).and_then(|x| x.as_bool()).unwrap_or(d);
        let s = |k: &str, d: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or(d).trim().to_string();
        if let Some(n) = f("check_interval_sec") { c.check_interval_sec = n.max(0.0) as u32; }
        if let Some(n) = f("ping_timeout_sec") { c.ping_timeout_sec = n; }
        if let Some(n) = f("ip_refresh_interval_sec") { c.ip_refresh_interval_sec = n.max(0.0) as u32; }
        if let Some(n) = f("latency_history_max") { c.latency_history_max = n.max(0.0) as usize; }
        if let Some(n) = f("syslog_port") { c.syslog_port = n.clamp(0.0, 65535.0) as u16; }
        if let Some(n) = f("log_max_mb") { c.log_max_mb = n.max(0.0) as u32; }
        if let Some(n) = f("gps_udp_port") { c.gps_udp_port = n.clamp(0.0, 65535.0) as u16; }
        if let Some(n) = f("gps_timeout_sec") { c.gps_timeout_sec = n.max(0.0) as u32; }
        c.log_to_file = b("log_to_file", c.log_to_file);
        c.log_to_syslog = b("log_to_syslog", c.log_to_syslog);
        c.mute_all_public = b("mute_all_public", c.mute_all_public);
        c.mute_all_internal = b("mute_all_internal", c.mute_all_internal);
        c.gps_enabled = b("gps_enabled", c.gps_enabled);
        c.syslog_host = s("syslog_host", &c.syslog_host);
        c.gps_source_ip = s("gps_source_ip", &c.gps_source_ip);
        c.last_layout = s("last_layout", &c.last_layout);
        c.wan_sound_offline = SoundDef::from_value(v.get("wan_sound_offline"), &c.wan_sound_offline);
        c.wan_sound_online = SoundDef::from_value(v.get("wan_sound_online"), &c.wan_sound_online);
        c.gps_sound_offline = SoundDef::from_value(v.get("gps_sound_offline"), &c.gps_sound_offline);
        c.gps_sound_online = SoundDef::from_value(v.get("gps_sound_online"), &c.gps_sound_online);
        if let Some(arr) = v.get("public_targets").and_then(|x| x.as_arr()) {
            c.public_targets = parse_targets(arr, false);
        }
        if let Some(arr) = v.get("internal_targets").and_then(|x| x.as_arr()) {
            c.internal_targets = parse_targets(arr, true);
        }
        if let Some(l) = v.get("log_submit").filter(|x| x.is_obj()) {
            let ls = &mut c.log_submit;
            let g = |k: &str, d: &str| l.get(k).and_then(|x| x.as_str()).unwrap_or(d).to_string();
            ls.unc_path = g("unc_path", &ls.unc_path);
            ls.smtp_host = g("smtp_host", &ls.smtp_host);
            ls.smtp_user = g("smtp_user", &ls.smtp_user);
            ls.smtp_password = g("smtp_password", &ls.smtp_password);
            ls.smtp_from = g("smtp_from", &ls.smtp_from);
            ls.smtp_to = g("smtp_to", &ls.smtp_to);
            if let Some(n) = l.get("smtp_port").and_then(|x| x.as_f64()) { ls.smtp_port = n.clamp(1.0, 65535.0) as u16; }
            ls.smtp_tls = l.get("smtp_tls").and_then(|x| x.as_bool()).unwrap_or(ls.smtp_tls);
            ls.smtp_verify_tls = l.get("smtp_verify_tls").and_then(|x| x.as_bool()).unwrap_or(ls.smtp_verify_tls);
        }
        c.sanitize();
        c
    }

    /// Clamp values that arrive from a hand-edited / imported file.  `check_interval_sec: 0`
    /// used to be a busy loop; a bad port would stop the GPS listener from ever binding.
    pub fn sanitize(&mut self) {
        self.check_interval_sec = self.check_interval_sec.clamp(1, 3600);
        self.ping_timeout_sec = if self.ping_timeout_sec.is_finite() { self.ping_timeout_sec.clamp(0.5, 30.0) } else { 2.0 };
        self.ip_refresh_interval_sec = self.ip_refresh_interval_sec.clamp(30, 86_400);
        self.latency_history_max = self.latency_history_max.clamp(10, 2000);
        self.log_max_mb = self.log_max_mb.min(10_240);
        if self.syslog_port == 0 { self.syslog_port = 514; }
        if self.gps_udp_port == 0 { self.gps_udp_port = 17335; }
        self.gps_timeout_sec = self.gps_timeout_sec.clamp(3, 600);
        for t in self.public_targets.iter_mut().chain(self.internal_targets.iter_mut()) {
            t.host = t.host.trim().chars().take(253).collect();
            let lab: String = t.label.trim().chars().take(64).collect();
            t.label = if lab.is_empty() { t.host.clone() } else { lab };
        }
        self.public_targets.retain(|t| !t.host.is_empty());
        self.internal_targets.retain(|t| !t.host.is_empty());
        if self.public_targets.is_empty() {
            self.public_targets = default_public_targets(); // else WAN would read OFFLINE forever
        }
        if !matches!(self.last_layout.as_str(), "main" | "deskband-row" | "deskband-col") {
            self.last_layout = "main".into();
        }
    }

    pub fn to_value(&self) -> Value {
        let tl = |ts: &Vec<Target>| Value::Arr(ts.iter().map(|t| {
            let mut o = vec![("label", Value::str(&t.label)), ("host", Value::str(&t.host))];
            if let Some(s) = &t.sound_down { o.push(("sound_down", s.to_value())); }
            if let Some(s) = &t.sound_up { o.push(("sound_up", s.to_value())); }
            Value::obj(o)
        }).collect());
        let ls = &self.log_submit;
        Value::obj(vec![
            ("check_interval_sec", Value::num(self.check_interval_sec)),
            ("ping_timeout_sec", Value::num(self.ping_timeout_sec)),
            ("ip_refresh_interval_sec", Value::num(self.ip_refresh_interval_sec)),
            ("latency_history_max", Value::num(self.latency_history_max as f64)),
            ("log_to_file", Value::Bool(self.log_to_file)),
            ("log_to_syslog", Value::Bool(self.log_to_syslog)),
            ("syslog_host", Value::str(&self.syslog_host)),
            ("syslog_port", Value::num(self.syslog_port)),
            ("log_max_mb", Value::num(self.log_max_mb)),
            ("last_layout", Value::str(&self.last_layout)),
            ("public_targets", tl(&self.public_targets)),
            ("internal_targets", tl(&self.internal_targets)),
            ("mute_all_public", Value::Bool(self.mute_all_public)),
            ("mute_all_internal", Value::Bool(self.mute_all_internal)),
            ("wan_sound_offline", self.wan_sound_offline.to_value()),
            ("wan_sound_online", self.wan_sound_online.to_value()),
            ("gps_enabled", Value::Bool(self.gps_enabled)),
            ("gps_udp_port", Value::num(self.gps_udp_port)),
            ("gps_timeout_sec", Value::num(self.gps_timeout_sec)),
            ("gps_source_ip", Value::str(&self.gps_source_ip)),
            ("gps_sound_offline", self.gps_sound_offline.to_value()),
            ("gps_sound_online", self.gps_sound_online.to_value()),
            ("log_submit", Value::obj(vec![
                ("unc_path", Value::str(&ls.unc_path)), ("smtp_host", Value::str(&ls.smtp_host)),
                ("smtp_port", Value::num(ls.smtp_port)), ("smtp_tls", Value::Bool(ls.smtp_tls)),
                ("smtp_verify_tls", Value::Bool(ls.smtp_verify_tls)), ("smtp_user", Value::str(&ls.smtp_user)),
                ("smtp_password", Value::str(&ls.smtp_password)), ("smtp_from", Value::str(&ls.smtp_from)),
                ("smtp_to", Value::str(&ls.smtp_to)),
            ])),
        ])
    }

    /// JSON for Export: never includes the SMTP password (files get e-mailed and parked on shares).
    pub fn to_export_value(&self) -> Value {
        let mut c = self.clone();
        c.log_submit.smtp_password.clear();
        c.to_value()
    }
}

fn default_public_targets() -> Vec<Target> {
    vec![Target::public("Google DNS", "8.8.8.8"), Target::public("Cloudflare DNS", "1.1.1.1"),
         Target::public("OpenDNS", "208.67.222.222")]
}

fn parse_targets(arr: &[Value], internal: bool) -> Vec<Target> {
    let mut out = Vec::new();
    for t in arr {
        if !t.is_obj() { continue; }
        let host = t.get("host").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
        if host.is_empty() { continue; }
        let label = t.get("label").and_then(|x| x.as_str()).unwrap_or(&host).to_string();
        let mut tg = if internal { Target::internal(&label, &host) } else { Target::public(&label, &host) };
        if internal {
            let (d, u) = (tg.sound_down.clone().unwrap(), tg.sound_up.clone().unwrap());
            tg.sound_down = Some(SoundDef::from_value(t.get("sound_down"), &d));
            tg.sound_up = Some(SoundDef::from_value(t.get("sound_up"), &u));
        }
        out.push(tg);
    }
    out
}

// ── Load / save ────────────────────────────────────────────────────────────────

pub struct Loaded { pub cfg: Config, pub warning: Option<String> }

pub fn load(path: &Path, gateway: &str) -> Loaded {
    let base = Config::default_with_gateway(gateway);
    let text = match std::fs::read(path) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(_) => return Loaded { cfg: base, warning: None },
    };
    match crate::json::parse(&text) {
        Ok(v) if v.is_obj() => Loaded { cfg: Config::from_value(&v, &base), warning: None },
        other => {
            let why = match other { Err(e) => e, _ => "top level of config.json is not an object".into() };
            // main() re-saves immediately, so keep the unreadable file instead of wiping every setting.
            let stamp = crate::timeutil::local_now().stamp().replace('_', "-");
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let bad = path.with_file_name(format!("{}.bad-{}", name, stamp));
            let warning = match std::fs::copy(path, &bad) {
                Ok(_) => format!("config.json unreadable ({}); defaults used, original kept as {}", why,
                                 bad.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
                Err(_) => format!("config.json unreadable ({}); defaults used", why),
            };
            Loaded { cfg: base, warning: Some(warning) }
        }
    }
}

/// Write atomically (temp file + rename) so a crash or power loss can't truncate config.json.
pub fn save(path: &Path, cfg: &Config) -> std::io::Result<()> {
    use std::io::Write;
    let mut tmp: PathBuf = path.to_path_buf();
    let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".tmp");
    tmp.set_file_name(name);
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(cfg.to_value().to_pretty().as_bytes())?;
        f.sync_all()?;
    }
    replace_file(&tmp, path)
}

fn replace_file(from: &Path, to: &Path) -> std::io::Result<()> {
    // std::fs::rename replaces an existing file on both Unix and Windows (MoveFileExW REPLACE_EXISTING).
    std::fs::rename(from, to)
}

/// Import: merge a user-chosen JSON over the running config.  Returns the new config and the
/// log-destination keys the file changes (caller asks the user to confirm those).
pub fn import_preview(imported: &Value, cur: &Config) -> Result<(Config, Vec<(String, String)>), String> {
    if !imported.is_obj() { return Err("This file is not a NetWatch Pro configuration.".into()); }
    let mut merged = Config::from_value(imported, cur);
    // Exports omit the password: keep ours when the file has none.
    if imported.get("log_submit").and_then(|l| l.get("smtp_password")).and_then(|p| p.as_str()).unwrap_or("").is_empty() {
        merged.log_submit.smtp_password = cur.log_submit.smtp_password.clone();
    }
    let new_ls = imported.get("log_submit");
    let mut changed = Vec::new();
    for k in ["unc_path", "smtp_host", "smtp_to", "smtp_from", "smtp_user"] {
        if let Some(nv) = new_ls.and_then(|l| l.get(k)).and_then(|x| x.as_str()).filter(|s| !s.is_empty()) {
            let old = match k { "unc_path" => &cur.log_submit.unc_path, "smtp_host" => &cur.log_submit.smtp_host,
                "smtp_to" => &cur.log_submit.smtp_to, "smtp_from" => &cur.log_submit.smtp_from, _ => &cur.log_submit.smtp_user };
            if nv != old { changed.push((k.to_string(), nv.to_string())); }
        }
    }
    Ok((merged, changed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    #[test]
    fn defaults_roundtrip() {
        let c = Config::default_with_gateway("192.168.1.1");
        let v = c.to_value();
        let back = Config::from_value(&json::parse(&v.to_pretty()).unwrap(), &Config::default_with_gateway("9.9.9.9"));
        assert_eq!(c, back);
    }
    #[test]
    fn python_config_loads() {
        // A config.json as written by the Python app (v2.8.x), with a hand-edited bad interval.
        let src = r#"{"check_interval_sec":0,"ping_timeout_sec":2,"gps_udp_port":"17335","public_targets":[],
          "internal_targets":[{"label":"GW","host":" 10.0.0.1 ","sound_down":{"preset":"Low beep (disconnect)","wav":"C:\\a.mp3","mute":true}}],
          "log_submit":{"smtp_port":465,"unc_path":"\\\\srv\\logs"}}"#;
        let c = Config::from_value(&json::parse(src).unwrap(), &Config::default_with_gateway("1.1.1.2"));
        assert_eq!(c.check_interval_sec, 1);
        assert_eq!(c.gps_udp_port, 17335);
        assert_eq!(c.public_targets.len(), 3, "empty public list restored");
        assert_eq!(c.internal_targets[0].host, "10.0.0.1");
        assert_eq!(c.internal_targets[0].sound_down.as_ref().unwrap().wav, "C:\\a.mp3");
        assert!(c.internal_targets[0].sound_down.as_ref().unwrap().mute);
        assert_eq!(c.internal_targets[0].sound_up.as_ref().unwrap().preset, "None (silent)");
        assert_eq!(c.log_submit.smtp_port, 465);
        assert_eq!(c.log_submit.unc_path, "\\\\srv\\logs");
        assert!(c.log_submit.smtp_verify_tls);
    }
    #[test]
    fn export_hides_password_and_import_keeps_it() {
        let mut cur = Config::default_with_gateway("1.1.1.1");
        cur.log_submit.smtp_password = "secret".into();
        cur.log_submit.smtp_host = "mail.a".into();
        let exp = cur.to_export_value().to_pretty();
        assert!(!exp.contains("secret"));
        let mut other = cur.clone();
        other.log_submit.smtp_host = "evil.example".into();
        let (m, changed) = import_preview(&json::parse(&other.to_export_value().to_pretty()).unwrap(), &cur).unwrap();
        assert_eq!(m.log_submit.smtp_password, "secret");
        assert_eq!(changed, vec![("smtp_host".to_string(), "evil.example".to_string())]);
    }
    #[test]
    fn corrupt_file_backed_up_and_save_atomic() {
        let dir = std::env::temp_dir().join(format!("nwp_cfg_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("config.json");
        std::fs::write(&p, "{ not json").unwrap();
        let l = load(&p, "1.2.3.4");
        assert!(l.warning.unwrap().contains(".bad-"));
        assert!(std::fs::read_dir(&dir).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().contains(".bad-")));
        save(&p, &l.cfg).unwrap();
        assert!(!dir.join("config.json.tmp").exists());
        assert_eq!(load(&p, "x").cfg, l.cfg);
        std::fs::remove_dir_all(&dir).ok();
    }
}
