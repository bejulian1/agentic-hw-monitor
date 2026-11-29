//! Wattmåleren: effekt og energi per komponent, ren og testbar.
//!
//! Siden skiller hele veien mellom to slags tall:
//!
//! - **Målt:** en sensor har levert verdien. Skjermkortet fra NVML
//!   (`GpuSample::power`) og prosessorpakken fra powercap/RAPL når Linux lar
//!   en vanlig bruker lese `energy_uj` (`SysSample::powercap`).
//! - **Estimat:** regnet ut fra faste antakelser som brukeren kan endre
//!   ([`PowerSettings`]): CPU skalert med målt last mellom hvile og TDP, minne
//!   per 8 GB, disker per type, hovedkort og vifter som fast last, og tapet i
//!   strømforsyningen fra virkningsgraden.
//!
//! Energien regnes med trapesregelen over faktisk tid mellom prøvene
//! ([`Integrator`]). Et hull lengre enn [`gap_limit_ms`] (dvale, lukket
//! tjeneste, klokkehopp) teller ikke, så energien blåses aldri opp av tid uten
//! prøver. Historikken fra tjenesten summeres bøtte for bøtte
//! ([`summarize_history`]): hver bøtte med data teller som én bøttelengde.

use crate::fmt as F;
use serde::{Deserialize, Serialize};

/// Lengste avstand mellom to prøver som integreres (ms). Lengre hull er dvale,
/// en lukket app eller et klokkehopp, og teller ikke.
pub const MAX_GAP_MS: i64 = 10_000;

/// Grensen for et hull med gitt takt: minst [`MAX_GAP_MS`], og minst tre
/// ganger takten (bakgrunnsopptak hvert 5. s er ikke et brudd).
pub fn gap_limit_ms(interval_ms: u32) -> i64 {
    MAX_GAP_MS.max(3 * interval_ms as i64)
}

/// TDP når modellen ikke står i tabellen (`cpu_specs`), W.
pub const FALLBACK_TDP_W: f64 = 65.0;
/// Hvile som andel av TDP når brukeren ikke har satt hvile selv.
pub const IDLE_SHARE: f64 = 0.15;

// ---------------------------------------------------------------- Innstillinger

/// Antakelsene bak estimatene og strømprisen (`ui.json` › `power`). Felt som
/// mangler i eldre filer får standardverdien.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PowerSettings {
    /// TDP for prosessoren, W. `None`: fra modelltabellen, ellers 65 W.
    pub cpu_tdp_w: Option<f64>,
    /// Prosessoren i hvile, W. `None`: 15 % av TDP.
    pub cpu_idle_w: Option<f64>,
    /// Minne, W per 8 GB.
    pub ram_w_per_8gb: f64,
    /// Per disk, W.
    pub nvme_w: f64,
    pub ssd_w: f64,
    pub hdd_w: f64,
    /// Hovedkort, brikkesett, vifter og USB, W.
    pub board_w: f64,
    /// Strømforsyningens virkningsgrad, %.
    pub psu_efficiency_pct: f64,
    /// Strømpris per kWh. 0 skjuler kostnaden.
    pub price_per_kwh: f64,
    /// Valuta for prisen («kr», «€»), høyst 8 tegn.
    pub currency: String,
}

impl Default for PowerSettings {
    fn default() -> Self {
        PowerSettings {
            cpu_tdp_w: None,
            cpu_idle_w: None,
            ram_w_per_8gb: 1.5,
            nvme_w: 3.0,
            ssd_w: 1.5,
            hdd_w: 5.0,
            board_w: 30.0,
            psu_efficiency_pct: 88.0,
            price_per_kwh: 1.20,
            currency: "kr".into(),
        }
    }
}

/// Feltene i `power` med grenser: (JSON-navn, laveste, høyeste).
pub const LIMITS: [(&str, f64, f64); 10] = [
    ("cpuTdpW", 5.0, 400.0),
    ("cpuIdleW", 0.0, 200.0),
    ("ramWPer8gb", 0.0, 20.0),
    ("nvmeW", 0.0, 30.0),
    ("ssdW", 0.0, 30.0),
    ("hddW", 0.0, 30.0),
    ("boardW", 0.0, 300.0),
    ("psuEfficiencyPct", 50.0, 99.0),
    ("pricePerKwh", 0.0, 100.0),
    ("currency", 0.0, 8.0),
];

/// Grensene for ett felt.
pub fn limits(key: &str) -> (f64, f64) {
    LIMITS.iter().find(|l| l.0 == key).map(|l| (l.1, l.2)).unwrap_or((0.0, 0.0))
}

impl PowerSettings {
    /// Fletter inn en delvis `power`-endring. Tall klemmes til grensene og
    /// rundes til to desimaler. `null` for TDP eller hvile gir automatisk verdi.
    pub fn merge(&self, p: &serde_json::Value) -> Result<PowerSettings, String> {
        let Some(o) = p.as_object() else { return Err(crate::tr!("power må være et objekt").into()) };
        let mut s = self.clone();
        for (k, v) in o {
            if k == "currency" {
                let Some(c) = v.as_str() else { return Err(crate::tr!("Valutaen må være tekst").into()) };
                let c = c.trim();
                if c.chars().count() > 8 || c.chars().any(char::is_control) {
                    return Err(crate::tr!("Valutaen kan ha høyst 8 tegn").into());
                }
                s.currency = c.to_string();
                continue;
            }
            let Some((_, lo, hi)) = LIMITS.iter().find(|l| l.0 == k.as_str()) else { continue };
            let n = if v.is_null() && matches!(k.as_str(), "cpuTdpW" | "cpuIdleW") {
                None
            } else {
                let Some(n) = v.as_f64().filter(|n| n.is_finite()) else { return Err(crate::trf!("{felt} må være et tall", felt = k)) };
                Some((n.clamp(*lo, *hi) * 100.0).round() / 100.0)
            };
            match k.as_str() {
                "cpuTdpW" => s.cpu_tdp_w = n,
                "cpuIdleW" => s.cpu_idle_w = n,
                "ramWPer8gb" => s.ram_w_per_8gb = n.unwrap_or_default(),
                "nvmeW" => s.nvme_w = n.unwrap_or_default(),
                "ssdW" => s.ssd_w = n.unwrap_or_default(),
                "hddW" => s.hdd_w = n.unwrap_or_default(),
                "boardW" => s.board_w = n.unwrap_or_default(),
                "psuEfficiencyPct" => s.psu_efficiency_pct = n.unwrap_or(88.0),
                _ => s.price_per_kwh = n.unwrap_or_default(),
            }
        }
        Ok(s)
    }

