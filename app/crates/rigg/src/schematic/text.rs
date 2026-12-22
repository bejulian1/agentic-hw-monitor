//! Tekstene i skjemaet: det som står i blokkene og på bussene, og innholdet i
//! detaljpanelet. Rene funksjoner av maskinen og øyeblikket.
//!
//! Tall med «≈» er estimater fra antakelsene på Wattmåler. «–» betyr at
//! verdien ikke er målt (eller ikke finnes i historikken).

use super::model::{DiskDev, Link, Machine, Moment};
use super::replay::PeakKind;
use super::topology::{BlockId, BusId, BusKind, Hit, Layer};
use crate::pages::disker::mbps;
use crate::widgets::chart::math::gen_text;
use rigg_core::fmt as F;
use rigg_core::model::short_gpu_name;
use rigg_core::power::{DiskKind, Part, PowerSettings, Source};
use rigg_core::{tr, trf, trn};

/// Det teksten bygges av.
pub struct Ctx<'a> {
    pub m: &'a Machine,
    /// `None`: ingen data på tidspunktet.
    pub now: Option<&'a Moment>,
    pub replay: bool,
    pub settings: &'a PowerSettings,
}

/// Teksten i én blokk.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlockText {
    pub title: String,
    pub sub: String,
    /// Øverst til høyre: hovedtallet i laget.
    pub key: String,
    pub rows: Vec<(String, String)>,
}

/// Innholdet i detaljpanelet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    pub title: String,
    pub sub: String,
    pub rows: Vec<(String, String)>,
    pub text: String,
    /// Fagsiden: (id, tittel).
    pub page: Option<(&'static str, &'static str)>,
}

pub fn layer_name(l: Layer) -> &'static str {
    match l {
        Layer::All => tr!("skjemalag", "Alt"),
        Layer::Power => tr!("Strømvei"),
        Layer::Data => tr!("Databusser"),
        Layer::Thermal => tr!("Termisk"),
    }
}

/// Navnet på en linjetype i tegnforklaringen.
pub fn kind_name(k: BusKind) -> &'static str {
    match k {
        BusKind::Power => tr!("Strøm"),
        BusKind::Memory => tr!("Minnebuss"),
        BusKind::Pcie => "PCIe",
        BusKind::Io => tr!("SATA, USB, lyd og nett"),
        BusKind::AirIn => tr!("Kald luft inn"),
        BusKind::AirOut => tr!("Varm luft ut"),
    }
}

/// Hovedtallene som én setning (skjermlesere).
pub fn spoken(c: &Ctx) -> String {
    let n = c.now;
    trf!(
        "CPU {cpu}, {cputemp}. GPU {gpu}, {gputemp}. Minne {minne}.",
        cpu = F::pct(n.and_then(|n| n.cpu_load), 0),
        cputemp = F::temp(n.and_then(|n| n.cpu_temp), 0),
        gpu = F::pct(n.and_then(|n| n.gpu.util), 0),
        gputemp = F::temp(n.and_then(|n| n.gpu.temp), 0),
        minne = F::pct(n.and_then(|n| n.mem_pct), 0)
    )
}

pub fn peak_name(k: PeakKind) -> &'static str {
    match k {
        PeakKind::CpuTemp => tr!("Varmeste CPU"),
        PeakKind::GpuTemp => tr!("Varmeste GPU"),
        PeakKind::CpuLoad => tr!("Høyeste CPU-last"),
        PeakKind::GpuPower => tr!("Høyeste GPU-effekt"),
    }
}

pub fn peak_value(k: PeakKind, v: f64) -> String {
    match k {
        PeakKind::CpuTemp | PeakKind::GpuTemp => F::temp(Some(v), 0),
        PeakKind::CpuLoad => F::pct(Some(v), 0),
        PeakKind::GpuPower => F::watt(Some(v), 0),
    }
}

pub fn estimate(text: String) -> String {
    if text == F::DASH { text } else { format!("≈ {text}") }
}

/// Watt, med én desimal under 10 W.
fn watt(v: Option<f64>) -> String {
    F::watt(v, if v.is_some_and(|v| v.abs() < 10.0) { 1 } else { 0 })
}

/// Effekten til en del, med «≈» når den er anslått.
pub fn part_watt(now: Option<&Moment>, p: Part) -> String {
    let Some(r) = now.and_then(|n| n.power.as_ref()).map(|b| *b.row(p)) else { return F::DASH.into() };
    if r.source == Source::Measured { watt(r.w) } else { estimate(watt(r.w)) }
}

pub fn wall_watt(now: Option<&Moment>) -> String {
    estimate(watt(now.and_then(|n| n.power.as_ref()).map(|b| b.wall_w)))
}

fn disk_kind(k: DiskKind) -> &'static str {
    match k {
        DiskKind::Nvme => "NVMe",
        DiskKind::Ssd => "SSD",
        DiskKind::Hdd => "HDD",
    }
}

fn disk_link(l: Link) -> &'static str {
    match l {
        Link::Nvme => "PCIe",
        Link::Sata => "SATA",
        Link::Usb => "USB",
        Link::Other => tr!("Annen buss"),
    }
}

fn disk_watt(d: &DiskDev, s: &PowerSettings) -> String {
    let w = match d.kind {
        DiskKind::Nvme => s.nvme_w,
        DiskKind::Ssd => s.ssd_w,
        DiskKind::Hdd => s.hdd_w,
    };
    estimate(watt(Some(w)))
}

