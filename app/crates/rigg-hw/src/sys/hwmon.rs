//! Alle hwmon-enheter: `temp*`, `fan*`, `in*`, `power*` og `curr*`.
//! Effekt leses fra `power<N>_input`, ellers `power<N>_average` (én fil per
//! kanal, aldri begge). Undermappa `power/` er kjernens strømstyring for
//! enheten (runtime PM), ikke en sensor, og leses ikke.
//! Enheter i sysfs: milligrader, o/min, millivolt, mikrowatt og milliampere.
//! Wi-Fi-kortet (`iwlwifi`) spør fastvaren ved hver lesing (60–90 µs), så det
//! leses hvert 5. s i stedet for hvert sekund (maskinvare-revisjon kap. 4).

use crate::PreadFile;
use rigg_core::model::{HwmonDevice, HwmonSensor};
use std::path::{Path, PathBuf};

struct Sensor {
    meta: HwmonSensor,
    file: Option<PreadFile>,
    scale: f64,
}

struct Dev {
    id: String,
    name: String,
    sensors: Vec<Sensor>,
    slow: bool,
    last: i64,
}

pub struct Hwmon {
    dir: PathBuf,
    devs: Vec<Dev>,
}

fn scale(kind: &str) -> f64 {
    match kind {
        "temp" | "in" | "curr" => 1000.0,
        "power" => 1_000_000.0,
        _ => 1.0,
    }
}

/// Sensorfila for en kanal: «temp2_input» → («temp», «2», false), og for
/// effekt også «power1_average» → («power», «1», true).
fn split_sensor(f: &str) -> Option<(&'static str, &str, bool)> {
    if let Some(n) = f.strip_prefix("power").and_then(|r| r.strip_suffix("_average"))
        && !n.is_empty()
        && n.chars().all(|c| c.is_ascii_digit())
    {
        return Some(("power", n, true));
    }
    split_input(f).map(|(k, n)| (k, n, false))
}