    /// TDP som brukes: brukerens, modelltabellens eller 65 W.
    pub fn tdp(&self, spec_tdp: Option<f64>) -> f64 {
        self.cpu_tdp_w.or(spec_tdp).unwrap_or(FALLBACK_TDP_W)
    }

    /// Hvile som brukes, aldri over TDP.
    pub fn idle(&self, spec_tdp: Option<f64>) -> f64 {
        let tdp = self.tdp(spec_tdp);
        self.cpu_idle_w.unwrap_or((tdp * IDLE_SHARE).round()).min(tdp)
    }

    /// Virkningsgraden som brøk (0,5–0,99).
    pub fn efficiency(&self) -> f64 {
        (self.psu_efficiency_pct.clamp(50.0, 99.0)) / 100.0
    }
}

// ---------------------------------------------------------------- Komponentene

/// Hvor tallet kommer fra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// En sensor har levert verdien.
    Measured,
    /// Regnet ut fra antakelsene i [`PowerSettings`].
    Estimated,
    /// Ingen sensor og intet grunnlag (ingen skjermkortmåling).
    Missing,
}

/// Radene i komponenttabellen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Gpu,
    Cpu,
    Ram,
    Disks,
    Board,
    PsuLoss,
}

pub const PARTS: [Part; 6] = [Part::Gpu, Part::Cpu, Part::Ram, Part::Disks, Part::Board, Part::PsuLoss];

impl Part {
    pub fn index(self) -> usize {
        PARTS.iter().position(|p| *p == self).unwrap_or(0)
    }
}

/// Disktypene som har hver sin antatte effekt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskKind {
    Nvme,
    Ssd,
    Hdd,
}

impl DiskKind {
    /// Fra `Disk::kind` («NVMe», «SSD», «HDD») eller kjernenavnet. Ukjent
    /// type regnes som SSD.
    pub fn guess(kind: Option<&str>, kernel_name: &str) -> DiskKind {
        match kind {
            Some("NVMe") => DiskKind::Nvme,
            Some("HDD") => DiskKind::Hdd,
            Some("SSD") => DiskKind::Ssd,
            _ if kernel_name.starts_with("nvme") => DiskKind::Nvme,
            _ => DiskKind::Ssd,
        }
    }
}

/// Faste fakta om maskinen som estimatene trenger.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    /// TDP fra modelltabellen (`cpu_specs`), W.
    pub spec_tdp: Option<f64>,
    pub disks: Vec<DiskKind>,
}

/// Det som er målt i én prøve (eller ett bøttesnitt i historikken).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reading {
    /// Summen av NVML-effekten for alle skjermkortene, W.
    pub gpu_w: Option<f64>,
    /// Målt prosessor, W: RAPL-pakkene, ellers CPU-sensorene i hwmon.
    pub cpu_w: Option<f64>,
    /// Hvor `cpu_w` kommer fra.
    pub cpu_src: Option<CpuSource>,
    /// CPU-last, %.
    pub cpu_load: Option<f64>,
    /// Minne i alt, kB.
    pub mem_total_kb: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub part: Part,
    pub w: Option<f64>,
    pub source: Source,
}

/// Fordelingen på komponentene i ett øyeblikk.
#[derive(Clone, Debug, PartialEq)]
pub struct Breakdown {
    pub rows: [Row; 6],
    /// Summen av det som er målt (`None` når ingenting er målt).
    pub measured_w: Option<f64>,
    /// Internt forbruk (DC) fra strømforsyningen: målt + estimert.
    pub dc_w: f64,
    /// Fra vegguttaket: DC / virkningsgrad.
    pub wall_w: f64,
}

impl Breakdown {
    pub fn row(&self, p: Part) -> &Row {
        &self.rows[p.index()]
    }
}

fn ok(v: Option<f64>) -> Option<f64> {
    v.filter(|v| v.is_finite() && *v >= 0.0)
}

/// CPU fra last: hvile ved 0 %, TDP ved 100 %.
pub fn cpu_estimate(load_pct: f64, idle_w: f64, tdp_w: f64) -> f64 {
    let f = (load_pct / 100.0).clamp(0.0, 1.0);
    idle_w + (tdp_w - idle_w).max(0.0) * f
}

/// Minnet fra størrelsen: W per påbegynte 8 GB (avrundet til nærmeste hele 8 GB, minst én).
pub fn ram_estimate(mem_total_kb: Option<f64>, w_per_8gb: f64) -> Option<f64> {
    let kb = ok(mem_total_kb)?;
    let gib = kb / (1024.0 * 1024.0);
    let blocks = (gib / 8.0).round().max(1.0);
    Some(blocks * w_per_8gb)
}

pub fn disk_estimate(disks: &[DiskKind], s: &PowerSettings) -> f64 {
    disks
        .iter()
        .map(|d| match d {
            DiskKind::Nvme => s.nvme_w,
            DiskKind::Ssd => s.ssd_w,
            DiskKind::Hdd => s.hdd_w,
        })
        .sum()
}

/// Fordeler én prøve på komponentene.
pub fn breakdown(r: &Reading, facts: &Facts, s: &PowerSettings) -> Breakdown {
    let gpu = match ok(r.gpu_w) {
        Some(w) => Row { part: Part::Gpu, w: Some(w), source: Source::Measured },
        None => Row { part: Part::Gpu, w: None, source: Source::Missing },
    };
    let cpu = match (ok(r.cpu_w), ok(r.cpu_load)) {
        (Some(w), _) => Row { part: Part::Cpu, w: Some(w), source: Source::Measured },
        (None, Some(load)) => Row { part: Part::Cpu, w: Some(cpu_estimate(load, s.idle(facts.spec_tdp), s.tdp(facts.spec_tdp))), source: Source::Estimated },
        (None, None) => Row { part: Part::Cpu, w: Some(s.idle(facts.spec_tdp)), source: Source::Estimated },
    };
    let ram = Row { part: Part::Ram, w: ram_estimate(r.mem_total_kb, s.ram_w_per_8gb), source: Source::Estimated };
    let disks = Row { part: Part::Disks, w: Some(disk_estimate(&facts.disks, s)), source: Source::Estimated };
    let board = Row { part: Part::Board, w: Some(s.board_w), source: Source::Estimated };
    let parts = [gpu, cpu, ram, disks, board];
    let dc: f64 = parts.iter().filter_map(|r| r.w).sum();
    let wall = dc / s.efficiency();
    let measured: Vec<f64> = parts.iter().filter(|r| r.source == Source::Measured).filter_map(|r| r.w).collect();
    let loss = Row { part: Part::PsuLoss, w: Some(wall - dc), source: Source::Estimated };
    Breakdown { rows: [gpu, cpu, ram, disks, board, loss], measured_w: (!measured.is_empty()).then(|| measured.iter().sum()), dc_w: dc, wall_w: wall }
}