fn disk_sub(d: &DiskDev) -> String {
    let link = match (&d.speed, d.link) {
        (Some(s), Link::Nvme) => s.clone(),
        (_, l) => disk_link(l).to_string(),
    };
    let kind = match (d.kind, d.link) {
        (DiskKind::Nvme, _) => "NVMe".to_string(),
        // Typen er en antakelse når tjenesten ikke har svart ennå.
        (_, Link::Other) => return d.name.clone(),
        (k, _) => disk_kind(k).to_string(),
    };
    format!("{kind} · {link} · {}", d.name)
}

/// PCIe-lenken til skjermkortet: generasjonen nå, og bredden når den er målt.
/// Historikken har bare generasjonen.
pub fn pcie_now(c: &Ctx) -> String {
    let g = c.m.gpu.as_ref();
    let now = c.now.map(|n| (n.gpu.gen_now, n.gpu.width)).unwrap_or_default();
    match now {
        (None, None) if c.replay => "PCIe".into(),
        (None, None) => match g.and_then(|g| g.width_max.map(|w| (w, g.gen_max))) {
            Some((w, gen_max)) => format!("PCIe ×{} {}", w.round() as i64, gen_text(gen_max)),
            None => "PCIe".into(),
        },
        (gen_now, Some(w)) => format!("PCIe ×{} {}", w.round() as i64, gen_text(gen_now)),
        (gen_now, None) => format!("PCIe {}", gen_text(gen_now)),
    }
}

fn mem_used(c: &Ctx) -> Option<f64> {
    Some(c.now?.mem_pct? / 100.0 * c.m.mem_total_kb?)
}

fn row(k: &str, v: impl Into<String>) -> (String, String) {
    (k.to_string(), v.into())
}

fn fan_text(n: Option<&Moment>) -> String {
    let Some(n) = n else { return F::DASH.into() };
    let rpm = n.gpu.rpm.iter().flatten().copied().fold(None, |m: Option<f64>, v| Some(m.map_or(v, |m| m.max(v))));
    match (rpm, n.gpu.fan) {
        (Some(r), Some(p)) => format!("{} · {}", F::rpm(Some(r)), F::pct(Some(p), 0)),
        (Some(r), None) => F::rpm(Some(r)),
        (None, p) => F::pct(p, 0),
    }
}

/// Temperaturen til en blokk, bare når den er målt.
pub fn temperature(id: BlockId, m: &Machine, now: Option<&Moment>) -> Option<f64> {
    let n = now?;
    match id {
        BlockId::Cpu => n.cpu_temp,
        BlockId::Gpu => n.gpu.temp,
        BlockId::Disk(i) => n.disk(&m.disk(i)?.id).temp,
        _ => None,
    }
    .filter(|t| t.is_finite())
}

/// Er den målte temperaturen over delens egen grense?
pub fn over_limit(id: BlockId, m: &Machine, now: Option<&Moment>) -> bool {
    let Some(t) = temperature(id, m, now) else { return false };
    match id {
        BlockId::Gpu => m.gpu.as_ref().and_then(|g| g.temp_slowdown).is_some_and(|l| t >= l),
        BlockId::Disk(i) => m.disk(i).is_some_and(|d| t >= rigg_core::disk::temp_limits(disk_kind(d.kind)).0),
        _ => false,
    }
}

pub fn block_title(id: BlockId, m: &Machine) -> String {
    match id {
        BlockId::Wall => tr!("Vegguttak").into(),
        BlockId::Psu => tr!("Strømforsyning").into(),
        BlockId::Vrm => "VRM".into(),
        BlockId::Cpu => tr!("Prosessor").into(),
        BlockId::Ram => tr!("Minne").into(),
        BlockId::Gpu => tr!("Skjermkort").into(),
        BlockId::Board => tr!("Hovedkort").into(),
        BlockId::Chipset => tr!("Brikkesett").into(),
        BlockId::Disk(i) => m.disk(i).map(|d| d.model.clone()).unwrap_or_default(),
        BlockId::Net => tr!("Nettverk").into(),
        BlockId::Audio => tr!("Lyd").into(),
        BlockId::CpuCooler => tr!("CPU-kjøler").into(),
        BlockId::GpuFans => tr!("GPU-vifter").into(),
        BlockId::Intake => tr!("Luftinntak").into(),
        BlockId::Exhaust => tr!("Luftutløp").into(),
    }
}

fn block_sub(id: BlockId, m: &Machine) -> String {
    match id {
        BlockId::Wall => "230\u{202f}V AC".into(),
        BlockId::Psu => "AC → 12\u{202f}V DC".into(),
        BlockId::Vrm => "12\u{202f}V → Vcore".into(),
        BlockId::Cpu => m.cpu.as_deref().map(crate::sidebar::short_cpu_name).unwrap_or_default(),
        BlockId::Ram => m.modules.map(|n| trn!(n, "{antall} modul", "{antall} moduler", antall = n)).unwrap_or_default(),
        BlockId::Gpu => m.gpu.as_ref().map(|g| short_gpu_name(&g.name)).unwrap_or_else(|| tr!("Ingen måling").into()),
        BlockId::Board => m.board.clone().unwrap_or_default(),
        BlockId::Chipset => m.chipset.clone().unwrap_or_default(),
        BlockId::Disk(i) => m.disk(i).map(disk_sub).unwrap_or_default(),
        BlockId::Net => match &m.net {
            Some(n) => n.model.as_ref().map(|x| format!("{} · {x}", n.iface)).unwrap_or_else(|| n.iface.clone()),
            None => tr!("Ingen aktiv tilkobling").into(),
        },
        BlockId::Audio => m.audio.first().cloned().unwrap_or_default(),
        BlockId::Intake | BlockId::Exhaust => tr!("Ikke målt").into(),
        BlockId::CpuCooler | BlockId::GpuFans => String::new(),
    }
}

