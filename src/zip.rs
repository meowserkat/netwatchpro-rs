//! Tiny ZIP writer (stored entries, no compression) — enough for a log bundle and keeps the
//! binary free of a compression dependency.

use std::io::{self, Write};

const fn crc_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let (mut c, mut bit) = (i as u32, 0);
        while bit < 8 { c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 }; bit += 1; }
        t[i] = c;
        i += 1;
    }
    t
}
static CRC: [u32; 256] = crc_table();

pub fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |c, &b| CRC[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8))
}

fn dos_time(dt: &crate::timeutil::Dt) -> (u16, u16) {
    let y = (dt.y.clamp(1980, 2107) - 1980) as u16;
    ((dt.h as u16) << 11 | (dt.mi as u16) << 5 | (dt.s as u16 / 2), y << 9 | (dt.mo as u16) << 5 | dt.d as u16)
}

pub struct ZipWriter<W: Write> { w: W, pos: u64, entries: Vec<(String, u32, u64, u64, u16, u16)> } // name, crc, size, offset, time, date

impl<W: Write> ZipWriter<W> {
    pub fn new(w: W) -> Self { ZipWriter { w, pos: 0, entries: vec![] } }
    fn put(&mut self, b: &[u8]) -> io::Result<()> { self.w.write_all(b)?; self.pos += b.len() as u64; Ok(()) }

    pub fn add(&mut self, name: &str, data: &[u8], when: &crate::timeutil::Dt) -> io::Result<()> {
        if data.len() as u64 > u32::MAX as u64 - 1 { return Err(io::Error::new(io::ErrorKind::InvalidInput, "file too large for ZIP32")); }
        let (t, d) = dos_time(when);
        let crc = crc32(data);
        let nb = name.as_bytes();
        let offset = self.pos;
        let mut h = Vec::with_capacity(30 + nb.len());
        h.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        h.extend_from_slice(&20u16.to_le_bytes());       // version needed
        h.extend_from_slice(&0x0800u16.to_le_bytes());   // flags: UTF-8 names
        h.extend_from_slice(&0u16.to_le_bytes());        // method: stored
        h.extend_from_slice(&t.to_le_bytes());
        h.extend_from_slice(&d.to_le_bytes());
        h.extend_from_slice(&crc.to_le_bytes());
        h.extend_from_slice(&(data.len() as u32).to_le_bytes());
        h.extend_from_slice(&(data.len() as u32).to_le_bytes());
        h.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        h.extend_from_slice(&0u16.to_le_bytes());
        h.extend_from_slice(nb);
        self.put(&h)?;
        self.put(data)?;
        self.entries.push((name.to_string(), crc, data.len() as u64, offset, t, d));
        Ok(())
    }

    pub fn finish(mut self) -> io::Result<W> {
        let cd_start = self.pos;
        let entries = std::mem::take(&mut self.entries);
        for (name, crc, size, off, t, d) in &entries {
            let nb = name.as_bytes();
            let mut h = Vec::with_capacity(46 + nb.len());
            h.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            h.extend_from_slice(&20u16.to_le_bytes());
            h.extend_from_slice(&20u16.to_le_bytes());
            h.extend_from_slice(&0x0800u16.to_le_bytes());
            h.extend_from_slice(&0u16.to_le_bytes());
            h.extend_from_slice(&t.to_le_bytes());
            h.extend_from_slice(&d.to_le_bytes());
            h.extend_from_slice(&crc.to_le_bytes());
            h.extend_from_slice(&(*size as u32).to_le_bytes());
            h.extend_from_slice(&(*size as u32).to_le_bytes());
            h.extend_from_slice(&(nb.len() as u16).to_le_bytes());
            h.extend_from_slice(&[0u8; 12]);             // extra, comment, disk, int attrs (6 u16 -> 2+2+2+2 ... = 8) + ext attrs (4)
            h.extend_from_slice(&(*off as u32).to_le_bytes());
            h.extend_from_slice(nb);
            self.put(&h)?;
        }
        let cd_size = self.pos - cd_start;
        let mut e = Vec::new();
        e.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        e.extend_from_slice(&[0u8; 4]);
        e.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        e.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        e.extend_from_slice(&(cd_size as u32).to_le_bytes());
        e.extend_from_slice(&(cd_start as u32).to_le_bytes());
        e.extend_from_slice(&0u16.to_le_bytes());
        self.put(&e)?;
        self.w.flush()?;
        Ok(self.w)
    }
}

/// A working Python for the tests that read a zip back.  On Windows `python3` is often only a
/// Microsoft Store shortcut.  GitHub must have one; elsewhere the read-back is skipped.
#[cfg(test)]
pub fn test_python() -> Option<&'static str> {
    let found = ["python3", "python", "py"].into_iter()
        .find(|p| std::process::Command::new(p).arg("--version").output().is_ok_and(|o| o.status.success()));
    assert!(found.is_some() || std::env::var_os("GITHUB_ACTIONS").is_none(), "no Python on the build machine");
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn crc_known_value() { assert_eq!(crc32(b"123456789"), 0xCBF4_3926); }

    #[test]
    fn python_can_read_it() {
        let dt = crate::timeutil::utc_from_unix(1_700_000_000);
        let mut z = ZipWriter::new(Vec::new());
        z.add("sysinfo.txt", "héllo\n".as_bytes(), &dt).unwrap();
        z.add("logs/a.log", &vec![b'x'; 100_000], &dt).unwrap();
        z.add("empty.txt", b"", &dt).unwrap();
        let bytes = z.finish().unwrap();
        let p = std::env::temp_dir().join(format!("nwp_zip_{}.zip", std::process::id()));
        std::fs::write(&p, bytes).unwrap();
        let Some(python) = test_python() else { return };
        let out = std::process::Command::new(python).env("PYTHONIOENCODING", "utf-8").args(["-c", &format!(
            "import zipfile,sys; z=zipfile.ZipFile(r'{}'); assert z.testzip() is None; \
             print(sorted(z.namelist()), z.read('sysinfo.txt').decode(), len(z.read('logs/a.log')))", p.display())]).output().unwrap();
        std::fs::remove_file(&p).ok();
        let s = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{}", s);
        assert!(s.contains("['empty.txt', 'logs/a.log', 'sysinfo.txt']") && s.contains("héllo") && s.contains("100000"), "{}", s);
    }
}