// ---------------------------------------------------------------- Integrasjon

/// Energi over tid fra prøver: trapesregelen over faktisk tid, med hull
/// lengre enn grensen utelatt.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Integrator {
    last: Option<(i64, f64)>,
    energy_wh: f64,
    covered_ms: i64,
    min: Option<f64>,
    max: Option<f64>,
    now: Option<f64>,
    /// Hull som ikke ble talt med (dvale, klokkehopp, manglende verdi).
    pub gaps: u32,
}

impl Integrator {
    /// Én prøve: `t` i ms, `w` i watt (`None` bryter kjeden).
    pub fn push(&mut self, t: i64, w: Option<f64>, max_gap_ms: i64) {
        let Some(w) = ok(w) else {
            if self.last.take().is_some() {
                self.gaps += 1;
            }
            self.now = None;
            return;
        };
        if let Some((t0, w0)) = self.last {
            let dt = t - t0;
            if dt == 0 {
                return; // samme prøve to ganger
            }
            if dt > 0 && dt <= max_gap_ms {
                self.energy_wh += (w0 + w) / 2.0 * dt as f64 / 3_600_000.0;
                self.covered_ms += dt;
            } else {
                self.gaps += 1;
            }
        }
        self.last = Some((t, w));
        self.now = Some(w);
        self.min = Some(self.min.map_or(w, |m| m.min(w)));
        self.max = Some(self.max.map_or(w, |m| m.max(w)));
    }

    pub fn energy_wh(&self) -> f64 {
        self.energy_wh
    }

    /// Tiden som er integrert, ms (uten hullene).
    pub fn covered_ms(&self) -> i64 {
        self.covered_ms
    }

    /// Tidsvektet snitt over den integrerte tiden.
    pub fn avg_w(&self) -> Option<f64> {
        (self.covered_ms > 0).then(|| self.energy_wh * 3_600_000.0 / self.covered_ms as f64)
    }

    pub fn min_w(&self) -> Option<f64> {
        self.min
    }

    pub fn max_w(&self) -> Option<f64> {
        self.max
    }

    pub fn now_w(&self) -> Option<f64> {
        self.now
    }
}

/// Økten: én integrator per komponent pluss summene.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    pub parts: [Integrator; 6],
    pub measured: Integrator,
    pub dc: Integrator,
    pub wall: Integrator,
    /// Første prøve etter start eller tilbakestilling (ms).
    pub started: Option<i64>,
    /// Kilden per komponent i siste prøve.
    pub sources: [Option<Source>; 6],
    /// Målte hwmon-sensorer utenfor summen, etter sensornøkkel.
    pub extras: std::collections::BTreeMap<String, Integrator>,
}

impl Session {
    pub fn push(&mut self, t: i64, b: &Breakdown, max_gap_ms: i64) {
        self.started.get_or_insert(t);
        for (i, r) in b.rows.iter().enumerate() {
            self.parts[i].push(t, r.w, max_gap_ms);
            self.sources[i] = Some(r.source);
        }
        self.measured.push(t, b.measured_w, max_gap_ms);
        self.dc.push(t, Some(b.dc_w), max_gap_ms);
        self.wall.push(t, Some(b.wall_w), max_gap_ms);
    }

    /// Sensorene utenfor summen. De som mangler i prøven, bryter sin kjede.
    pub fn push_extras(&mut self, t: i64, extras: &[Extra], max_gap_ms: i64) {
        for e in extras {
            self.extras.entry(e.sensor.key.clone()).or_default().push(t, Some(e.sensor.w), max_gap_ms);
        }
        for (k, i) in self.extras.iter_mut() {
            if !extras.iter().any(|e| &e.sensor.key == k) {
                i.push(t, None, max_gap_ms);
            }
        }
    }

    pub fn reset(&mut self) {
        *self = Session::default();
    }
}

// ---------------------------------------------------------------- Historikken

/// Ett tidsvindu fra `get_history` med bøttesnitt (summert over kortene).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HistoryWindow {
    /// Sekunder per bøtte.
    pub step_s: f64,
    pub gpu_w: Vec<Option<f64>>,
    pub cpu_w: Vec<Option<f64>>,
    pub cpu_load: Vec<Option<f64>>,
}

/// Summen for et vindu.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HistorySummary {
    /// Tid med en måling (minst én målt komponent), s.
    pub measured_s: f64,
    /// Målt energi (bare målte komponenter), Wh.
    pub measured_wh: f64,
    /// Tid med data i det hele tatt (også bare CPU-last), s.
    pub covered_s: f64,
    /// Snitt over tiden med data, per komponent og for vegguttaket (estimat).
    pub part_avg_w: [Option<f64>; 6],
    pub wall_avg_w: Option<f64>,
}

impl HistorySummary {
    pub fn measured_avg_w(&self) -> Option<f64> {
        (self.measured_s > 0.0).then(|| self.measured_wh * 3600.0 / self.measured_s)
    }
}

/// Summerer et vindu bøtte for bøtte. Hver bøtte med data teller som én
/// bøttelengde; bøtter uten data er hull og teller ikke.
pub fn summarize_history(h: &HistoryWindow, facts: &Facts, s: &PowerSettings, mem_total_kb: Option<f64>) -> HistorySummary {
    let n = h.gpu_w.len().max(h.cpu_w.len()).max(h.cpu_load.len());
    let at = |v: &[Option<f64>], i: usize| ok(v.get(i).copied().flatten());
    let step = if h.step_s.is_finite() && h.step_s > 0.0 { h.step_s } else { 0.0 };
    let mut out = HistorySummary::default();
    let mut part_wh = [0.0; 6];
    // Bøtter der komponenten hadde en verdi (skjermkortet kan mangle).
    let mut part_n = [0usize; 6];
    let mut wall_wh = 0.0;
    for i in 0..n {
        let r = Reading { gpu_w: at(&h.gpu_w, i), cpu_w: at(&h.cpu_w, i), cpu_src: None, cpu_load: at(&h.cpu_load, i), mem_total_kb };
        if r.gpu_w.is_none() && r.cpu_w.is_none() && r.cpu_load.is_none() {
            continue;
        }
        let b = breakdown(&r, facts, s);
        out.covered_s += step;
        for (k, row) in b.rows.iter().enumerate() {
            if let Some(w) = row.w {
                part_wh[k] += w * step / 3600.0;
                part_n[k] += 1;
            }
        }
        wall_wh += b.wall_w * step / 3600.0;
        if let Some(m) = b.measured_w {
            out.measured_s += step;
            out.measured_wh += m * step / 3600.0;
        }
    }
    if out.covered_s > 0.0 {
        for (k, wh) in part_wh.iter().enumerate() {
            // Snittet er over hele tiden med data (et kort som manglet en
            // stund trakk 0 W da), men uten en eneste verdi er det ukjent.
            out.part_avg_w[k] = (part_n[k] > 0).then(|| wh * 3600.0 / out.covered_s);
        }
        out.wall_avg_w = Some(wall_wh * 3600.0 / out.covered_s);
    }
    out
}