/// Trinnene i strømforsyningen med spenningen ut (vanlige verdier, ikke målt).
pub fn psu_stages() -> [(&'static str, &'static str); 3] {
    [(tr!("EMI-filter"), "230\u{202f}V AC"), ("APFC", "380\u{202f}V DC"), (tr!("Transformator"), "12\u{202f}V DC")]
}

/// Teksten i en blokk i et lag.
pub fn block(id: BlockId, l: Layer, c: &Ctx) -> BlockText {
    let n = c.now;
    let temp = || F::temp(temperature(id, c.m, n), 0);
    let mut out = BlockText { title: block_title(id, c.m), sub: block_sub(id, c.m), ..Default::default() };
    let (key, rows) = match id {
        BlockId::Wall => (wall_watt(n), vec![]),
        BlockId::Psu if l == Layer::Thermal => (String::new(), vec![]),
        BlockId::Psu => {
            let dc = estimate(watt(n.and_then(|n| n.power.as_ref()).map(|b| b.dc_w)));
            (String::new(), vec![row(tr!("Ut (DC)"), dc), row(tr!("Tap"), part_watt(n, Part::PsuLoss)), row(tr!("Virkningsgrad"), estimate(F::pct(Some(c.settings.psu_efficiency_pct), 0)))])
        }
        BlockId::Vrm if l == Layer::Thermal => (String::new(), vec![]),
        BlockId::Vrm => (String::new(), vec![row(tr!("Til CPU"), part_watt(n, Part::Cpu))]),
        BlockId::Cpu => {
            let load = F::pct(n.and_then(|n| n.cpu_load), 0);
            let power = part_watt(n, Part::Cpu);
            match l {
                Layer::Power => (power, vec![row(tr!("Last"), load)]),
                Layer::Data => (load, vec![row(tr!("Klokke (snitt)"), F::mhz(n.and_then(|n| n.cpu_mhz)))]),
                Layer::Thermal => (temp(), vec![row(tr!("Last"), load)]),
                Layer::All => (temp(), vec![row(tr!("Last"), load), row(tr!("Effekt"), power)]),
            }
        }
        BlockId::Gpu => {
            let g = n.map(|n| n.gpu.clone()).unwrap_or_default();
            let load = F::pct(g.util, 0);
            let vram = format!("{} / {}", F::mib(g.vram_used, None, None), F::mib(c.m.gpu.as_ref().and_then(|g| g.vram_mib), None, None));
            match l {
                Layer::Power => (watt(g.power), vec![row(tr!("Grense"), watt(g.limit)), row(tr!("Last"), load)]),
                Layer::Data => (load, vec![row(tr!("Klokke"), F::mhz(g.core)), row("VRAM", vram)]),
                Layer::Thermal => (temp(), vec![row(tr!("Last"), load), row(tr!("Effekt"), watt(g.power))]),
                Layer::All => (temp(), vec![row(tr!("Last"), load), row(tr!("Effekt"), watt(g.power)), row("VRAM", vram)]),
            }
        }
        BlockId::Ram => {
            let pct = F::pct(n.and_then(|n| n.mem_pct), 0);
            match l {
                Layer::Power => (part_watt(n, Part::Ram), vec![row(tr!("Totalt"), F::kb(c.m.mem_total_kb, 1))]),
                Layer::Thermal => (String::new(), vec![]),
                _ => (pct, vec![row(tr!("I bruk"), F::kb(mem_used(c), 1)), row(tr!("Totalt"), F::kb(c.m.mem_total_kb, 1))]),
            }
        }
        BlockId::Board if l == Layer::Power || l == Layer::All => (part_watt(n, Part::Board), vec![]),
        BlockId::Chipset => match l {
            Layer::Data | Layer::All => (String::new(), vec![row(tr!("Trafikk"), mbps(n.and_then(|n| n.chipset_rate(c.m))))]),
            _ => (String::new(), vec![]),
        },
        BlockId::Disk(i) => match c.m.disk(i) {
            Some(d) => {
                let v = n.map(|n| n.disk(&d.id)).unwrap_or_default();
                let rate = format!("↓ {}   ↑ {}", mbps(v.read), mbps(v.write));
                match l {
                    Layer::Power => (disk_watt(d, c.settings), vec![]),
                    Layer::Thermal => (temp(), vec![]),
                    Layer::Data => (F::pct(v.busy, 0), vec![(rate, String::new())]),
                    Layer::All => (temp(), vec![(rate, String::new())]),
                }
            }
            None => Default::default(),
        },
        BlockId::Net if matches!(l, Layer::Data | Layer::All) => {
            let rate = format!("↓ {}   ↑ {}", F::rate(n.and_then(|n| n.rx), None), F::rate(n.and_then(|n| n.tx), None));
            (String::new(), vec![(rate, String::new())])
        }
        BlockId::CpuCooler => (tr!("Ikke målt").into(), vec![]),
        BlockId::GpuFans => (fan_text(n), vec![]),
        _ => (String::new(), vec![]),
    };
    out.key = key;
    out.rows = rows;
    // Grå deler har ingen måling («Grått: ingen temperatursensor»).
    if l == Layer::Thermal && out.key.is_empty() && !matches!(id, BlockId::Intake | BlockId::Exhaust | BlockId::Board) {
        out.key = F::DASH.into();
    }
    out
}

