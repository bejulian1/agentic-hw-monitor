//! Agentic HW Monitor · maskinvare. Bare lesing.
//!
//! - [`gpu`]: skjermkortet. `Nvml` (bare `nvmlDeviceGet*`/`nvmlSystemGet*`,
//!   lastet med `dlopen`) og `Sim` (scenarier for tester og skjermbilder).
//! - [`sys`]: prosessor, minne, nett og hwmon fra `/proc` og `/sys`, med åpne
//!   filer og `pread`, og en rot-sti som kan byttes (fixtures i testene).
//!
//! Ingenting her skriver til skjermkortet, åpner `/dev/i2c-*` eller starter
//! programmer (se `tests/bare_lesing.rs`).

pub mod gpu;
pub mod sys;

/// En fil som åpnes én gang og leses fra start med `pread` ved hver prøve
/// (maskinvare-revisjon kap. 12: 1,1–1,3 µs mot 9 µs for åpne+les).
pub struct PreadFile {
    file: std::fs::File,
    /// Beholdes mellom lesingene; bare de første bytene gjelder.
    buf: Vec<u8>,
}

/// Mer enn dette leses aldri i én omgang.
const MAX_ONCE: usize = 1 << 20;

impl PreadFile {
    pub fn open(path: &std::path::Path) -> std::io::Result<PreadFile> {
        Ok(PreadFile { file: std::fs::File::open(path)?, buf: Vec::new() })
    }

    /// Hele fila (eller de første `max` bytene) som tekst.
    pub fn read(&mut self, max: usize) -> std::io::Result<&str> {
        use std::os::unix::fs::FileExt;
        let mut len = 0;
        while len < max {
            if self.buf.len() < max && self.buf.len() - len < 4096 {
                self.buf.resize(max.min(len + 8192), 0);
            }
            let end = max.min(self.buf.len());
            let n = self.file.read_at(&mut self.buf[len..end], len as u64)?;
            len += n;
            if n == 0 {
                break;
            }
        }
        Ok(std::str::from_utf8(&self.buf[..len]).unwrap_or(""))
    }

    /// Hele fila med ett kall. Bare for filer kjernen skriver i én omgang:
    /// verdiene i sysfs, og `stat`, `meminfo`, `uptime` og `loadavg` i
    /// `/proc`. Der er en lesing som ikke fyller bufferen, hele fila. Lister
    /// med én post om gangen (`diskstats`) kan komme i biter: bruk [`Self::read`].
    pub fn read_once(&mut self) -> std::io::Result<&str> {
        use std::os::unix::fs::FileExt;
        if self.buf.is_empty() {
            self.buf.resize(256, 0);
        }
        loop {
            let n = self.file.read_at(&mut self.buf, 0)?;
            if n < self.buf.len() || n >= MAX_ONCE {
                return Ok(std::str::from_utf8(&self.buf[..n]).unwrap_or(""));
            }
            // Full buffer: fila kan være lengre. Les den på nytt fra start,
            // så teksten er fra ett tidspunkt.
            self.buf.resize(n * 4, 0);
        }
    }

    pub fn read_f64(&mut self) -> Option<f64> {
        self.read_once().ok()?.trim().parse().ok()
    }
}

/// Leser en liten tekstfil én gang (faste data).
pub fn read_text(path: &std::path::Path) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

/// «root» når fila bare kan leses av root, ellers en kort feil.
pub fn read_err(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => "root".into(),
        std::io::ErrorKind::NotFound => "mangler".into(),
        _ => "feil".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::PreadFile;

    #[test]
    fn ett_kall_gir_hele_fila_ogsaa_naar_den_vokser_og_krymper() {
        let path = std::env::temp_dir().join(format!("rigg-pread-{}", std::process::id()));
        let _created = std::fs::File::create_new(&path).unwrap();
        let mut f = PreadFile::open(&path).unwrap();
        for len in [0usize, 1, 255, 256, 257, 1024, 5000, 40_000, 3] {
            let text = "x7\n".repeat(len / 3 + 1)[..len].to_string();
            std::fs::write(&path, &text).unwrap();
            assert_eq!(f.read_once().unwrap(), text, "{len} byte");
            assert_eq!(f.read(1 << 20).unwrap(), text, "{len} byte i biter");
            assert_eq!(f.read(64).unwrap(), &text[..len.min(64)]);
            assert_eq!(f.read(0).unwrap(), "");
        }
        std::fs::write(&path, "2812000\n").unwrap();
        assert_eq!(f.read_f64(), Some(2_812_000.0));
        std::fs::write(&path, [0xff, b'\n']).unwrap();
        assert_eq!(f.read_once().unwrap(), "", "ugyldig tekst gir ingen verdi");
        std::fs::remove_file(&path).unwrap();
    }
}