/// Første serie der den har en verdi, ellers den andre (RAPL foran hwmon).
pub fn prefer_series(first: &[Option<f64>], second: &[Option<f64>]) -> Vec<Option<f64>> {
    let n = first.len().max(second.len());
    (0..n).map(|i| ok(first.get(i).copied().flatten()).or_else(|| ok(second.get(i).copied().flatten()))).collect()
}

/// Vegganslaget for ett punkt i grafen: skjermkortene, RAPL-pakkene og
/// CPU-sensorene i hwmon (bare der RAPL mangler) og CPU-lasten. `None` når
/// punktet ikke har noe av dette (et hull).
pub fn wall_estimate(gpu: &[Option<f64>], rapl: &[Option<f64>], hwmon_cpu: &[Option<f64>], load: Option<f64>, mem_total_kb: Option<f64>, facts: &Facts, s: &PowerSettings) -> Option<f64> {
    let sum = |v: &[Option<f64>]| -> Option<f64> {
        let w: Vec<f64> = v.iter().filter_map(|x| ok(*x)).collect();
        (!w.is_empty()).then(|| w.iter().sum())
    };
    let gpu_w = sum(gpu);
    let (cpu_w, cpu_src) = match (sum(rapl), sum(hwmon_cpu)) {
        (Some(w), _) => (Some(w), Some(CpuSource::Rapl)),
        (None, Some(w)) => (Some(w), Some(CpuSource::Hwmon)),
        _ => (None, None),
    };
    let load = ok(load);
    if gpu_w.is_none() && cpu_w.is_none() && load.is_none() {
        return None;
    }
    Some(breakdown(&Reading { gpu_w, cpu_w, cpu_src, cpu_load: load, mem_total_kb }, facts, s).wall_w)
}

// ---------------------------------------------------------------- hwmon

/// Hva en effektsensor i hwmon måler, ut fra brikken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HwmonRole {
    /// Prosessorpakken (zenpower, fam15h_power …): målt CPU når RAPL mangler.
    Cpu,
    /// Et skjermkort (amdgpu, nouveau …): telles ikke, skjermkortet måles via NVML.
    Gpu,
    /// Hele strømforsyningen (corsairpsu, PMBus): telles ikke, ville telt dobbelt.
    Psu,
    /// Alt annet (pumper, viftekontrollere …): kan overlappe hovedkortanslaget.
    Other,
}

const CPU_CHIPS: [&str; 6] = ["zenpower", "zenergy", "amd_energy", "fam15h_power", "k10temp", "coretemp"];
const GPU_CHIPS: [&str; 6] = ["amdgpu", "radeon", "nouveau", "nvidia", "i915", "xe"];
const PSU_CHIPS: [&str; 9] = ["corsairpsu", "corsair-psu", "corsair_psu", "pmbus", "ibm-cffps", "fsp3y", "dps920ab", "bel-pfe", "inspur-ipsps"];

fn chip_is(chip: &str, list: &[&str]) -> bool {
    let c = chip.to_ascii_lowercase();
    list.iter().any(|x| c == *x || c.strip_prefix(x).is_some_and(|r| r.starts_with('_') || r.starts_with('-')))
}

pub fn hwmon_role(chip: &str) -> HwmonRole {
    if chip_is(chip, &CPU_CHIPS) {
        HwmonRole::Cpu
    } else if chip_is(chip, &GPU_CHIPS) {
        HwmonRole::Gpu
    } else if chip_is(chip, &PSU_CHIPS) {
        HwmonRole::Psu
    } else {
        HwmonRole::Other
    }
}

/// Hvor den målte prosessoreffekten kommer fra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CpuSource {
    Rapl,
    Hwmon,
}

/// Én effektsensor i hwmon med en verdi.
#[derive(Clone, Debug, PartialEq)]
pub struct HwmonPower {
    /// Sensornøkkelen: `hwmon/zenpower/power1`.
    pub key: String,
    /// Brikken («zenpower») og sensorens navn («SVI2_P_Core»).
    pub chip: String,
    pub label: String,
    pub w: f64,
    pub role: HwmonRole,
}

/// Effektsensorene i en prøve (verdier i W, negative og ugyldige utelatt).
pub fn hwmon_powers(sys: &crate::model::SysSample) -> Vec<HwmonPower> {
    let mut out = Vec::new();
    for (d, name) in sys.hwmon.iter().zip(crate::sensor_key::hwmon_names(sys)) {
        for x in d.sensors.iter().filter(|x| x.kind == "power") {
            let Some(w) = ok(x.value) else { continue };
            out.push(HwmonPower { key: format!("hwmon/{name}/{}", x.key), chip: d.name.clone(), label: x.label.clone(), w, role: hwmon_role(&d.name) });
        }
    }
    out
}

/// Målt prosessor: RAPL-pakkene, ellers summen av CPU-sensorene i hwmon.
/// Aldri begge, så prosessoren ikke telles to ganger.
pub fn measured_cpu(rapl_w: Option<f64>, hwmon: &[HwmonPower]) -> (Option<f64>, Option<CpuSource>) {
    if let Some(w) = ok(rapl_w) {
        return (Some(w), Some(CpuSource::Rapl));
    }
    let cpu: Vec<f64> = hwmon.iter().filter(|h| h.role == HwmonRole::Cpu).map(|h| h.w).collect();
    if cpu.is_empty() { (None, None) } else { (Some(cpu.iter().sum()), Some(CpuSource::Hwmon)) }
}

/// Hvorfor en målt sensor står utenfor summen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtraReason {
    /// En CPU-sensor mens RAPL allerede gir prosessoren.
    RaplUsed,
    Gpu,
    Psu,
    Other,
}

/// En målt sensor som vises for seg og ikke inngår i summene.
#[derive(Clone, Debug, PartialEq)]
pub struct Extra {
    pub sensor: HwmonPower,
    pub reason: ExtraReason,
}