/// Teksten på en buss i skjemaet. Tom: ingen tekst.
pub fn bus_label(id: BusId, c: &Ctx) -> String {
    match id {
        BusId::Mains => wall_watt(c.now),
        BusId::Eps => "8-pin EPS".into(),
        BusId::Vcore => "Vcore".into(),
        BusId::PcieAux => format!("PCIe 8+6-pin · {}", watt(c.now.and_then(|n| n.gpu.power))),
        BusId::Atx => "24-pin ATX · 12\u{202f}V / 5\u{202f}V".into(),
        BusId::SataPower => tr!("SATA-strøm").into(),
        BusId::Memory => tr!("Kanal A / B").into(),
        BusId::Pcie => pcie_now(c),
        BusId::Nvme(_) => "PCIe ×4".into(),
        BusId::ChipLink => if c.m.intel { "DMI" } else { "PCIe ×4" }.into(),
        BusId::Disk(_) | BusId::Net | BusId::Audio | BusId::AirIn | BusId::AirOut => String::new(),
    }
}

fn bus_title(id: BusId, m: &Machine) -> String {
    match id {
        BusId::Mains => tr!("Nettstrøm").into(),
        BusId::Eps => tr!("CPU-strøm (8-pin EPS)").into(),
        BusId::Vcore => tr!("Kjernespenning (Vcore)").into(),
        BusId::PcieAux => tr!("GPU-strøm (PCIe 8+6-pin)").into(),
        BusId::Atx => tr!("Hovedkortstrøm (24-pin ATX)").into(),
        BusId::SataPower => tr!("SATA-strøm").into(),
        BusId::Memory => tr!("Minnebuss (dual-channel)").into(),
        BusId::Pcie => tr!("PCIe ×16 til skjermkortet").into(),
        BusId::Nvme(_) => tr!("PCIe ×4 til NVMe").into(),
        BusId::ChipLink => tr!("Lenke til brikkesettet").into(),
        BusId::Disk(i) => m.disk(i).map(|d| disk_link(d.link).to_string()).unwrap_or_default(),
        BusId::Net => tr!("Buss til nettverkskortet").into(),
        BusId::Audio => tr!("Buss til lydkortet").into(),
        BusId::AirIn => tr!("Kald luft inn").into(),
        BusId::AirOut => tr!("Varm luft ut").into(),
    }
}

/// Aktiviteten på en buss, 0–1, bare når den er målt eller anslått. Farter
/// vises logaritmisk (10 kB/s til 1 GB/s), effekt mot det delen kan trekke.
pub fn activity(id: BusId, c: &Ctx) -> Option<f32> {
    let n = c.now?;
    let rate = |a: Option<f64>, b: Option<f64>| {
        let v = a.unwrap_or(0.0) + b.unwrap_or(0.0);
        (a.is_some() || b.is_some()).then(|| ((v.max(1.0).log10() - 4.0) / 5.0).clamp(0.0, 1.0) as f32)
    };
    let part = |p: Part, max: f64| n.power.as_ref().and_then(|b| b.row(p).w).map(|w| (w / max).clamp(0.0, 1.0) as f32);
    match id {
        BusId::Mains => n.power.as_ref().map(|b| (b.wall_w / 600.0).clamp(0.0, 1.0) as f32),
        BusId::Eps | BusId::Vcore => part(Part::Cpu, 150.0),
        BusId::PcieAux => Some((n.gpu.power? / n.gpu.limit.unwrap_or(300.0).max(1.0)).clamp(0.0, 1.0) as f32),
        BusId::Atx => part(Part::Board, 100.0),
        BusId::SataPower => part(Part::Disks, 60.0),
        BusId::Nvme(i) | BusId::Disk(i) => {
            let d = n.disk(&c.m.disk(i)?.id);
            rate(d.read, d.write)
        }
        BusId::ChipLink => rate(n.chipset_rate(c.m), None),
        BusId::Net => rate(n.rx, n.tx),
        // Trafikken på minnebussen og PCIe til skjermkortet måles ikke.
        BusId::Memory | BusId::Pcie | BusId::Audio | BusId::AirIn | BusId::AirOut => None,
    }
}

/// «68 °C», eller «68 °C (maks 71 °C)» når bøtta i historikken har en høyere topp.
fn with_top(avg: Option<f64>, top: Option<f64>, f: impl Fn(Option<f64>) -> String) -> String {
    let (a, t) = (f(avg), f(top));
    if t == F::DASH || a == t { a } else { trf!("{snitt} (maks {maks})", snitt = a, maks = t) }
}

fn page_cpu() -> Option<(&'static str, &'static str)> {
    Some(("prosessor", tr!("Prosessor")))
}
fn page_gpu() -> Option<(&'static str, &'static str)> {
    Some(("grafikkort", tr!("Grafikkort")))
}
fn page_disks() -> Option<(&'static str, &'static str)> {
    Some(("disker", tr!("Disker")))
}
fn page_net() -> Option<(&'static str, &'static str)> {
    Some(("nettverk", tr!("Nettverk")))
}
fn page_watt() -> Option<(&'static str, &'static str)> {
    Some(("wattmaler", tr!("Wattmåler")))
}
fn page_system() -> Option<(&'static str, &'static str)> {
    Some(("system", tr!("System")))
}

const NO_CONNECTOR: fn() -> &'static str = || tr!("Kontakten er den vanlige for denne delen. Appen kan ikke lese hvilken kabel som er i bruk.");