/// Kanalfilene i en hwmon-mappe: (art, nummer, filnavn). `_input` går foran
/// `_average` for samme effektkanal. Mapper (som `power/`) er ikke med.
fn channel_files(dir: &Path) -> Vec<(&'static str, String, String)> {
    let mut files: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| rd.filter_map(|e| e.ok()).filter(|e| e.file_type().is_ok_and(|t| !t.is_dir())).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    files.sort();
    let mut out: Vec<(&'static str, String, String, bool)> = Vec::new();
    for f in files {
        let Some((kind, n, avg)) = split_sensor(&f) else { continue };
        match out.iter_mut().find(|o| o.0 == kind && o.1 == n) {
            Some(o) if o.3 && !avg => *o = (kind, n.to_string(), f.clone(), avg),
            Some(_) => {}
            None => out.push((kind, n.to_string(), f.clone(), avg)),
        }
    }
    out.into_iter().map(|(k, n, f, _)| (k, n, f)).collect()
}

/// «temp2_input» → («temp», «2»).
fn split_input(f: &str) -> Option<(&'static str, &str)> {
    let base = f.strip_suffix("_input")?;
    for k in ["temp", "fan", "in", "power", "curr"] {
        if let Some(n) = base.strip_prefix(k)
            && !n.is_empty()
            && n.chars().all(|c| c.is_ascii_digit())
        {
            return Some((k, n));
        }
    }
    None
}

impl Hwmon {
    pub fn new(root: &Path) -> Hwmon {
        Hwmon { dir: root.join("sys/class/hwmon"), devs: vec![] }
    }

    /// Finner enhetene (hvert 10. s). Enheter som allerede er åpne, beholdes.
    pub fn scan(&mut self) {
        let mut ids: Vec<String> = std::fs::read_dir(&self.dir)
            .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("hwmon")).collect())
            .unwrap_or_default();
        ids.sort_by_key(|n| n[5..].parse::<u32>().unwrap_or(u32::MAX));
        self.devs.retain(|d| ids.contains(&d.id));
        for id in ids {
            if self.devs.iter().any(|d| d.id == id) {
                continue;
            }
            let dir = self.dir.join(&id);
            let name = crate::read_text(&dir.join("name")).unwrap_or_else(|| id.clone());
            let mut sensors = Vec::new();
            for (kind, n, f) in channel_files(&dir) {
                let key = format!("{kind}{n}");
                let label = crate::read_text(&dir.join(format!("{key}_label"))).unwrap_or_else(|| key.clone());
                let (file, err) = match PreadFile::open(&dir.join(&f)) {
                    Ok(p) => (Some(p), None),
                    Err(e) => (None, Some(crate::read_err(&e))),
                };
                sensors.push(Sensor {
                    meta: HwmonSensor { id: format!("{id}/{key}"), kind: kind.into(), key, label, value: None, err },
                    file,
                    scale: scale(kind),
                });
            }
            let slow = name.starts_with("iwlwifi");
            self.devs.push(Dev { id, name, sensors, slow, last: i64::MIN / 2 });
        }
        self.devs.sort_by_key(|d| d.id[5..].parse::<u32>().unwrap_or(u32::MAX));
    }

    pub fn sample(&mut self, now_ms: i64) -> Vec<HwmonDevice> {
        let mut out = Vec::with_capacity(self.devs.len());
        for d in &mut self.devs {
            let due = !d.slow || now_ms - d.last >= 4_900;
            if due {
                d.last = now_ms;
                for s in &mut d.sensors {
                    if let Some(f) = s.file.as_mut() {
                        match f.read_once() {
                            Ok(t) => {
                                s.meta.value = t.trim().parse::<f64>().ok().map(|v| v / s.scale);
                                s.meta.err = None;
                            }
                            Err(e) => {
                                s.meta.value = None;
                                s.meta.err = Some(crate::read_err(&e));
                            }
                        }
                    }
                }
            }
            out.push(HwmonDevice { id: d.id.clone(), name: d.name.clone(), sensors: d.sensors.iter().map(|s| s.meta.clone()).collect() });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(tag: &str) -> PathBuf {
        let r = std::env::temp_dir().join(format!("rigg-hwmon-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&r);
        r
    }

    fn write(dir: &Path, name: &str, text: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join(name), text).unwrap();
    }

    #[test]
    fn effekt_fra_input_og_average_uten_power_mappa() {
        let r = root("effekt");
        let d = r.join("sys/class/hwmon/hwmon3");
        write(&d, "name", "zenpower\n");
        // Kjernens runtime PM-mappe, med filer som ligner sensorer.
        write(&d.join("power"), "control", "auto\n");
        write(&d.join("power"), "async", "disabled\n");
        write(&d.join("power"), "runtime_status", "unsupported\n");
        // Kanal 1 har begge: _input vinner. Kanal 2 har bare _average.
        write(&d, "power1_input", "45500000\n");
        write(&d, "power1_average", "40000000\n");
        write(&d, "power1_label", "SVI2_P_Core\n");
        write(&d, "power2_average", "12250000\n");
        write(&d, "power2_label", "SVI2_P_SoC\n");
        // Ikke sensorer: andre filer med «power» i navnet.
        write(&d, "power1_cap", "100000000\n");
        write(&d, "power3_average_interval", "1000\n");
        let mut h = Hwmon::new(&r);
        h.scan();
        let s = h.sample(0);
        let p: Vec<&HwmonSensor> = s[0].sensors.iter().filter(|x| x.kind == "power").collect();
        assert_eq!(p.len(), 2, "én sensor per kanal, ingen fra power/: {p:?}");
        assert_eq!(p[0].key, "power1");
        assert_eq!(p[0].value, Some(45.5), "µW → W, og _input foran _average");
        assert_eq!(p[0].label, "SVI2_P_Core");
        assert_eq!(p[1].key, "power2");
        assert_eq!(p[1].value, Some(12.25));
        assert_eq!(p[1].label, "SVI2_P_SoC");
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn average_bare_for_effekt() {
        assert_eq!(split_sensor("power12_average"), Some(("power", "12", true)));
        assert_eq!(split_sensor("power1_input"), Some(("power", "1", false)));
        assert_eq!(split_sensor("temp1_average"), None, "bare effekt har _average");
        assert_eq!(split_sensor("power_average"), None);
        assert_eq!(split_sensor("power1_average_interval"), None);
        assert_eq!(split_sensor("power"), None);
    }
}