/// Sensorene utenfor summen: alle unntatt CPU-sensorene som gir `cpu_w`.
pub fn extras(hwmon: &[HwmonPower], cpu_src: Option<CpuSource>) -> Vec<Extra> {
    hwmon
        .iter()
        .filter_map(|h| {
            let reason = match h.role {
                HwmonRole::Cpu if cpu_src == Some(CpuSource::Hwmon) => return None,
                HwmonRole::Cpu => ExtraReason::RaplUsed,
                HwmonRole::Gpu => ExtraReason::Gpu,
                HwmonRole::Psu => ExtraReason::Psu,
                HwmonRole::Other => ExtraReason::Other,
            };
            Some(Extra { sensor: h.clone(), reason })
        })
        .collect()
}

/// Summerer serier med samme tidspunkter (flere skjermkort): `None` bare der
/// ingen av dem har en verdi.
pub fn sum_series(list: &[Vec<Option<f64>>]) -> Vec<Option<f64>> {
    let n = list.iter().map(Vec::len).max().unwrap_or(0);
    (0..n)
        .map(|i| {
            let vals: Vec<f64> = list.iter().filter_map(|s| ok(s.get(i).copied().flatten())).collect();
            (!vals.is_empty()).then(|| vals.iter().sum())
        })
        .collect()
}

// ---------------------------------------------------------------- Oppetid og kostnad

/// Energi over tid med et snitt: `avg_w × sekunder`, Wh.
pub fn energy_over(avg_w: f64, seconds: f64) -> f64 {
    avg_w * seconds.max(0.0) / 3600.0
}

/// kWh per døgn med et snitt.
pub fn per_day_kwh(avg_w: f64) -> f64 {
    avg_w * 24.0 / 1000.0
}

/// kWh per 30 døgn med et snitt.
pub fn per_month_kwh(avg_w: f64) -> f64 {
    per_day_kwh(avg_w) * 30.0
}

/// Kostnaden for energien, eller `None` når prisen er 0.
pub fn cost(wh: f64, price_per_kwh: f64) -> Option<f64> {
    (price_per_kwh > 0.0).then(|| wh / 1000.0 * price_per_kwh)
}

/// Grunnlaget for anslaget over oppetiden.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Basis {
    /// Historikken for vinduet (sekunder) med så mye data (s).
    History { window_s: i64, covered_s: f64 },
    /// Økten med så mye tid (s).
    Session { covered_s: f64 },
}

/// Velger grunnlaget med mest data: historikken når den dekker mer enn økten.
/// `history`: (vindu i s, sum) for vinduene som er hentet, minste først.
pub fn pick_basis(uptime_s: Option<f64>, session_s: f64, history: &[(i64, HistorySummary)]) -> (Basis, Option<&HistorySummary>) {
    let up = uptime_s.unwrap_or(0.0);
    let best = history.iter().find(|(w, _)| *w as f64 >= up).or(history.last());
    match best {
        Some((w, h)) if h.covered_s > session_s && h.wall_avg_w.is_some() => (Basis::History { window_s: *w, covered_s: h.covered_s }, Some(h)),
        _ => (Basis::Session { covered_s: session_s }, None),
    }
}

// ---------------------------------------------------------------- Visning

/// «842 Wh», «12,4 Wh», «1,23 kWh».
pub fn energy(wh: Option<f64>) -> String {
    let Some(wh) = wh.filter(|v| v.is_finite()) else { return F::DASH.into() };
    // 999,6 Wh avrundes til «1 000 Wh»; vis det som kWh.
    if wh.abs() >= 999.5 {
        F::with_unit(F::num(Some(wh / 1000.0), if wh.abs() >= 100_000.0 { 0 } else { 2 }), "kWh")
    } else {
        F::with_unit(F::num(Some(wh), if wh.abs() >= 99.95 { 0 } else { 1 }), "Wh")
    }
}

