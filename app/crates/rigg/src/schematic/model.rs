//! Maskinen (hva som finnes) og øyeblikket (målte verdier på ett tidspunkt).
//!
//! [`Machine`] bygges av `get_system`, `get_network` og prøvene. [`Moment`]
//! kommer enten fra siste prøve ([`Moment::live`]) eller fra historikken
//! (`replay::Track::moment`). Felt uten måling er `None` og vises som «–».

use rigg_core::model::{GpuSample, GpuStatic, Telemetry};
use rigg_core::net::NetInfo;
use rigg_core::power::{self, Breakdown, DiskKind, Facts, PowerSettings, Reading};
use serde_json::Value;
use std::collections::HashMap;

/// Hvordan en disk er koblet til.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Link {
    Nvme,
    Sata,
    Usb,
    /// SD/eMMC og ukjente busser.
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DiskDev {
    pub id: String,
    pub name: String,
    pub model: String,
    pub kind: DiskKind,
    pub link: Link,
    /// «PCIe 3.0 ×4», «6,0 Gb/s».
    pub speed: Option<String>,
    /// Byte.
    pub size: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NetDev {
    pub iface: String,
    pub model: Option<String>,
    pub connection: Option<String>,
    /// `ethernet`, `wifi` …
    pub kind: String,
    pub speed_mbps: Option<u32>,
    pub bus: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuDev {
    pub id: String,
    pub name: String,
    pub vram_mib: Option<f64>,
    pub gen_max: Option<f64>,
    pub width_max: Option<f64>,
    pub temp_slowdown: Option<f64>,
}

/// Delene maskinen består av.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Machine {
    /// `get_system` er lest.
    pub known: bool,
    pub cpu: Option<String>,
    pub cores: Option<u64>,
    pub threads: Option<u64>,
    pub intel: bool,
    pub board: Option<String>,
    pub chipset: Option<String>,
    pub audio: Vec<String>,
    /// Antall SPD-brikker (minnemoduler) kjernen har funnet.
    pub modules: Option<u64>,
    pub mem_total_kb: Option<f64>,
    pub gpu: Option<GpuDev>,
    pub disks: Vec<DiskDev>,
    pub net: Option<NetDev>,
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

/// Kort produsentnavn foran hovedkortet: «Micro-Star International Co., Ltd.» → «MSI».
fn board_vendor(v: &str) -> String {
    let l = v.to_lowercase();
    for (needle, short) in [("micro-star", "MSI"), ("asustek", "ASUS"), ("gigabyte", "Gigabyte"), ("asrock", "ASRock"), ("dell", "Dell"), ("lenovo", "Lenovo"), ("hewlett", "HP")] {
        if l.contains(needle) {
            return short.into();
        }
    }
    v.split([',', '(']).next().unwrap_or(v).trim().to_string()
}

fn link_of(bus: Option<&str>, name: &str) -> Link {
    match bus {
        Some("NVMe") => Link::Nvme,
        Some("SATA") => Link::Sata,
        Some("USB") => Link::Usb,
        None | Some("") if name.starts_with("nvme") => Link::Nvme,
        _ => Link::Other,
    }
}

impl Machine {
    pub fn build(system: &Value, net: Option<&NetInfo>, t: Option<&Telemetry>, gpu: Option<&GpuStatic>, gpu_name: Option<(&str, &str)>) -> Machine {
        let cpu = &system["cpu"];
        let board = &system["board"];
        let mut m = Machine {
            known: system.is_object(),
            cpu: text(&cpu["name"]).filter(|n| n != "Ukjent prosessor"),
            cores: cpu["cores"].as_u64(),
            threads: cpu["threads"].as_u64(),
            intel: cpu["vendor"].as_str() == Some("GenuineIntel"),
            board: text(&board["board_name"]).map(|n| match text(&board["board_vendor"]) {
                Some(v) => format!("{} {n}", board_vendor(&v)),
                None => n,
            }),
            chipset: text(&system["pci"]["chipset"]),
            modules: board["spd"]["chips"].as_u64().filter(|n| *n > 0),
            mem_total_kb: t.and_then(|t| t.sys.mem.total_kb).or_else(|| system["memTotalKB"].as_f64()),
            ..Default::default()
        };
        // Lydkort på hovedkortet; HDMI-lyden på skjermkortet hører til der.
        if let Some(list) = system["pci"]["controllers"].as_array() {
            m.audio = list
                .iter()
                .filter(|c| c["kind"] == "Lyd" && !c["vendor"].as_str().is_some_and(|v| v.contains("NVIDIA")))
                .map(|c| [text(&c["vendor"]), text(&c["name"])].into_iter().flatten().collect::<Vec<_>>().join(" "))
                .collect();
        }
        m.gpu = match (gpu, gpu_name) {
            (Some(s), _) => {
                Some(GpuDev { id: s.id.clone(), name: s.name.clone(), vram_mib: s.vram_total, gen_max: s.pcie_gen_max, width_max: s.pcie_width_max, temp_slowdown: s.temp_slowdown })
            }
            (None, Some((id, name))) => Some(GpuDev { id: id.into(), name: name.into(), ..Default::default() }),
            _ => None,
        };
        m.disks = disks(system, t);
        m.net = net.and_then(rigg_core::net::primary).map(|i| NetDev {
            iface: i.name.clone(),
            model: i.model.clone(),
            connection: i.connection.clone(),
            kind: i.kind.clone(),
            speed_mbps: i.speed_mbps,
            bus: i.bus.clone(),
        });
        m
    }

    pub fn disk(&self, i: usize) -> Option<&DiskDev> {
        self.disks.get(i)
    }
}

/// Diskene i prøven (de som måles), beriket med typen og bussen fra
/// `get_system`. Uten prøve brukes lista fra `get_system`. NVMe først, så
/// SATA, USB og resten.
fn disks(system: &Value, t: Option<&Telemetry>) -> Vec<DiskDev> {
    let list: Vec<&Value> = system["disks"]["disks"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
    let dev = |id: &str, name: &str, model: &str| {
        let v = list.iter().find(|d| d["id"].as_str() == Some(id));
        let get = |k: &str| v.and_then(|v| text(&v[k]));
        DiskDev {
            id: id.into(),
            name: name.into(),
            model: if model.trim().is_empty() { get("model").unwrap_or_else(|| name.into()) } else { model.trim().into() },
            kind: DiskKind::guess(get("kind").as_deref(), name),
            link: link_of(get("bus").as_deref(), name),
            speed: get("link"),
            size: v.and_then(|v| v["size"].as_f64()),
        }
    };
    let mut out: Vec<DiskDev> = match t.filter(|t| !t.sys.disks.is_empty()) {
        Some(t) => t.sys.disks.iter().map(|d| dev(&d.id, &d.name, &d.model)).collect(),
        None => list
            .iter()
            .filter(|d| d["bus"] != "Virtuell")
            .filter_map(|d| Some(dev(d["id"].as_str()?, d["name"].as_str().unwrap_or(""), d["model"].as_str().unwrap_or(""))))
            .collect(),
    };
    out.sort_by_key(|d| (d.link, d.kind == DiskKind::Hdd));
    out
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DiskNow {
    pub read: Option<f64>,
    pub write: Option<f64>,
    pub busy: Option<f64>,
    pub temp: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuNow {
    pub temp: Option<f64>,
    pub util: Option<f64>,
    pub mem_util: Option<f64>,
    pub core: Option<f64>,
    pub mem_clock: Option<f64>,
    pub power: Option<f64>,
    pub limit: Option<f64>,
    pub fan: Option<f64>,
    pub rpm: Vec<Option<f64>>,
    pub vram_used: Option<f64>,
    pub gen_now: Option<f64>,
    pub width: Option<f64>,
}

/// Høyeste verdi i historikkbøtta (snittet står i [`Moment`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tops {
    pub cpu_load: Option<f64>,
    pub cpu_temp: Option<f64>,
    pub gpu_temp: Option<f64>,
    pub gpu_util: Option<f64>,
    pub gpu_power: Option<f64>,
}

/// Målte verdier på ett tidspunkt.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moment {
    pub t: i64,
    pub cpu_load: Option<f64>,
    pub cpu_temp: Option<f64>,
    /// Snittet av kjernene som er på.
    pub cpu_mhz: Option<f64>,
    pub mem_pct: Option<f64>,
    pub gpu: GpuNow,
    pub disks: HashMap<String, DiskNow>,
    pub rx: Option<f64>,
    pub tx: Option<f64>,
    /// Nettfarten er summen av alle kortene (eldre historikk).
    pub net_total: bool,
    pub power: Option<Breakdown>,
    /// Virkningsgraden brukt i `power`, %.
    pub efficiency: f64,
    pub tops: Tops,
}

/// Effekten bare når prosessoren har last eller måling; uten det finnes det
/// ikke noe grunnlag for summen.
pub fn breakdown(r: &Reading, facts: &Facts, s: &PowerSettings) -> Option<Breakdown> {
    (r.cpu_load.is_some() || r.cpu_w.is_some()).then(|| power::breakdown(r, facts, s))
}

impl Moment {
    /// Øyeblikket fra siste prøve.
    pub fn live(t: &Telemetry, gpu: Option<&GpuSample>, m: &Machine, facts: &Facts, s: &PowerSettings) -> Moment {
        let sys = &t.sys;
        let mhz: Vec<f64> = sys.cpu.core_mhz.iter().flatten().copied().filter(|v| v.is_finite()).collect();
        let g = gpu.map(|g| GpuNow {
            temp: g.temp,
            util: g.gpu_util,
            mem_util: g.mem_util,
            core: g.core_clock,
            mem_clock: g.mem_clock,
            power: g.power,
            limit: g.power_limit,
            fan: g.fan,
            rpm: g.fan_rpm.clone(),
            vram_used: g.vram_used,
            gen_now: g.pcie_gen,
            width: g.pcie_width,
        });
        let n = m.net.as_ref().and_then(|n| sys.net.get(&n.iface));
        let (r, _) = crate::watt::reading(t);
        Moment {
            t: t.t,
            cpu_load: sys.cpu.load,
            cpu_temp: sys.cpu.temp,
            cpu_mhz: (!mhz.is_empty()).then(|| mhz.iter().sum::<f64>() / mhz.len() as f64),
            mem_pct: rigg_core::sensormeta::mem_used_pct(sys),
            gpu: g.unwrap_or_default(),
            disks: sys.disks.iter().map(|d| (d.id.clone(), DiskNow { read: d.read, write: d.write, busy: d.busy, temp: d.temp })).collect(),
            rx: n.and_then(|n| n.rx),
            tx: n.and_then(|n| n.tx),
            net_total: false,
            power: breakdown(&r, facts, s),
            efficiency: s.psu_efficiency_pct,
            tops: Tops::default(),
        }
    }

    pub fn disk(&self, id: &str) -> DiskNow {
        self.disks.get(id).copied().unwrap_or_default()
    }

    /// Målt trafikk gjennom brikkesettet i skjemaet: SATA-, USB- og andre
    /// disker, og nettverket.
    pub fn chipset_rate(&self, m: &Machine) -> Option<f64> {
        let disks = m.disks.iter().filter(|d| d.link != Link::Nvme).map(|d| self.disk(&d.id)).flat_map(|d| [d.read, d.write]);
        let v: Vec<f64> = disks.chain([self.rx, self.tx]).flatten().filter(|v| v.is_finite()).collect();
        (!v.is_empty()).then(|| v.iter().sum())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use rigg_core::disk::DiskSample;
    use rigg_core::net::NetIface;
    use serde_json::json;

    pub fn sample() -> (Value, NetInfo, Telemetry) {
        let system = json!({
            "cpu": {"vendor": "AuthenticAMD", "name": "AMD Ryzen 7 2700X Eight-Core Processor", "cores": 8, "threads": 16},
            "board": {"board_vendor": "Micro-Star International Co., Ltd.", "board_name": "B450 TEST", "spd": {"chips": 2}},
            "pci": {"chipset": "AMD 400 Series Chipset", "controllers": [
                {"kind": "Lyd", "vendor": "NVIDIA", "name": "HDMI Audio"},
                {"kind": "Lyd", "vendor": "AMD", "name": "HD Audio"},
                {"kind": "USB", "vendor": "AMD", "name": "USB"}]},
            "disks": {"disks": [
                {"id": "H", "name": "sdb", "kind": "HDD", "bus": "SATA", "link": "6,0 Gb/s"},
                {"id": "U", "name": "sdd", "kind": "SSD", "bus": "USB"},
                {"id": "S", "name": "sda", "kind": "SSD", "bus": "SATA"},
                {"id": "N", "name": "nvme0n1", "kind": "NVMe", "bus": "NVMe", "link": "PCIe 3.0 ×4"}]},
        });
        let mut t = Telemetry { t: 1_000, ..Default::default() };
        t.sys.cpu.load = Some(25.0);
        t.sys.cpu.core_mhz = vec![Some(3000.0), None, Some(4000.0)];
        t.sys.mem.total_kb = Some(32.0 * 1024.0 * 1024.0);
        t.sys.mem.used_kb = Some(8.0 * 1024.0 * 1024.0);
        for (id, name, read) in [("H", "sdb", 5e6), ("U", "sdd", 1e6), ("S", "sda", 2e6), ("N", "nvme0n1", 100e6)] {
            t.sys.disks.push(DiskSample { id: id.into(), name: name.into(), model: format!("Modell {id}"), read: Some(read), write: Some(0.0), ..Default::default() });
        }
        t.sys.net.insert("enp5s0".into(), rigg_core::model::NetSample { rx: Some(3e6), tx: Some(1e6), ..Default::default() });
        let net = NetInfo { ifaces: vec![NetIface { name: "enp5s0".into(), kind: "ethernet".into(), default_route: true, speed_mbps: Some(1000), ..Default::default() }], ..Default::default() };
        (system, net, t)
    }

    #[test]
    fn maskinen_fra_ekte_felt() {
        let (sys, net, t) = sample();
        let m = Machine::build(&sys, Some(&net), Some(&t), None, None);
        assert_eq!(m.board.as_deref(), Some("MSI B450 TEST"));
        assert_eq!(m.audio, vec!["AMD HD Audio"], "HDMI-lyden på skjermkortet er ikke hovedkortets");
        assert_eq!(m.modules, Some(2));
        let order: Vec<&str> = m.disks.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(order, ["N", "S", "H", "U"]);
        assert_eq!(m.disks[0].link, Link::Nvme);
        assert_eq!(m.disks[3].link, Link::Usb, "USB tegnes aldri som SATA");
        assert_eq!(m.net.as_ref().unwrap().iface, "enp5s0");
        assert!(m.gpu.is_none());
    }

    #[test]
    fn øyeblikket_fra_prøven() {
        let (sys, net, t) = sample();
        let m = Machine::build(&sys, Some(&net), Some(&t), None, None);
        let facts = Facts { spec_tdp: Some(105.0), disks: vec![DiskKind::Nvme] };
        let n = Moment::live(&t, None, &m, &facts, &PowerSettings::default());
        assert_eq!(n.cpu_mhz, Some(3500.0));
        assert_eq!(n.mem_pct, Some(25.0));
        assert_eq!(n.gpu, GpuNow::default(), "uten kort er alt tomt");
        assert_eq!(n.chipset_rate(&m), Some(5e6 + 1e6 + 2e6 + 4e6), "NVMe går utenom brikkesettet");
        assert!(n.power.is_some());
        // Uten CPU-måling finnes det ikke noe grunnlag for effekten.
        let empty = Moment::live(&Telemetry::default(), None, &m, &facts, &PowerSettings::default());
        assert!(empty.power.is_none());
        assert_eq!(empty.chipset_rate(&m), None);
    }

    #[test]
    fn uten_get_system_gjettes_bare_nvme() {
        let (_, _, t) = sample();
        let m = Machine::build(&Value::Null, None, Some(&t), None, None);
        assert!(!m.known && m.cpu.is_none() && m.net.is_none());
        assert_eq!(m.disks[0].link, Link::Nvme);
        assert!(m.disks[1..].iter().all(|d| d.link == Link::Other));
    }
}
