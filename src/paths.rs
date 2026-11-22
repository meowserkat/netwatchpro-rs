//! Where config and logs live.  Priority: install dir from the registry key the NSIS installer
//! writes -> folder next to the EXE (portable).  If that folder is read-only (Program Files
//! without admin and without the installer's ACLs) fall back to %APPDATA%\NetWatchPro.

use std::path::PathBuf;
use std::sync::OnceLock;

pub struct Paths { pub app_dir: PathBuf, pub cfg_dir: PathBuf, pub log_dir: PathBuf, pub config_file: PathBuf }

static PATHS: OnceLock<Paths> = OnceLock::new();

pub fn paths() -> &'static Paths { PATHS.get().expect("paths::init not called") }
pub fn try_log_dir() -> Option<PathBuf> { PATHS.get().map(|p| p.log_dir.clone()) }

fn install_dir() -> PathBuf {
    #[cfg(any(windows, nwp_check))]
    {
        if let Some(v) = crate::win32::reg_get_string(crate::win32::HKEY_LOCAL_MACHINE, "Software\\NetWatchPro", "InstallPath") {
            let p = PathBuf::from(v);
            if p.is_dir() { return p; }
        }
    }
    std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf())).unwrap_or_else(|| PathBuf::from("."))
}

fn make(app: PathBuf) -> Option<Paths> {
    let (cfg_dir, log_dir) = (app.join("config"), app.join("logs"));
    // create_dir_all succeeding is not proof of write access, so probe with a real file.
    let writable = std::fs::create_dir_all(&cfg_dir).and_then(|_| std::fs::create_dir_all(&log_dir)).is_ok()
        && std::fs::OpenOptions::new().create(true).append(true).open(cfg_dir.join(".write_test")).is_ok();
    let _ = std::fs::remove_file(cfg_dir.join(".write_test"));
    writable.then(|| Paths { config_file: cfg_dir.join("config.json"), app_dir: app, cfg_dir, log_dir })
}

pub fn init() -> &'static Paths {
    PATHS.get_or_init(|| {
        make(install_dir()).or_else(|| {
            let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("NetWatchPro");
            make(base)
        }).expect("cannot create a writable config/log folder")
    })
}

pub fn init_at(dir: PathBuf) -> &'static Paths {
    PATHS.get_or_init(|| make(dir).expect("cannot create test folders"))
}
