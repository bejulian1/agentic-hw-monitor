//! Historikken fra tjenesten (`get_history`): sammenslåtte svar, øyeblikket
//! ved et tidspunkt, toppene som får markør, og farten på avspillingen.
//!
//! Tjenesten svarer på høyst 16 nøkler om gangen, så forespørselen deles
//! ([`requests`]) og svarene flettes på tid ([`Track::merge`]). Skjemaet viser
//! snittet i bøtta; det høyeste i bøtta følger med i `Tops`.

use super::model::{DiskNow, GpuNow, Machine, Moment, Tops, breakdown};
use rigg_core::power::{self, CpuSource, Facts, PowerSettings, Reading};
use rigg_core::sensor_key;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};

/// Vinduene i historikken, sekunder.
pub const WINDOWS: [i64; 4] = [3_600, 21_600, 86_400, 172_800];
/// Hele vinduet spilles av på så lang tid ved 1× (ms).
pub const PLAY_MS: f64 = 240_000.0;
pub const SPEEDS: [u32; 3] = [1, 4, 16];

/// Oppløsningen: én bøtte per punkt i historikklaget vinduet leses fra.
fn points(window: i64) -> i64 {
    match window {
        ..=21_600 => window / 10,
        _ => window / 60,
    }
}

/// Nøklene skjemaet trenger.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keys {
    /// Valgt skjermkort.
    pub gpu: Option<String>,
    /// Alle skjermkortene (effekten i summen).
    pub gpus: Vec<String>,
    /// RAPL-pakkene og CPU-sensorene i hwmon.
    pub rapl: Vec<String>,
    pub hwmon_cpu: Vec<String>,
}

const GPU_FIELDS: [&str; 12] = ["temp", "gpuUtil", "memUtil", "coreClock", "memClock", "power", "powerLimit", "fan", "fanRpm0", "fanRpm1", "vramUsed", "pcieGen"];
const CPU_LOAD: &str = "cpu/load";
const CPU_TEMP: &str = "cpu/temp";
const MEM_PCT: &str = "mem/usedPct";

fn disk_key(id: &str, field: &str) -> String {
    format!("disk/{id}/{field}")
}

impl Keys {
    fn all(&self, m: &Machine) -> Vec<String> {
        let mut out: Vec<String> = [CPU_LOAD, CPU_TEMP, MEM_PCT, "net/rx", "net/tx"].iter().map(|s| s.to_string()).collect();
        if let Some(g) = &self.gpu {
            out.extend(GPU_FIELDS.iter().map(|f| sensor_key::gpu(g, f)));
        }
        out.extend(self.gpus.iter().map(|g| sensor_key::gpu(g, "power")));
        out.extend(self.rapl.iter().chain(&self.hwmon_cpu).cloned());
        if let Some(n) = &m.net {
            out.extend(["rx", "tx"].iter().map(|d| format!("net/{}/{d}", n.iface)));
        }
        for d in &m.disks {
            out.extend(["read", "write", "busy", "temp"].iter().map(|f| disk_key(&d.id, f)));
        }
        let mut seen = BTreeSet::new();
        out.retain(|k| seen.insert(k.clone()));
        out
    }
}

/// Argumentene til `get_history`, høyst 16 nøkler i hver.
pub fn requests(window: i64, keys: &Keys, m: &Machine) -> Vec<Value> {
    keys.all(m).chunks(rigg_core::history::MAX_KEYS).map(|k| json!({"window": window, "keys": k, "points": points(window)})).collect()
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Col {
    avg: Vec<Option<f32>>,
    max: Vec<Option<f32>>,
}

/// Historikken i ett vindu.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub from: i64,
    pub to: i64,
    pub step_ms: i64,
    /// Starten på hver bøtte med data, stigende.
    pub t: Vec<i64>,
    cols: HashMap<String, Col>,
}