/// «1,20 kr»: pris med valuta, eller bare tallet uten valuta.
pub fn money(v: Option<f64>, currency: &str) -> String {
    let t = F::num(v, 2);
    if currency.is_empty() { t } else { F::with_unit(t, currency) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn trapes_over_faktisk_tid() {
        let mut i = Integrator::default();
        i.push(0, Some(100.0), MAX_GAP_MS);
        i.push(1000, Some(200.0), MAX_GAP_MS);
        // (100 + 200) / 2 W i 1 s = 150 J = 150 / 3600 Wh.
        assert!(close(i.energy_wh(), 150.0 / 3600.0));
        assert_eq!(i.covered_ms(), 1000);
        assert!(close(i.avg_w().unwrap(), 150.0));
        // Ujevn takt: 2,5 s med 200 W.
        i.push(3500, Some(200.0), MAX_GAP_MS);
        assert!(close(i.energy_wh(), (150.0 + 500.0) / 3600.0));
        assert_eq!(i.min_w(), Some(100.0));
        assert_eq!(i.max_w(), Some(200.0));
        assert_eq!(i.now_w(), Some(200.0));
        // Én time med 100 W er 100 Wh.
        let mut h = Integrator::default();
        for s in 0..=3600 {
            h.push(s * 1000, Some(100.0), MAX_GAP_MS);
        }
        assert!(close(h.energy_wh(), 100.0));
        assert!(close(h.avg_w().unwrap(), 100.0));
    }

    #[test]
    fn dvale_og_klokkehopp_blaaser_ikke_opp_energien() {
        let mut i = Integrator::default();
        i.push(0, Some(100.0), MAX_GAP_MS);
        i.push(1000, Some(100.0), MAX_GAP_MS);
        // Maskinen sov i 8 timer.
        i.push(1000 + 8 * 3600 * 1000, Some(100.0), MAX_GAP_MS);
        assert!(close(i.energy_wh(), 100.0 / 3600.0), "bare sekundet før dvalen teller");
        assert_eq!(i.covered_ms(), 1000);
        assert_eq!(i.gaps, 1);
        // Etter dvalen fortsetter tellingen fra den nye prøven.
        i.push(2000 + 8 * 3600 * 1000, Some(100.0), MAX_GAP_MS);
        assert_eq!(i.covered_ms(), 2000);
        // Klokka går baklengs: ingen negativ energi.
        i.push(500, Some(100.0), MAX_GAP_MS);
        assert_eq!(i.covered_ms(), 2000);
        assert_eq!(i.gaps, 2);
        // Samme prøve to ganger teller ikke.
        let e = i.energy_wh();
        i.push(500, Some(100.0), MAX_GAP_MS);
        assert!(close(i.energy_wh(), e));
    }

    #[test]
    fn manglende_og_ugyldige_verdier_bryter_kjeden() {
        let mut i = Integrator::default();
        i.push(0, Some(50.0), MAX_GAP_MS);
        i.push(1000, None, MAX_GAP_MS);
        i.push(2000, Some(50.0), MAX_GAP_MS);
        assert_eq!(i.covered_ms(), 0, "ingen bro over en manglende prøve");
        assert_eq!(i.now_w(), Some(50.0));
        i.push(3000, Some(f64::NAN), MAX_GAP_MS);
        i.push(4000, Some(-5.0), MAX_GAP_MS);
        assert_eq!(i.now_w(), None);
        assert_eq!(i.min_w(), Some(50.0));
        assert_eq!(Integrator::default().avg_w(), None);
    }

    #[test]
    fn hullgrensen_foelger_takten() {
        assert_eq!(gap_limit_ms(1000), 10_000);
        assert_eq!(gap_limit_ms(5000), 15_000);
        let mut i = Integrator::default();
        i.push(0, Some(10.0), gap_limit_ms(5000));
        i.push(5000, Some(10.0), gap_limit_ms(5000));
        assert_eq!(i.covered_ms(), 5000, "bakgrunnsopptak hvert 5. s er ikke et hull");
    }

    #[test]
    fn cpu_skaleres_med_last_mellom_hvile_og_tdp() {
        assert!(close(cpu_estimate(0.0, 15.0, 105.0), 15.0));
        assert!(close(cpu_estimate(50.0, 15.0, 105.0), 60.0));
        assert!(close(cpu_estimate(100.0, 15.0, 105.0), 105.0));
        assert!(close(cpu_estimate(140.0, 15.0, 105.0), 105.0), "last over 100 % klemmes");
        let s = PowerSettings::default();
        assert_eq!(s.tdp(Some(105.0)), 105.0);
        assert_eq!(s.tdp(None), FALLBACK_TDP_W);
        assert_eq!(s.idle(Some(105.0)), 16.0, "15 % av 105 W, avrundet");
        let own = PowerSettings { cpu_tdp_w: Some(95.0), cpu_idle_w: Some(200.0), ..Default::default() };
        assert_eq!(own.tdp(Some(105.0)), 95.0, "brukerens TDP går foran tabellen");
        assert_eq!(own.idle(Some(105.0)), 95.0, "hvile aldri over TDP");
    }

    #[test]
    fn minne_og_disker() {
        let gib = 1024.0 * 1024.0;
        assert_eq!(ram_estimate(Some(48.0 * gib), 1.5), Some(9.0));
        assert_eq!(ram_estimate(Some(15.6 * gib), 1.5), Some(3.0), "16 GB med reservert minne");
        assert_eq!(ram_estimate(Some(2.0 * gib), 1.5), Some(1.5), "minst én blokk");
        assert_eq!(ram_estimate(None, 1.5), None);
        let s = PowerSettings::default();
        assert!(close(disk_estimate(&[DiskKind::Nvme, DiskKind::Ssd, DiskKind::Hdd], &s), 9.5));
        assert_eq!(DiskKind::guess(Some("HDD"), "sda"), DiskKind::Hdd);
        assert_eq!(DiskKind::guess(None, "nvme0n1"), DiskKind::Nvme);
        assert_eq!(DiskKind::guess(None, "sdb"), DiskKind::Ssd);
    }

    #[test]
    fn fordelingen_skiller_maalt_og_estimert() {
        let s = PowerSettings::default();
        let facts = Facts { spec_tdp: Some(105.0), disks: vec![DiskKind::Nvme, DiskKind::Hdd] };
        let gib = 1024.0 * 1024.0;
        let r = Reading { gpu_w: Some(200.0), cpu_w: None, cpu_src: None, cpu_load: Some(50.0), mem_total_kb: Some(48.0 * gib) };
        let b = breakdown(&r, &facts, &s);
        assert_eq!(b.row(Part::Gpu).source, Source::Measured);
        assert_eq!(b.row(Part::Cpu).source, Source::Estimated);
        // 16 + (105 − 16) × 0,5 = 60,5 W.
        assert!(close(b.row(Part::Cpu).w.unwrap(), 60.5));
        assert_eq!(b.measured_w, Some(200.0), "bare skjermkortet er målt");
        let dc = 200.0 + 60.5 + 9.0 + 8.0 + 30.0;
        assert!(close(b.dc_w, dc));
        assert!(close(b.wall_w, dc / 0.88));
        assert!(close(b.row(Part::PsuLoss).w.unwrap(), dc / 0.88 - dc));
        assert_eq!(b.row(Part::PsuLoss).source, Source::Estimated);
        // Lesbar RAPL: CPU er målt og teller i summen.
        let r = Reading { cpu_w: Some(42.0), ..r };
        let b = breakdown(&r, &facts, &s);
        assert_eq!(b.row(Part::Cpu).source, Source::Measured);
        assert_eq!(b.measured_w, Some(242.0));
        // Uten skjermkort: ingen måling, ingenting lagt til.
        let b = breakdown(&Reading { cpu_load: Some(0.0), ..Default::default() }, &Facts::default(), &s);
        assert_eq!(b.row(Part::Gpu).source, Source::Missing);
        assert_eq!(b.row(Part::Gpu).w, None);
        assert_eq!(b.measured_w, None);
        assert!(close(b.dc_w, 10.0 + 30.0), "hvile for 65 W-standard + hovedkort");
    }

    #[test]
    fn virkningsgraden_gir_tapet() {
        let s = PowerSettings { psu_efficiency_pct: 90.0, ..Default::default() };
        let b = breakdown(&Reading { gpu_w: Some(270.0), cpu_w: Some(0.0), ..Default::default() }, &Facts::default(), &PowerSettings { board_w: 0.0, ..s.clone() });
        assert!(close(b.dc_w, 270.0));
        assert!(close(b.wall_w, 300.0));
        assert!(close(b.row(Part::PsuLoss).w.unwrap(), 30.0));
        assert!(close(PowerSettings { psu_efficiency_pct: 10.0, ..s }.efficiency(), 0.5), "klemmes til 50 %");
    }

    #[test]
    fn okten_teller_alle_komponentene() {
        let s = PowerSettings::default();
        let facts = Facts::default();
        let mut sess = Session::default();
        for k in 0..=60 {
            let b = breakdown(&Reading { gpu_w: Some(120.0), cpu_load: Some(0.0), ..Default::default() }, &facts, &s);
            sess.push(1_000_000 + k * 1000, &b, MAX_GAP_MS);
        }
        assert_eq!(sess.started, Some(1_000_000));
        assert_eq!(sess.measured.covered_ms(), 60_000);
        assert!(close(sess.measured.energy_wh(), 2.0), "120 W i 1 min = 2 Wh");
        assert!(close(sess.parts[Part::Gpu.index()].energy_wh(), 2.0));
        assert_eq!(sess.sources[Part::Gpu.index()], Some(Source::Measured));
        assert_eq!(sess.sources[Part::Cpu.index()], Some(Source::Estimated));
        let wall = sess.wall.energy_wh();
        assert!(close(wall, (120.0 + 10.0 + 30.0) / 0.88 / 60.0));
        sess.reset();
        assert_eq!(sess, Session::default());
    }

    #[test]
    fn historikken_summeres_per_boette() {
        let s = PowerSettings::default();
        let facts = Facts::default();
        let h = HistoryWindow {
            step_s: 60.0,
            gpu_w: vec![Some(100.0), None, Some(300.0), None],
            cpu_w: vec![],
            cpu_load: vec![Some(0.0), Some(0.0), Some(0.0), None],
        };
        let sum = summarize_history(&h, &facts, &s, None);
        assert_eq!(sum.measured_s, 120.0, "to bøtter med måling");
        assert_eq!(sum.covered_s, 180.0, "tre bøtter med data; den siste er et hull");
        // 100 W i 1 min + 300 W i 1 min = 6,67 Wh.
        assert!(close(sum.measured_wh, 400.0 / 60.0));
        assert!(close(sum.measured_avg_w().unwrap(), 200.0));
        let gpu_avg = sum.part_avg_w[Part::Gpu.index()].unwrap();
        assert!(close(gpu_avg, 400.0 / 3.0), "snittet er over tiden med data");
        let wall = sum.wall_avg_w.unwrap();
        assert!(close(wall, (400.0 / 3.0 + 10.0 + 30.0) / 0.88));
        let no_gpu = summarize_history(&HistoryWindow { step_s: 60.0, cpu_load: vec![Some(10.0)], ..Default::default() }, &facts, &s, None);
        assert_eq!(no_gpu.part_avg_w[Part::Gpu.index()], None, "uten kort er snittet ukjent, ikke 0 W");
        assert!(no_gpu.part_avg_w[Part::Cpu.index()].is_some());
        let empty = summarize_history(&HistoryWindow::default(), &facts, &s, None);
        assert_eq!(empty.measured_avg_w(), None);
        assert_eq!(empty.wall_avg_w, None);
    }

    fn hw(chip: &str, key: &str, label: &str, w: f64) -> HwmonPower {
        HwmonPower { key: format!("hwmon/{chip}/{key}"), chip: chip.into(), label: label.into(), w, role: hwmon_role(chip) }
    }

    #[test]
    fn hwmon_brikkene_faar_riktig_rolle() {
        assert_eq!(hwmon_role("zenpower"), HwmonRole::Cpu);
        assert_eq!(hwmon_role("fam15h_power"), HwmonRole::Cpu);
        assert_eq!(hwmon_role("k10temp"), HwmonRole::Cpu);
        assert_eq!(hwmon_role("amdgpu"), HwmonRole::Gpu);
        assert_eq!(hwmon_role("nouveau"), HwmonRole::Gpu);
        assert_eq!(hwmon_role("corsairpsu"), HwmonRole::Psu);
        assert_eq!(hwmon_role("corsairpsu_2"), HwmonRole::Psu, "andre enhet med samme navn");
        assert_eq!(hwmon_role("corsaircpro"), HwmonRole::Other, "viftekontroller, ikke strømforsyning");
        assert_eq!(hwmon_role("aquacomputer_d5next"), HwmonRole::Other);
        assert_eq!(hwmon_role("xeon_custom"), HwmonRole::Other, "prefiks må slutte ved _ eller -");
    }

    #[test]
    fn cpu_fra_rapl_ellers_hwmon_aldri_begge() {
        let list = vec![hw("zenpower", "power1", "SVI2_P_Core", 40.0), hw("zenpower", "power2", "SVI2_P_SoC", 12.0), hw("corsairpsu", "power1", "power total", 300.0)];
        // Uten RAPL: zenpower er prosessoren (kjerne + SoC).
        assert_eq!(measured_cpu(None, &list), (Some(52.0), Some(CpuSource::Hwmon)));
        let ex = extras(&list, Some(CpuSource::Hwmon));
        assert_eq!(ex.len(), 1);
        assert_eq!(ex[0].reason, ExtraReason::Psu, "hele strømforsyningen står for seg");
        // Med RAPL: RAPL brukes, zenpower vises for seg.
        assert_eq!(measured_cpu(Some(61.0), &list), (Some(61.0), Some(CpuSource::Rapl)));
        let ex = extras(&list, Some(CpuSource::Rapl));
        assert_eq!(ex.iter().filter(|e| e.reason == ExtraReason::RaplUsed).count(), 2);
        // Ingen CPU-sensor: ingen måling.
        assert_eq!(measured_cpu(None, &[hw("amdgpu", "power1", "PPT", 20.0)]), (None, None));
        assert_eq!(extras(&[hw("amdgpu", "power1", "PPT", 20.0)], None)[0].reason, ExtraReason::Gpu);
        assert_eq!(extras(&[hw("aquacomputer_d5next", "power1", "Pump power", 8.0)], None)[0].reason, ExtraReason::Other);
    }

    #[test]
    fn hwmon_sensorene_fra_proeven() {
        use crate::model::{HwmonDevice, HwmonSensor, SysSample};
        let sensor = |key: &str, kind: &str, value: Option<f64>| HwmonSensor { id: String::new(), kind: kind.into(), key: key.into(), label: key.into(), value, err: None };
        let sys = SysSample {
            hwmon: vec![
                HwmonDevice { id: "hwmon0".into(), name: "k10temp".into(), sensors: vec![sensor("temp1", "temp", Some(50.0))] },
                HwmonDevice { id: "hwmon1".into(), name: "corsairpsu".into(), sensors: vec![sensor("power1", "power", Some(210.0)), sensor("power2", "power", None), sensor("power3", "power", Some(-1.0))] },
                HwmonDevice { id: "hwmon2".into(), name: "corsairpsu".into(), sensors: vec![sensor("power1", "power", Some(90.0))] },
            ],
            ..Default::default()
        };
        let p = hwmon_powers(&sys);
        assert_eq!(p.len(), 2, "bare effekt med gyldig verdi");
        assert_eq!(p[0].key, "hwmon/corsairpsu/power1");
        assert_eq!(p[1].key, "hwmon/corsairpsu_2/power1", "samme nøkkel som historikken");
        assert!(p.iter().all(|x| x.role == HwmonRole::Psu));
    }

    #[test]
    fn vegganslaget_i_grafen_foelger_antakelsene() {
        let facts = Facts::default();
        let s = PowerSettings { board_w: 0.0, ..Default::default() };
        // 100 W kort + 10 W hvile (65 W-standard, 0 % last) = 110 W internt.
        let w = wall_estimate(&[Some(100.0)], &[], &[], Some(0.0), None, &facts, &s).unwrap();
        assert!(close(w, 110.0 / 0.88));
        // Endret virkningsgrad gir nytt tall med en gang.
        let s90 = PowerSettings { psu_efficiency_pct: 90.0, ..s.clone() };
        assert!(close(wall_estimate(&[Some(100.0)], &[], &[], Some(0.0), None, &facts, &s90).unwrap(), 110.0 / 0.9));
        // RAPL går foran hwmon; hwmon brukes når RAPL mangler.
        assert!(close(wall_estimate(&[], &[Some(40.0)], &[Some(99.0)], Some(50.0), None, &facts, &s).unwrap(), 40.0 / 0.88));
        assert!(close(wall_estimate(&[], &[None], &[Some(30.0)], Some(50.0), None, &facts, &s).unwrap(), 30.0 / 0.88));
        // Uten skjermkort: bare estimatet fra lasten.
        assert!(wall_estimate(&[None], &[], &[], Some(20.0), None, &facts, &s).is_some());
        assert_eq!(wall_estimate(&[None], &[None], &[None], None, None, &facts, &s), None, "hull");
        assert_eq!(prefer_series(&[Some(1.0), None, None], &[Some(9.0), Some(2.0)]), vec![Some(1.0), Some(2.0), None]);
    }

    #[test]
    fn sensorene_utenfor_summen_telles_i_oekten() {
        let mut sess = Session::default();
        let ex = extras(&[hw("corsairpsu", "power1", "power total", 200.0)], None);
        sess.push_extras(0, &ex, MAX_GAP_MS);
        sess.push_extras(1000, &ex, MAX_GAP_MS);
        let i = &sess.extras["hwmon/corsairpsu/power1"];
        assert!(close(i.energy_wh(), 200.0 / 3600.0));
        // Sensoren forsvinner: kjeden brytes.
        sess.push_extras(2000, &[], MAX_GAP_MS);
        assert_eq!(sess.extras["hwmon/corsairpsu/power1"].now_w(), None);
        assert!(close(sess.measured.energy_wh(), 0.0), "ikke i summen");
    }

    #[test]
    fn flere_kort_summeres() {
        let a = vec![Some(100.0), None, Some(50.0)];
        let b = vec![Some(20.0), None];
        assert_eq!(sum_series(&[a, b]), vec![Some(120.0), None, Some(50.0)]);
        assert!(sum_series(&[]).is_empty());
    }

    #[test]
    fn oppetid_kostnad_og_grunnlag() {
        assert!(close(energy_over(250.0, 4.0 * 3600.0), 1000.0));
        assert!(close(energy_over(250.0, -5.0), 0.0));
        assert!(close(per_day_kwh(250.0), 6.0));
        assert!(close(per_month_kwh(250.0), 180.0));
        assert!(close(cost(2000.0, 1.25).unwrap(), 2.5));
        assert_eq!(cost(2000.0, 0.0), None, "pris 0 skjuler kostnaden");
        let h1 = HistorySummary { covered_s: 3000.0, wall_avg_w: Some(200.0), ..Default::default() };
        let h24 = HistorySummary { covered_s: 20_000.0, wall_avg_w: Some(180.0), ..Default::default() };
        let hist = vec![(3600, h1), (86_400, h24.clone())];
        // Oppetid 5 t: 24 t-vinduet dekker den og har mer data enn økten.
        let (b, h) = pick_basis(Some(5.0 * 3600.0), 600.0, &hist);
        assert_eq!(b, Basis::History { window_s: 86_400, covered_s: 20_000.0 });
        assert_eq!(h, Some(&h24));
        // Økten har mer data enn historikken (bakgrunnsopptak av).
        let (b, h) = pick_basis(Some(5.0 * 3600.0), 30_000.0, &hist);
        assert_eq!(b, Basis::Session { covered_s: 30_000.0 });
        assert!(h.is_none());
        // Oppetid over 48 t: det lengste vinduet.
        let (b, _) = pick_basis(Some(9e6), 0.0, &hist);
        assert!(matches!(b, Basis::History { window_s: 86_400, .. }));
        assert!(matches!(pick_basis(None, 10.0, &[]).0, Basis::Session { .. }));
    }

    #[test]
    fn visning_av_energi_og_penger() {
        F::set_format(F::Format::default());
        assert_eq!(energy(Some(12.34)), "12,3\u{202F}Wh");
        assert_eq!(energy(Some(842.4)), "842\u{202F}Wh");
        assert_eq!(energy(Some(1234.0)), "1,23\u{202F}kWh");
        assert_eq!(energy(Some(999.6)), "1,00\u{202F}kWh", "aldri «1 000 Wh»");
        assert_eq!(energy(Some(99.96)), "100\u{202F}Wh");
        assert_eq!(energy(None), "–");
        assert_eq!(money(Some(1.2), "kr"), "1,20\u{202F}kr");
        assert_eq!(money(Some(1.2), ""), "1,20");
    }

    #[test]
    fn innstillingene_valideres_og_klemmes() {
        let d = PowerSettings::default();
        let s = d.merge(&json!({"cpuTdpW": 1000, "psuEfficiencyPct": 92.346, "pricePerKwh": 2.5, "currency": " € ", "ukjent": 1})).unwrap();
        assert_eq!(s.cpu_tdp_w, Some(400.0));
        assert_eq!(s.psu_efficiency_pct, 92.35);
        assert_eq!(s.price_per_kwh, 2.5);
        assert_eq!(s.currency, "€");
        let back = s.merge(&json!({"cpuTdpW": null})).unwrap();
        assert_eq!(back.cpu_tdp_w, None, "null gir automatisk TDP");
        assert!(d.merge(&json!({"boardW": "30"})).is_err());
        assert!(d.merge(&json!({"currency": "kroner og øre"})).is_err());
        assert!(d.merge(&json!([])).is_err());
        assert!(d.merge(&json!({"hddW": null})).is_err(), "bare TDP og hvile kan være automatiske");
        assert_eq!(limits("psuEfficiencyPct"), (50.0, 99.0));
    }

    #[test]
    fn rundtur_og_gamle_filer() {
        let s = PowerSettings { cpu_tdp_w: Some(95.0), price_per_kwh: 0.0, ..Default::default() };
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["cpuTdpW"], 95.0);
        assert_eq!(v["psuEfficiencyPct"], 88.0);
        let back: PowerSettings = serde_json::from_value(v).unwrap();
        assert_eq!(back, s);
        // En eldre fil med bare ett felt får standard for resten.
        let old: PowerSettings = serde_json::from_value(json!({"boardW": 40})).unwrap();
        assert_eq!(old.board_w, 40.0);
        assert_eq!(old.psu_efficiency_pct, 88.0);
        assert_eq!(old.cpu_tdp_w, None);
    }
}
