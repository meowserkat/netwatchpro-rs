//! Notification sounds.  .wav via PlaySound; .mp3/.aac via the built-in Windows MCI
//! (no codecs or libraries to bundle); presets via Beep.  Everything runs on its own thread
//! so a blocking beep can never delay pinging or GPS reception.

use crate::config::SoundDef;

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Preset { Silent, Beep(u32, u32), Ascending, Descending, Custom }

pub fn preset_kind(name: &str) -> Preset {
    match name {
        "None (silent)" => Preset::Silent,
        "High beep (reconnect)" => Preset::Beep(880, 200),
        "Double beep (reconnect)" => Preset::Beep(880, 120),
        "Low beep (disconnect)" => Preset::Beep(300, 500),
        "Triple low (disconnect)" => Preset::Beep(300, 150),
        "Ascending (online)" => Preset::Ascending,
        "Descending (offline)" => Preset::Descending,
        "Custom audio file" => Preset::Custom,
        _ => Preset::Silent,
    }
}

pub fn is_audio_file(path: &str) -> bool {
    std::path::Path::new(path).extension().and_then(|e| e.to_str())
        .map(|e| crate::config::AUDIO_EXTS.iter().any(|x| x.eq_ignore_ascii_case(e))).unwrap_or(false)
        && std::path::Path::new(path).is_file()
}

/// Fire-and-forget.
pub fn play(sd: Option<&SoundDef>) {
    let Some(sd) = sd.cloned() else { return };
    let _ = std::thread::Builder::new().name("sound".into()).spawn(move || play_sync(&sd));
}

pub fn play_sync(sd: &SoundDef) {
    if sd.mute { return; }
    if !sd.wav.is_empty() && play_file(&sd.wav) { return; }
    let kind = preset_kind(&sd.preset);
    if !sd.wav.is_empty() && kind == Preset::Custom {
        // "Custom audio file" was chosen but it won't play (missing file, no codec ...).
        // An alert that silently does nothing is worse than a generic one.
        system_beep();
        return;
    }
    play_preset(kind);
}

#[cfg(any(windows, nwp_check))]
mod imp {
    use super::*;
    use crate::win32::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    static NEWEST: AtomicU32 = AtomicU32::new(0); // number of the latest mp3/aac request
    static BEEPS: AtomicU32 = AtomicU32::new(0); // presets playing or queued
    static MCI_LOCK: Mutex<()> = Mutex::new(()); // the MCI alias is shared: serialise open/close/play
    static BEEP_LOCK: Mutex<()> = Mutex::new(()); // Beep() blocks: keep patterns from interleaving
    const ALIAS: &str = "nwp_notify";

    fn mci(cmd: &str) -> Option<String> {
        let w = wide(cmd);
        let mut buf = [0u16; 128];
        (unsafe { mciSendStringW(w.as_ptr(), buf.as_mut_ptr(), 127, 0) } == 0).then(|| from_wide(&buf))
    }

    pub fn play_file(path: &str) -> bool {
        if !is_audio_file(path) { return false; }
        if path.to_ascii_lowercase().ends_with(".wav") {
            let w = wide(path);
            return unsafe { PlaySoundW(w.as_ptr(), 0, SND_FILENAME | SND_ASYNC) } != 0;
        }
        // MCI ties a sound to the thread that opened it and cuts it off when that thread ends, so stay
        // here until it finishes.  A newer sound takes over at once.
        let me = NEWEST.fetch_add(1, Ordering::SeqCst) + 1;
        let _g = MCI_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if NEWEST.load(Ordering::SeqCst) != me { return true; }
        let q = path.replace('"', "");
        if mci(&format!("open \"{}\" type mpegvideo alias {}", q, ALIAS)).or_else(|| mci(&format!("open \"{}\" alias {}", q, ALIAS))).is_none() { return false; }
        mci(&format!("set {} time format milliseconds", ALIAS));
        let ms = mci(&format!("status {} length", ALIAS)).and_then(|s| s.trim().parse::<u64>().ok()).unwrap_or(10_000);
        let ok = mci(&format!("play {}", ALIAS)).is_some();
        let (t0, len) = (Instant::now(), Duration::from_millis(ms + 300));
        while ok && t0.elapsed() < len && NEWEST.load(Ordering::SeqCst) == me { std::thread::sleep(Duration::from_millis(50)); }
        mci(&format!("close {}", ALIAS));
        ok
    }

    pub fn system_beep() { let _g = BEEP_LOCK.lock().unwrap_or_else(|e| e.into_inner()); unsafe { MessageBeep(0); } }

    pub fn play_preset(k: Preset) {
        // When a switch dies every host behind it goes down at once: a few beeps say it, not one each.
        if BEEPS.fetch_add(1, Ordering::SeqCst) >= 3 { BEEPS.fetch_sub(1, Ordering::SeqCst); return; }
        let _g = BEEP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            match k {
                Preset::Beep(f, d) => { Beep(f, d); }
                Preset::Ascending => for f in [440, 550, 660, 880] { Beep(f, 80); },
                Preset::Descending => for f in [880, 660, 440, 300] { Beep(f, 100); },
                _ => {}
            }
        }
        BEEPS.fetch_sub(1, Ordering::SeqCst);
    }
}

#[cfg(not(any(windows, nwp_check)))]
mod imp {
    use super::*;
    pub fn play_file(_p: &str) -> bool { false }
    pub fn system_beep() {}
    pub fn play_preset(_k: Preset) {}
}

use imp::{play_file, play_preset, system_beep};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn presets() {
        assert_eq!(preset_kind("Low beep (disconnect)"), Preset::Beep(300, 500));
        assert_eq!(preset_kind("nonsense"), Preset::Silent);
        assert!(!is_audio_file("C:\\nope\\x.mp3"));
        let mut s = SoundDef::new("None (silent)");
        s.mute = true;
        play_sync(&s); // must not panic / block
    }
}