impl Track {
    /// Fletter svarene på tid. `None` uten et brukbart svar.
    pub fn merge(parts: &[Value]) -> Option<Track> {
        let step_ms = parts.iter().filter_map(|p| p["step"].as_f64()).fold(0.0, f64::max);
        let step_ms = (step_ms * 1000.0).round() as i64;
        if step_ms <= 0 {
            return None;
        }
        // Behold plassen til ugyldige tidspunkt så verdiene ikke forskyves.
        let times: Vec<Vec<_>> = parts.iter().map(|p| {
            p["t"].as_array().into_iter().flatten()
                .map(|x| x.as_i64().and_then(|t| t.div_euclid(step_ms).checked_mul(step_ms)))
                .collect()
        }).collect();
        let mut t: Vec<i64> = times.iter().flatten().flatten().copied().collect();
        t.sort_unstable();
        t.dedup();
        let mut out = Track {
            from: parts.iter().filter_map(|p| p["from"].as_i64()).min()?,
            to: parts.iter().filter_map(|p| p["to"].as_i64()).max()?,
            step_ms,
            t,
            cols: HashMap::new(),
        };
        for (p, times) in parts.iter().zip(times) {
            let at: Vec<Option<usize>> = times.into_iter().enumerate().map(|(i, x)| {
                let x = x?;
                // Svarene har som regel samme tidsakse.
                if out.t.get(i) == Some(&x) { Some(i) } else { out.t.binary_search(&x).ok() }
            }).collect();
            let Some(series) = p["series"].as_object() else { continue };
            for (k, s) in series {
                let read = |field: &str| {
                    let mut v = vec![None; out.t.len()];
                    for (x, i) in s[field].as_array().into_iter().flatten().zip(&at) {
                        if let (Some(x), Some(i)) = (x.as_f64(), i) {
                            v[*i] = Some(x as f32);
                        }
                    }
                    v
                };
                let c = Col { avg: read("avg"), max: read("max") };
                if c.avg.iter().any(Option::is_some) {
                    out.cols.insert(k.clone(), c);
                }
            }
        }
        Some(out)
    }

    pub fn is_empty(&self) -> bool {
        self.t.is_empty()
    }

    /// Bøtta som dekker tidspunktet. `None` i et hull (dvale, lukket tjeneste).
    pub fn index_at(&self, ms: i64) -> Option<usize> {
        let i = self.t.partition_point(|t| *t <= ms);
        let slack = self.step_ms / 2;
        if i > 0 && ms < self.t[i - 1] + self.step_ms + slack {
            return Some(i - 1);
        }
        (i < self.t.len() && self.t[i] - ms <= slack).then_some(i)
    }

    pub fn avg(&self, key: &str, i: usize) -> Option<f64> {
        self.cols.get(key)?.avg.get(i).copied().flatten().map(f64::from)
    }

    pub fn max(&self, key: &str, i: usize) -> Option<f64> {
        self.cols.get(key)?.max.get(i).copied().flatten().map(f64::from).or_else(|| self.avg(key, i))
    }

    /// Serien som (tid, snitt) til grafen.
    pub fn series(&self, key: &str) -> Vec<(i64, f64)> {
        (0..self.t.len()).filter_map(|i| Some((self.t[i], self.avg(key, i)?))).collect()
    }

