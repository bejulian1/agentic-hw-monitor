//! Powercap/RAPL (`/sys/class/powercap/*/energy_uj`): energitelleren for
//! prosessorpakken. Effekten er endringen i telleren delt på tiden mellom to
//! prøver, med omløp ved `max_energy_range_uj`.
//!
//! Siden 2020 lar Linux ofte bare root lese `energy_uj` (for å hindre
//! sidekanalangrep). Da åpnes fila ikke på nytt, sonen står med `err = "root"`
//! og Wattmåleren estimerer prosessoren i stedet. Det er ingen feil.
//! Sonene oppdages hvert 10. s sammen med hwmon.

use crate::PreadFile;
use rigg_core::model::PowerZone;
use std::path::{Path, PathBuf};

/// Lengste avstand mellom to tellerverdier som gir en effekt (ms). Etter
/// dvale eller et klokkehopp starter beregningen på nytt.
const MAX_DT_MS: i64 = 10_000;

struct Zone {
    meta: PowerZone,
    file: Option<PreadFile>,
    /// Telleren går rundt her (µJ).
    range_uj: Option<f64>,
    last: Option<(i64, f64)>,
}

pub struct Powercap {
    dir: PathBuf,
    zones: Vec<Zone>,
}

/// «intel-rapl:0» er en pakke på øverste nivå, «intel-rapl:0:1» en del av den.
fn is_top(id: &str) -> bool {
    id.matches(':').count() == 1
}

impl Powercap {
    pub fn new(root: &Path) -> Powercap {
        Powercap { dir: root.join("sys/class/powercap"), zones: vec![] }
    }

    /// Finner sonene. Soner som allerede er åpne (eller sperret), beholdes.
    pub fn scan(&mut self) {
        let mut ids: Vec<String> = std::fs::read_dir(&self.dir)
            .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.contains(':')).collect())
            .unwrap_or_default();
        ids.sort();
        self.zones.retain(|z| ids.contains(&z.meta.id));
        for id in ids {
            if self.zones.iter().any(|z| z.meta.id == id) {
                continue;
            }
            let dir = self.dir.join(&id);
            let path = dir.join("energy_uj");
            if !path.exists() {
                continue;
            }
            let name = crate::read_text(&dir.join("name")).unwrap_or_else(|| id.clone());
            let range_uj = crate::read_text(&dir.join("max_energy_range_uj")).and_then(|t| t.parse::<f64>().ok()).filter(|r| *r > 0.0);
            let (file, err) = match PreadFile::open(&path) {
                Ok(f) => (Some(f), None),
                Err(e) => (None, Some(crate::read_err(&e))),
            };
            let top = is_top(&id);
            self.zones.push(Zone { meta: PowerZone { id, name, top, power: None, err }, file, range_uj, last: None });
        }
    }

    pub fn sample(&mut self, now_ms: i64) -> Vec<PowerZone> {
        for z in &mut self.zones {
            let Some(f) = z.file.as_mut() else { continue };
            let uj = match f.read_once() {
                Ok(t) => t.trim().parse::<f64>().ok(),
                Err(e) => {
                    // Lesingen kan også nektes etter åpning: ikke prøv igjen.
                    z.meta.err = Some(crate::read_err(&e));
                    z.file = None;
                    z.meta.power = None;
                    continue;
                }
            };
            let Some(uj) = uj else {
                z.meta.power = None;
                z.last = None;
                continue;
            };
            z.meta.power = z.last.and_then(|(t0, e0)| power_w(t0, e0, now_ms, uj, z.range_uj));
            z.meta.err = None;
            z.last = Some((now_ms, uj));
        }
        self.zones.iter().map(|z| z.meta.clone()).collect()
    }
}

/// Effekten mellom to tellerverdier, W. `None` ved for lang eller ikke-positiv tid.
fn power_w(t0: i64, e0: f64, t1: i64, e1: f64, range_uj: Option<f64>) -> Option<f64> {
    let dt = t1 - t0;
    if dt <= 0 || dt > MAX_DT_MS {
        return None;
    }
    let mut de = e1 - e0;
    if de < 0.0 {
        de += range_uj?;
    }
    (de >= 0.0).then(|| de / (dt as f64 * 1000.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn root(tag: &str) -> PathBuf {
        let r = std::env::temp_dir().join(format!("rigg-powercap-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&r);
        r
    }

    fn zone(root: &Path, id: &str, name: &str, uj: u64) -> PathBuf {
        let d = root.join("sys/class/powercap").join(id);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("name"), format!("{name}\n")).unwrap();
        std::fs::write(d.join("max_energy_range_uj"), "1000000000\n").unwrap();
        std::fs::write(d.join("energy_uj"), format!("{uj}\n")).unwrap();
        d
    }

    #[test]
    fn effekt_fra_telleren_med_omloep() {
        assert_eq!(power_w(0, 0.0, 1000, 45_000_000.0, None), Some(45.0));
        // Telleren går rundt ved 1000 J.
        assert_eq!(power_w(0, 999_990_000.0, 1000, 20_000_000.0, Some(1e9)), Some(20.01));
        assert_eq!(power_w(0, 10.0, 1000, 5.0, None), None, "omløp uten kjent grense gir ingen verdi");
        assert_eq!(power_w(0, 0.0, 60_000, 1e9, None), None, "etter dvale: ingen verdi");
        assert_eq!(power_w(1000, 0.0, 1000, 5.0, None), None);
    }

    #[test]
    fn lesbar_pakke_og_undersone() {
        let r = root("les");
        let pkg = zone(&r, "intel-rapl:0", "package-0", 1_000_000);
        zone(&r, "intel-rapl:0:0", "core", 500_000);
        // Kontrollmappa uten kolon er ikke en sone.
        std::fs::create_dir_all(r.join("sys/class/powercap/intel-rapl")).unwrap();
        let mut p = Powercap::new(&r);
        p.scan();
        let a = p.sample(10_000);
        assert_eq!(a.len(), 2);
        assert!(a.iter().all(|z| z.power.is_none()), "første prøve har ingen rate");
        std::fs::write(pkg.join("energy_uj"), "41000000\n").unwrap();
        let b = p.sample(11_000);
        let z0 = b.iter().find(|z| z.id == "intel-rapl:0").unwrap();
        assert_eq!(z0.power, Some(40.0));
        assert!(z0.top && z0.is_package());
        let z1 = b.iter().find(|z| z.id == "intel-rapl:0:0").unwrap();
        assert!(!z1.top);
        assert_eq!(z1.power, Some(0.0));
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn root_sperret_teller_er_ingen_feil() {
        // Som root kan alt leses; da sier testen ingenting.
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        let r = root("root");
        let d = zone(&r, "intel-rapl:0", "package-0", 1);
        std::fs::set_permissions(d.join("energy_uj"), std::fs::Permissions::from_mode(0o000)).unwrap();
        let mut p = Powercap::new(&r);
        p.scan();
        let a = p.sample(1000);
        let b = p.sample(2000);
        assert_eq!(a, b);
        assert_eq!(b[0].err.as_deref(), Some("root"));
        assert_eq!(b[0].power, None);
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn uten_powercap_er_lista_tom() {
        let mut p = Powercap::new(Path::new("/finnes/ikke"));
        p.scan();
        assert!(p.sample(0).is_empty());
    }
}