fn cpu_source(n: Option<&Moment>) -> &'static str {
    match n.and_then(|n| n.power.as_ref()).map(|b| b.row(Part::Cpu).source) {
        Some(Source::Measured) => tr!("Effekten er målt av prosessoren."),
        _ => tr!("Effekten er et estimat fra CPU-lasten. Antakelsene står på Wattmåler."),
    }
}

/// Innholdet i detaljpanelet for det som er valgt.
pub fn details(h: Hit, c: &Ctx) -> Details {
    match h {
        Hit::Block(id) => block_details(id, c),
        Hit::Bus(id) => bus_details(id, c),
    }
}

fn block_details(id: BlockId, c: &Ctx) -> Details {
    let (m, n) = (c.m, c.now);
    let mut d = Details { title: block_title(id, m), sub: block_sub(id, m), ..Default::default() };
    let opt = |v: Option<String>| v.unwrap_or_else(|| F::DASH.into());
    let tops = n.map(|n| n.tops).unwrap_or_default();
    match id {
        BlockId::Wall => {
            d.rows = vec![row(tr!("Fra vegguttaket"), wall_watt(n)), row(tr!("Virkningsgrad"), estimate(F::pct(Some(c.settings.psu_efficiency_pct), 0)))];
            d.text = tr!("Anslått: målt og anslått forbruk inne i PC-en delt på virkningsgraden. Nettspenningen måles ikke.").into();
            d.page = page_watt();
        }
        BlockId::Psu => {
            let b = n.and_then(|n| n.power.as_ref());
            d.rows = vec![
                row(tr!("Inn (AC)"), wall_watt(n)),
                row(tr!("Ut (DC)"), estimate(watt(b.map(|b| b.dc_w)))),
                row(tr!("Tap"), part_watt(n, Part::PsuLoss)),
                row(tr!("Virkningsgrad"), estimate(F::pct(Some(c.settings.psu_efficiency_pct), 0))),
                row(tr!("Målt andel"), watt(b.and_then(|b| b.measured_w))),
            ];
            d.text = tr!("EMI-filteret demper støy, APFC retter opp strømtrekket fra nettet, og transformatoren lager 12\u{202f}V. Strømforsyningen har ingen sensor appen kan lese, så effekten er regnet ut og spenningene er vanlige verdier.").into();
            d.page = page_watt();
        }
        BlockId::Vrm => {
            d.rows = vec![row(tr!("Til CPU"), part_watt(n, Part::Cpu))];
            d.text = format!("{} {}", tr!("Spenningsregulatoren på hovedkortet gjør 12\u{202f}V om til den lave kjernespenningen prosessoren bruker."), cpu_source(n));
            d.page = page_watt();
        }
        BlockId::Cpu => {
            d.sub = m.cpu.clone().unwrap_or_default();
            d.rows = vec![
                row(tr!("Last"), with_top(n.and_then(|n| n.cpu_load), tops.cpu_load, |v| F::pct(v, 0))),
                row(tr!("Temperatur"), with_top(n.and_then(|n| n.cpu_temp), tops.cpu_temp, |v| F::temp(v, 0))),
                row(tr!("Klokke (snitt)"), F::mhz(n.and_then(|n| n.cpu_mhz))),
                row(tr!("Effekt"), part_watt(n, Part::Cpu)),
            ];
            if let (Some(k), Some(t)) = (m.cores, m.threads) {
                d.rows.push(row(tr!("Kjerner / tråder"), [k, t].map(|n| F::num(Some(n as f64), 0)).join(" / ")));
            }
            d.text = cpu_source(n).into();
            d.page = page_cpu();
        }
        BlockId::Ram => {
            d.rows = vec![
                row(tr!("I bruk"), F::pct(n.and_then(|n| n.mem_pct), 1)),
                row(tr!("Brukt"), F::kb(mem_used(c), 1)),
                row(tr!("Totalt"), F::kb(m.mem_total_kb, 1)),
                row(tr!("Effekt"), part_watt(n, Part::Ram)),
            ];
            d.text = tr!("Bruken er målt. Effekten er et estimat ut fra størrelsen, og modulene har ingen temperatur appen kan lese.").into();
            d.page = page_system();
        }
        BlockId::Gpu => {
            let g = n.map(|n| n.gpu.clone()).unwrap_or_default();
            let s = m.gpu.clone().unwrap_or_default();
            d.sub = s.name.clone();
            d.rows = vec![
                row(tr!("Last"), with_top(g.util, tops.gpu_util, |v| F::pct(v, 0))),
                row(tr!("Temperatur"), with_top(g.temp, tops.gpu_temp, |v| F::temp(v, 0))),
                row(tr!("Effekt"), with_top(g.power, tops.gpu_power, watt)),
                row(tr!("Effektgrense"), watt(g.limit)),
                row(tr!("Kjerneklokke"), F::mhz(g.core)),
                row(tr!("Minneklokke"), F::mhz(g.mem_clock)),
                row("VRAM", format!("{} / {}", F::mib(g.vram_used, None, None), F::mib(s.vram_mib, None, None))),
                row(tr!("Vifter"), fan_text(n)),
            ];
            d.text = if m.gpu.is_some() { tr!("Alt er målt av driveren (NVML).") } else { tr!("Tjenesten leser ikke noe NVIDIA-kort nå.") }.into();
            d.page = page_gpu();
        }
        BlockId::Board => {
            d.rows = vec![row(tr!("Brikkesett"), opt(m.chipset.clone())), row(tr!("Effekt"), part_watt(n, Part::Board))];
            d.text = tr!("Navnet kommer fra hovedkortets DMI-data. Effekten er en fast antakelse for hovedkort, brikkesett, vifter og USB.").into();
            d.page = page_system();
        }
        BlockId::Chipset => {
            let count = |l: Link| m.disks.iter().filter(|d| d.link == l).count();
            d.rows = vec![
                row(tr!("Trafikk"), mbps(n.and_then(|n| n.chipset_rate(m)))),
                row(tr!("SATA-disker"), F::num(Some(count(Link::Sata) as f64), 0)),
                row(tr!("USB-disker"), F::num(Some(count(Link::Usb) as f64), 0)),
            ];
            d.text = tr!("Brikkesettet samler SATA, USB, nettverk og lyd. Trafikken er summen av de målte diskene og nettverket under det. Noen porter kan gå rett til prosessoren.").into();
            d.page = page_system();
        }
        BlockId::Disk(i) => {
            if let Some(x) = m.disk(i) {
                let v = n.map(|n| n.disk(&x.id)).unwrap_or_default();
                d.rows = vec![
                    row(tr!("Leser"), mbps(v.read)),
                    row(tr!("Skriver"), mbps(v.write)),
                    row(tr!("Aktivitet"), F::pct(v.busy, 0)),
                    row(tr!("Temperatur"), F::temp(v.temp, 0)),
                    row(tr!("Størrelse"), F::bytes(x.size, 1)),
                    row(tr!("Lenke"), x.speed.clone().unwrap_or_else(|| disk_link(x.link).into())),
                    row(tr!("Effekt"), disk_watt(x, c.settings)),
                ];
                d.text = if v == Default::default() {
                    tr!("Disken har ingen målinger på dette tidspunktet. Effekten er en fast antakelse per disktype.")
                } else if v.temp.is_some() {
                    tr!("Fart og temperatur er målt. Effekten er en fast antakelse per disktype.")
                } else {
                    tr!("Farten er målt. Disken har ingen temperatur på dette tidspunktet. Effekten er en fast antakelse per disktype.")
                }
                .into();
            }
            d.page = page_disks();
        }
        BlockId::Net => {
            let x = m.net.clone().unwrap_or_default();
            d.rows = vec![
                row(tr!("Ned"), F::rate(n.and_then(|n| n.rx), None)),
                row(tr!("Opp"), F::rate(n.and_then(|n| n.tx), None)),
                row(tr!("Tilkobling"), opt(x.connection.clone())),
                row(tr!("Lenkehastighet"), F::rate(x.speed_mbps.map(|v| f64::from(v) * 125_000.0), None)),
                row(tr!("Buss"), opt(x.bus.clone())),
            ];
            if n.is_some_and(|n| n.net_total) {
                d.text = tr!("Farten er summen av alle nettverkskortene. Historikken har ikke tall for dette kortet alene.").into();
            } else {
                d.text = tr!("Farten er målt på den aktive tilkoblingen.").into();
            }
            d.page = page_net();
        }
        BlockId::Audio => {
            d.rows = m.audio.iter().map(|a| row(tr!("Lydkort"), a.clone())).collect();
            d.text = tr!("Lyden har ingen målinger. Lydutgangen på skjermkortet er ikke med her.").into();
            d.page = page_system();
        }
        BlockId::CpuCooler => {
            d.rows = vec![row(tr!("Prosessor"), F::temp(n.and_then(|n| n.cpu_temp), 0))];
            d.text = tr!("Kjøleren leder varmen fra prosessoren til luften. Farten på CPU-viften er ikke knyttet til en sensor her.").into();
            d.page = page_cpu();
        }
        BlockId::GpuFans => {
            let g = n.map(|n| n.gpu.clone()).unwrap_or_default();
            d.rows = vec![row(tr!("Viftefart"), F::pct(g.fan, 0))];
            for (i, r) in g.rpm.iter().enumerate() {
                d.rows.push((trf!("Vifte {nummer}", nummer = i + 1), F::rpm(*r)));
            }
            d.rows.push(row(tr!("Skjermkort"), F::temp(g.temp, 0)));
            d.text = tr!("Viftene er målt av driveren (NVML).").into();
            d.page = page_gpu();
        }
        BlockId::Intake | BlockId::Exhaust => {
            d.text = tr!("Vanlig luftvei i et kabinett: inn foran, gjennom kjølerne og ut bak. Appen måler ikke luftstrømmen eller lufttemperaturen.").into();
            d.page = page_system();
        }
    }
    d
}