    /// Verdiene ved tidspunktet. `None` uten data der.
    pub fn moment(&self, ms: i64, keys: &Keys, m: &Machine, facts: &Facts, s: &PowerSettings) -> Option<Moment> {
        let i = self.index_at(ms)?;
        let v = |k: &str| self.avg(k, i);
        let g = |f: &str| keys.gpu.as_ref().and_then(|id| v(&sensor_key::gpu(id, f)));
        let gmax = |f: &str| keys.gpu.as_ref().and_then(|id| self.max(&sensor_key::gpu(id, f), i));
        let sum = |keys: &mut dyn Iterator<Item = String>| {
            let v: Vec<f64> = keys.filter_map(|k| v(&k)).filter(|w| *w >= 0.0).collect();
            (!v.is_empty()).then(|| v.iter().sum::<f64>())
        };
        let gpu_w = sum(&mut keys.gpus.iter().map(|id| sensor_key::gpu(id, "power")));
        let rapl = sum(&mut keys.rapl.iter().cloned());
        let hwmon = sum(&mut keys.hwmon_cpu.iter().cloned());
        let cpu_src = if rapl.is_some() { Some(CpuSource::Rapl) } else { hwmon.map(|_| CpuSource::Hwmon) };
        let reading = Reading { gpu_w, cpu_w: rapl.or(hwmon), cpu_src, cpu_load: v(CPU_LOAD), mem_total_kb: m.mem_total_kb };
        let own = m.net.as_ref().map(|n| (v(&format!("net/{}/rx", n.iface)), v(&format!("net/{}/tx", n.iface)))).unwrap_or_default();
        let net_total = own.0.is_none() && own.1.is_none();
        let (rx, tx) = if net_total { (v("net/rx"), v("net/tx")) } else { own };
        let rpm = [g("fanRpm0"), g("fanRpm1")];
        Some(Moment {
            t: self.t[i],
            cpu_load: v(CPU_LOAD),
            cpu_temp: v(CPU_TEMP),
            cpu_mhz: None,
            mem_pct: v(MEM_PCT),
            gpu: GpuNow {
                temp: g("temp"),
                util: g("gpuUtil"),
                mem_util: g("memUtil"),
                core: g("coreClock"),
                mem_clock: g("memClock"),
                power: g("power"),
                limit: g("powerLimit"),
                fan: g("fan"),
                rpm: if rpm.iter().all(Option::is_none) { vec![] } else { rpm.to_vec() },
                vram_used: g("vramUsed"),
                gen_now: g("pcieGen"),
                width: None,
            },
            disks: m
                .disks
                .iter()
                .map(|d| {
                    let f = |x: &str| v(&disk_key(&d.id, x));
                    (d.id.clone(), DiskNow { read: f("read"), write: f("write"), busy: f("busy"), temp: f("temp") })
                })
                .collect(),
            rx,
            tx,
            net_total: net_total && (rx.is_some() || tx.is_some()),
            power: breakdown(&reading, facts, s),
            efficiency: s.psu_efficiency_pct,
            tops: Tops { cpu_load: self.max(CPU_LOAD, i), cpu_temp: self.max(CPU_TEMP, i), gpu_temp: gmax("temp"), gpu_util: gmax("gpuUtil"), gpu_power: gmax("power") },
        })
    }

    /// Neste tidspunkt med data fra og med `ms` (avspillingen hopper over hull).
    pub fn next_data(&self, ms: i64) -> Option<i64> {
        if self.index_at(ms).is_some() {
            return Some(ms);
        }
        self.t.get(self.t.partition_point(|t| *t <= ms)).copied()
    }

    /// Hullene i vinduet (mer enn tre bøtter uten data), som (fra, til).
    pub fn gaps(&self) -> Vec<(i64, i64)> {
        let mut out = Vec::new();
        let mut end = self.from;
        for t in self.t.iter().copied().chain([self.to]) {
            if t - end > self.step_ms * 3 {
                out.push((end, t));
            }
            end = end.max(t + self.step_ms);
        }
        out
    }
}

// ---------------------------------------------------------------- Toppene

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeakKind {
    CpuTemp,
    GpuTemp,
    CpuLoad,
    GpuPower,
}

pub const PEAKS: [PeakKind; 4] = [PeakKind::CpuTemp, PeakKind::GpuTemp, PeakKind::CpuLoad, PeakKind::GpuPower];

/// Den høyeste målte verdien i vinduet, og bøtta den sto i.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Peak {
    pub kind: PeakKind,
    pub t: i64,
    pub v: f64,
}

/// Toppene i vinduet. Like verdier: den første. Serier uten data gir ingen
/// markør.
pub fn peaks(track: &Track, gpu: Option<&str>) -> Vec<Peak> {
    PEAKS
        .iter()
        .filter_map(|kind| {
            let key = match kind {
                PeakKind::CpuTemp => CPU_TEMP.to_string(),
                PeakKind::CpuLoad => CPU_LOAD.to_string(),
                PeakKind::GpuTemp => sensor_key::gpu(gpu?, "temp"),
                PeakKind::GpuPower => sensor_key::gpu(gpu?, "power"),
            };
            let mut best: Option<Peak> = None;
            for i in 0..track.t.len() {
                let Some(v) = track.max(&key, i).filter(|v| v.is_finite()) else { continue };
                if best.is_none_or(|b| v > b.v) {
                    best = Some(Peak { kind: *kind, t: track.t[i], v });
                }
            }
            best
        })
        .collect()
}