fn bus_details(id: BusId, c: &Ctx) -> Details {
    let (m, n) = (c.m, c.now);
    let mut d = Details { title: bus_title(id, m), ..Default::default() };
    let ends = |a: BlockId, b: BlockId| format!("{} → {}", block_title(a, m), block_title(b, m));
    let both = |a: BlockId, b: BlockId| format!("{} ↔ {}", block_title(a, m), block_title(b, m));
    match id {
        BusId::Mains => {
            d.sub = ends(BlockId::Wall, BlockId::Psu);
            d.rows = vec![row(tr!("Fra vegguttaket"), wall_watt(n))];
            d.text = tr!("Anslått: målt og anslått forbruk inne i PC-en delt på virkningsgraden. Nettspenningen måles ikke.").into();
            d.page = page_watt();
        }
        BusId::Eps | BusId::Vcore => {
            d.sub = if id == BusId::Eps { ends(BlockId::Psu, BlockId::Vrm) } else { ends(BlockId::Vrm, BlockId::Cpu) };
            d.rows = vec![row(tr!("Effekt"), part_watt(n, Part::Cpu))];
            d.text = if id == BusId::Eps { format!("{} {}", cpu_source(n), NO_CONNECTOR()) } else { cpu_source(n).into() };
            d.page = page_watt();
        }
        BusId::PcieAux => {
            d.sub = ends(BlockId::Psu, BlockId::Gpu);
            d.rows = vec![row(tr!("Effekt"), watt(n.and_then(|n| n.gpu.power))), row(tr!("Effektgrense"), watt(n.and_then(|n| n.gpu.limit)))];
            d.text = format!("{} {}", tr!("Effekten er målt for hele skjermkortet (NVML). En del av den kommer gjennom PCIe-sporet."), NO_CONNECTOR());
            d.page = page_watt();
        }
        BusId::Atx => {
            d.sub = ends(BlockId::Psu, BlockId::Board);
            d.rows = vec![row(tr!("Hovedkort og vifter"), part_watt(n, Part::Board)), row(tr!("Minne"), part_watt(n, Part::Ram))];
            d.text = tr!("Forsyner hovedkortet, minnet, brikkesettet og M.2-diskene. Alle tallene er estimater.").into();
            d.page = page_watt();
        }
        BusId::SataPower => {
            d.sub = format!("{} → {}", block_title(BlockId::Psu, m), tr!("Disker"));
            d.rows = m.disks.iter().filter(|x| x.link == Link::Sata).map(|x| (x.model.clone(), disk_watt(x, c.settings))).collect();
            d.text = tr!("Diskene måler ikke egen effekt. Tallene er faste antakelser per disktype.").into();
            d.page = page_watt();
        }
        BusId::Memory => {
            d.sub = both(BlockId::Cpu, BlockId::Ram);
            d.rows = vec![row(tr!("Totalt"), F::kb(m.mem_total_kb, 1)), row(tr!("I bruk"), F::pct(n.and_then(|n| n.mem_pct), 1))];
            if let Some(k) = m.modules {
                d.rows.push(row(tr!("Moduler"), F::num(Some(k as f64), 0)));
            }
            d.text = tr!("Tegnet med to kanaler, som er vanlig på stasjonære PC-er. Appen leser ikke kanaloppsettet eller trafikken på bussen.").into();
            d.page = page_system();
        }
        BusId::Pcie => {
            d.sub = both(BlockId::Cpu, BlockId::Gpu);
            let g = m.gpu.clone().unwrap_or_default();
            let width = |v: Option<f64>| v.map(|w| format!("×{}", w.round() as i64)).unwrap_or_else(|| F::DASH.into());
            d.rows = vec![
                row(tr!("Generasjon nå"), gen_text(n.and_then(|n| n.gpu.gen_now))),
                row(tr!("Bredde nå"), width(n.and_then(|n| n.gpu.width))),
                row(tr!("Høyeste generasjon"), gen_text(g.gen_max)),
                row(tr!("Største bredde"), width(g.width_max)),
            ];
            d.text = tr!("Skjermkortet senker PCIe-generasjonen i hvile for å spare strøm. Bredden lagres ikke i historikken, og trafikken på bussen måles ikke.").into();
            d.page = page_gpu();
        }
        BusId::Nvme(i) | BusId::Disk(i) => {
            if let Some(x) = m.disk(i) {
                let v = n.map(|n| n.disk(&x.id)).unwrap_or_default();
                let from = if x.link == Link::Nvme { BlockId::Cpu } else { BlockId::Chipset };
                d.sub = both(from, BlockId::Disk(i));
                d.rows = vec![
                    row(tr!("Leser"), mbps(v.read)),
                    row(tr!("Skriver"), mbps(v.write)),
                    row(tr!("Lenkehastighet"), x.speed.clone().unwrap_or_else(|| F::DASH.into())),
                ];
            }
            d.text = tr!("Farten er målt på disken. Hvilken port disken står i, leses ikke, så plasseringen i skjemaet er den vanlige.").into();
            d.page = page_disks();
        }
        BusId::ChipLink => {
            d.sub = both(BlockId::Cpu, BlockId::Chipset);
            d.rows = vec![row(tr!("Trafikk"), mbps(n.and_then(|n| n.chipset_rate(m))))];
            d.text = tr!("Summen av målt trafikk fra SATA- og USB-disker og nettverket. Selve lenken har ingen teller.").into();
            d.page = page_system();
        }
        BusId::Net => {
            d.sub = both(BlockId::Chipset, BlockId::Net);
            d.rows = vec![row(tr!("Ned"), F::rate(n.and_then(|n| n.rx), None)), row(tr!("Opp"), F::rate(n.and_then(|n| n.tx), None))];
            d.text = tr!("Farten er målt på nettverkskortet.").into();
            d.page = page_net();
        }
        BusId::Audio => {
            d.sub = both(BlockId::Chipset, BlockId::Audio);
            d.text = tr!("Trafikken til lydkortet måles ikke.").into();
            d.page = page_system();
        }
        BusId::AirIn | BusId::AirOut => {
            d.sub = if id == BusId::AirIn { ends(BlockId::Intake, BlockId::CpuCooler) } else { ends(BlockId::CpuCooler, BlockId::Exhaust) };
            d.rows = vec![row(tr!("GPU-vifter"), fan_text(n))];
            d.text = tr!("Vanlig luftvei i et kabinett: inn foran, gjennom kjølerne og ut bak. Appen måler ikke luftstrømmen eller lufttemperaturen.").into();
            d.page = page_system();
        }
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schematic::model::tests::sample;
    use crate::schematic::topology::{LAYERS, build};
    use rigg_core::power::Facts;

    fn live() -> (Machine, Moment, PowerSettings) {
        let (sys, net, t) = sample();
        let m = Machine::build(&sys, Some(&net), Some(&t), None, None);
        let s = PowerSettings::default();
        let n = Moment::live(&t, None, &m, &Facts::default(), &s);
        (m, n, s)
    }

    #[test]
    fn estimater_er_merket_og_målte_tall_ikke() {
        let (m, mut n, s) = live();
        n.gpu.power = Some(182.0);
        let c = Ctx { m: &m, now: Some(&n), replay: false, settings: &s };
        assert!(block(BlockId::Cpu, Layer::Power, &c).key.starts_with('≈'));
        assert!(block(BlockId::Wall, Layer::Power, &c).key.starts_with('≈'));
        assert!(block(BlockId::Disk(0), Layer::Power, &c).key.starts_with('≈'));
        assert_eq!(block(BlockId::Gpu, Layer::Power, &c).key, "182\u{202f}W");
    }

    #[test]
    fn uten_data_finnes_ingen_oppdiktede_tall() {
        let (m, _, s) = live();
        let c = Ctx { m: &m, now: None, replay: true, settings: &s };
        assert_eq!(block(BlockId::Cpu, Layer::All, &c).key, F::DASH);
        assert_eq!(wall_watt(None), F::DASH, "ingen «≈ –»");
        assert_eq!(pcie_now(&c), "PCIe", "uten måling vises bare hva bussen er");
        assert_eq!(activity(BusId::Net, &c), None);
        for id in [BlockId::Cpu, BlockId::Gpu, BlockId::Disk(0), BlockId::Ram, BlockId::Psu] {
            assert_eq!(temperature(id, &m, None), None);
        }
    }

    #[test]
    fn bare_deler_med_sensor_har_temperatur() {
        let (m, mut n, _) = live();
        n.cpu_temp = Some(61.0);
        n.disks.get_mut("H").unwrap().temp = Some(58.0);
        let hdd = m.disks.iter().position(|d| d.id == "H").unwrap();
        assert_eq!(temperature(BlockId::Cpu, &m, Some(&n)), Some(61.0));
        assert_eq!(temperature(BlockId::Disk(hdd), &m, Some(&n)), Some(58.0));
        assert!(over_limit(BlockId::Disk(hdd), &m, Some(&n)), "58 °C er over grensen for en harddisk");
        for id in [BlockId::Ram, BlockId::Psu, BlockId::Vrm, BlockId::Chipset, BlockId::Net, BlockId::Disk(0)] {
            assert_eq!(temperature(id, &m, Some(&n)), None);
        }
    }

    #[test]
    fn pcie_viser_det_som_er_målt() {
        let (mut m, mut n, s) = live();
        m.gpu = Some(crate::schematic::model::GpuDev { gen_max: Some(3.0), width_max: Some(16.0), ..Default::default() });
        n.gpu.gen_now = Some(1.0);
        n.gpu.width = Some(8.0);
        let text = |n: &Moment, replay| pcie_now(&Ctx { m: &m, now: Some(n), replay, settings: &s });
        assert_eq!(text(&n, false), "PCIe ×8 Gen\u{a0}1");
        n.gpu.width = None;
        assert_eq!(text(&n, true), "PCIe Gen\u{a0}1", "bredden finnes ikke i historikken");
        n.gpu.gen_now = None;
        assert_eq!(text(&n, true), "PCIe");
    }

    #[test]
    fn alt_i_skjemaet_har_detaljer_og_snarvei() {
        let (m, n, s) = live();
        for (l, _) in LAYERS {
            let d = build(&m, l);
            for replay in [false, true] {
                let c = Ctx { m: &m, now: (!replay).then_some(&n), replay, settings: &s };
                let hits = d.blocks.iter().map(|b| Hit::Block(b.id)).chain(d.buses.iter().map(|b| Hit::Bus(b.id)));
                for h in hits {
                    let x = details(h, &c);
                    assert!(!x.title.is_empty() && !x.text.is_empty(), "{h:?}");
                    let (page, _) = x.page.unwrap_or_else(|| panic!("{h:?} mangler snarvei"));
                    assert!(crate::pages::PAGES.iter().any(|p| p.id == page));
                }
            }
        }
    }

    #[test]
    fn aktiviteten_følger_farten() {
        let (m, mut n, s) = live();
        let at = |n: &Moment, id| activity(id, &Ctx { m: &m, now: Some(n), replay: false, settings: &s });
        assert!(at(&n, BusId::Nvme(0)).unwrap() > at(&n, BusId::Disk(1)).unwrap());
        assert_eq!(at(&n, BusId::Pcie), None, "PCIe-trafikken måles ikke");
        n.rx = Some(0.0);
        n.tx = Some(0.0);
        assert_eq!(at(&n, BusId::Net), Some(0.0));
        n.rx = None;
        n.tx = None;
        assert_eq!(at(&n, BusId::Net), None);
    }

    #[test]
    fn toppen_i_bøtta_vises_bare_når_den_er_høyere() {
        let f = |v| F::pct(v, 0);
        assert_eq!(with_top(Some(50.0), None, f), "50\u{202f}%");
        assert_eq!(with_top(Some(50.0), Some(50.2), f), "50\u{202f}%");
        assert_eq!(with_top(Some(50.0), Some(71.0), f), "50\u{202f}% (maks 71\u{202f}%)");
    }
}