/// Neste stilling for avspillingen etter `dt` ms på klokka. Hull hoppes over.
/// `None` når slutten er nådd.
pub fn advance(track: &Track, cursor: f64, dt: f64, speed: u32) -> Option<f64> {
    let next = cursor + dt * speed as f64 * (track.to - track.from) as f64 / PLAY_MS;
    let last = *track.t.last()? as f64;
    if next >= last {
        return None;
    }
    let ms = next as i64;
    Some(track.next_data(ms).map_or(last, |t| if t == ms { next } else { t as f64 }))
}

/// Nøklene fra prøven: alle kortene, RAPL-pakkene og CPU-sensorene i hwmon.
pub fn keys(app: &crate::state::App) -> Keys {
    let mut k = Keys { gpu: app.gpu_id(), ..Default::default() };
    k.gpus = app.data.borrow().gpus.iter().filter(|g| !g.id.is_empty()).map(|g| g.id.clone()).collect();
    if let Some(t) = app.telemetry() {
        k.rapl = t.sys.powercap.iter().filter(|z| z.is_package()).map(|z| sensor_key::rapl(&z.id)).collect();
        k.hwmon_cpu = power::hwmon_powers(&t.sys).into_iter().filter(|h| h.role == power::HwmonRole::Cpu).map(|h| h.key).collect();
    }
    k
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schematic::model::tests::sample;
    use rigg_core::history::{History, fill_synthetic};

    const NOW: i64 = 1_793_880_000_000;
    const GPU: &str = "0000:1c:00.0";

    fn part(t: &[i64], key: &str, avg: &[Option<f64>], max: &[Option<f64>]) -> Value {
        json!({"step": 60.0, "from": 0, "to": 600_000, "t": t, "series": {key: {"avg": avg, "max": max, "min": avg}}})
    }

    fn keys() -> Keys {
        Keys { gpu: Some(GPU.into()), gpus: vec![GPU.into()], ..Default::default() }
    }

    fn machine() -> Machine {
        let (sys, net, t) = sample();
        Machine::build(&sys, Some(&net), Some(&t), None, None)
    }

    #[test]
    fn forespørslene_deles_på_seksten() {
        let m = machine();
        let r = requests(172_800, &keys(), &m);
        let n: usize = r.iter().map(|q| q["keys"].as_array().unwrap().len()).sum();
        assert_eq!(n, 5 + 12 + 2 + 4 * 4, "ingen nøkler to ganger");
        assert!(r.iter().all(|q| q["keys"].as_array().unwrap().len() <= rigg_core::history::MAX_KEYS));
        assert_eq!(r[0]["points"], 2880);
        assert_eq!(points(3600), 360);
        assert_eq!(points(21_600), 2160);
    }

    #[test]
    fn svarene_flettes_på_tid_og_hull_er_hull() {
        let a = part(&[0, 60_000, 300_000], CPU_LOAD, &[Some(1.0), Some(2.0), Some(3.0)], &[Some(1.0), Some(9.0), Some(3.0)]);
        // Denne mangler bøtta på 60 s; tidene er forskjøvet inni bøtta.
        let b = part(&[1_000, 301_000], CPU_TEMP, &[Some(40.0), None], &[Some(44.0), None]);
        let t = Track::merge(&[a, b]).unwrap();
        assert_eq!(t.t, vec![0, 60_000, 300_000]);
        assert_eq!((t.avg(CPU_TEMP, 0), t.max(CPU_TEMP, 0)), (Some(40.0), Some(44.0)));
        assert_eq!(t.avg(CPU_TEMP, 1), None);
        assert_eq!(t.index_at(65_000), Some(1));
        assert_eq!(t.index_at(130_000), Some(1), "en halv bøtte slakk");
        assert_eq!(t.index_at(200_000), None, "midt i hullet");
        assert_eq!(t.index_at(290_000), Some(2));
        assert_eq!(t.next_data(200_000), Some(300_000));
        assert_eq!(t.gaps(), vec![(360_000, 600_000)]);
        assert!(Track::merge(&[]).is_none());
        assert!(Track::merge(&[json!({})]).is_none());
    }

    #[test]
    fn ugyldige_tidspunkt_forskyver_ikke_maalingene() {
        let mut a = part(&[0, 60_000, 120_000], CPU_LOAD, &[Some(5.0), Some(20.0), Some(80.0)], &[]);
        a["t"][1] = Value::Null;
        let t = Track::merge(std::slice::from_ref(&a)).unwrap();
        assert_eq!(t.t, vec![0, 120_000]);
        assert_eq!(t.avg(CPU_LOAD, 1), Some(80.0));
        a["step"] = json!(0.0001);
        assert!(Track::merge(&[a]).is_none());
    }

    #[test]
    fn toppene_bruker_maks_i_bøtta_og_den_første() {
        let a = part(&[0, 60_000, 120_000], CPU_LOAD, &[Some(50.0), Some(20.0), Some(50.0)], &[Some(60.0), Some(97.0), Some(97.0)]);
        let t = Track::merge(&[a]).unwrap();
        let p = peaks(&t, None);
        assert_eq!(p, vec![Peak { kind: PeakKind::CpuLoad, t: 60_000, v: 97.0 }], "serier uten data får ingen markør");
    }

    #[test]
    fn øyeblikket_i_syntetisk_historikk() {
        let mut h = History::new(None);
        fill_synthetic(&mut h, NOW, 48, GPU);
        let m = machine();
        let parts: Vec<Value> = requests(172_800, &keys(), &m)
            .iter()
            .map(|q| {
                let k: Vec<String> = q["keys"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect();
                serde_json::to_value(h.query(NOW, q["window"].as_i64().unwrap(), &k, q["points"].as_u64().unwrap() as usize)).unwrap()
            })
            .collect();
        let t = Track::merge(&parts).unwrap();
        assert_eq!(t.step_ms, 60_000);
        let facts = Facts::default();
        let s = PowerSettings::default();
        let p = peaks(&t, Some(GPU));
        assert_eq!(p.len(), 4);
        let hot = p.iter().find(|p| p.kind == PeakKind::GpuTemp).unwrap();
        let at = t.moment(hot.t, &keys(), &m, &facts, &s).unwrap();
        assert_eq!(at.t, hot.t, "markøren hopper til bøtta med toppen");
        assert!((at.tops.gpu_temp.unwrap() - hot.v).abs() < 0.01);
        assert!(at.gpu.temp.unwrap() <= hot.v + 0.01);
        // Uten historikk for diskene og viftene finnes det ingen verdi.
        assert_eq!(at.disk("N"), DiskNow::default());
        assert!(at.gpu.rpm.is_empty() && at.gpu.width.is_none() && at.cpu_mhz.is_none());
        assert!(at.net_total && at.rx.is_some());
        assert!(at.power.is_some());
        // Hullet for sju timer siden viser ingen data, og avspillingen hopper over det.
        let hole = NOW - 7 * 3_600_000 + 20 * 60_000;
        assert!(t.moment(hole, &keys(), &m, &facts, &s).is_none());
        assert_eq!(t.gaps().len(), 1);
        let start = NOW - 7 * 3_600_000 + 5 * 60_000;
        let jumped = advance(&t, start as f64, 100.0, 1).unwrap();
        assert!(jumped as i64 >= NOW - 7 * 3_600_000 + 39 * 60_000);
    }

    #[test]
    fn avspillingen_går_i_valgt_fart_og_stopper_på_slutten() {
        let ts: Vec<i64> = (0..10).map(|i| i * 60_000).collect();
        let v: Vec<Option<f64>> = vec![Some(1.0); 10];
        let t = Track::merge(&[part(&ts, CPU_LOAD, &v, &v)]).unwrap();
        assert_eq!(advance(&t, 0.0, 1_000.0, 1), Some(2_500.0), "600 s på 240 s");
        assert_eq!(advance(&t, 0.0, 1_000.0, 16), Some(40_000.0));
        assert_eq!(advance(&t, 539_000.0, 1_000.0, 4), None);
        assert_eq!(advance(&Track::default(), 0.0, 1.0, 1), None);
    }
}
