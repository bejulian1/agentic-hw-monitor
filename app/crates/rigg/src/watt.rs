//! Wattmålerens økt: teller energien fra appen starter (eller fra
//! «Tilbakestill») til den lukkes, også når siden ikke vises. Regnestykket
//! står i `rigg_core::power`; her kobles det til prøvene og de faste dataene.
//!
//! De faste dataene (CPU-modellen for TDP og disktypene) kommer fra
//! `get_system`, som tjenesten har i minnet. Den hentes en gang litt etter
//! tilkoblingen, så oppstarten ikke venter på den, og på nytt når siden vises
//! uten disklisten.

use crate::state::{App, Conn};
use rigg_core::model::Telemetry;
use rigg_core::power::{self, Breakdown, DiskKind, Extra, Facts, Reading, Session};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::rc::Rc;

/// Hvor lenge etter tilkoblingen de faste dataene hentes (ms).
const FACTS_DELAY_MS: u64 = 4_000;

#[derive(Default)]
pub struct Meter {
    pub session: Session,
    /// Fordelingen i siste prøve.
    pub last: Option<Breakdown>,
    /// Det som ble målt i siste prøve, og hwmon-sensorene utenfor summen.
    pub reading: Option<Reading>,
    pub extras: Vec<Extra>,
    /// Øker når de faste dataene endres (grafen regner anslaget på nytt).
    pub facts_gen: u32,
    /// TDP fra modelltabellen og navnet på prosessoren.
    pub spec_tdp: Option<f64>,
    pub cpu_name: Option<String>,
    /// Disktypen per disk-ID fra `get_system` («NVMe», «SSD», «HDD»).
    kinds: HashMap<String, String>,
    /// `get_system` er lest (med diskene).
    pub facts_done: bool,
    loading: bool,
}

impl Meter {
    /// Fakta for estimatet, med diskene i prøven.
    pub fn facts(&self, t: &Telemetry) -> Facts {
        let disks = t.sys.disks.iter().map(|d| DiskKind::guess(self.kinds.get(&d.id).map(String::as_str), &d.name)).collect();
        Facts { spec_tdp: self.spec_tdp, disks }
    }

    fn adopt(&mut self, v: &Value) {
        let cpu = &v["cpu"];
        if let (Some(vendor), Some(name)) = (cpu["vendor"].as_str(), cpu["name"].as_str()) {
            self.spec_tdp = rigg_core::cpu_specs::lookup(vendor, name).map(|s| f64::from(s.tdp_w));
            self.cpu_name = Some(name.to_string());
        }
        if let Some(list) = v["disks"]["disks"].as_array() {
            self.kinds = list.iter().filter_map(|d| Some((d["id"].as_str()?.to_string(), d["kind"].as_str().unwrap_or("").to_string()))).collect();
            self.facts_done = true;
        }
        self.facts_gen += 1;
    }
}

/// Det som er målt i en prøve: alle skjermkortene, og prosessoren fra
/// RAPL-pakkene eller (når RAPL mangler) CPU-sensorene i hwmon. Resten av
/// hwmon-sensorene kommer tilbake for seg, utenfor summen.
pub fn reading(t: &Telemetry) -> (Reading, Vec<Extra>) {
    let gpu: Vec<f64> = t.gpus.values().filter_map(|g| g.power).filter(|w| w.is_finite() && *w >= 0.0).collect();
    let hw = power::hwmon_powers(&t.sys);
    let (cpu_w, cpu_src) = power::measured_cpu(t.sys.cpu_package_w(), &hw);
    let r = Reading { gpu_w: (!gpu.is_empty()).then(|| gpu.iter().sum()), cpu_w, cpu_src, cpu_load: t.sys.cpu.load, mem_total_kb: t.sys.mem.total_kb };
    (r, power::extras(&hw, cpu_src))
}

/// Henter de faste dataene (én forespørsel om gangen).
pub fn load_facts(app: &Rc<App>) {
    if app.watt.borrow().loading || !app.client.is_connected() {
        return;
    }
    app.watt.borrow_mut().loading = true;
    let a = app.clone();
    app.client.request("get_system", json!({}), move |res| {
        let mut m = a.watt.borrow_mut();
        m.loading = false;
        if let Ok(v) = res {
            m.adopt(&v);
        }
    });
}

/// Nullstiller økten («Tilbakestill»).
pub fn reset(app: &App) {
    let mut m = app.watt.borrow_mut();
    m.session.reset();
    m.last = None;
    m.reading = None;
}

/// Kobler økten til prøvene. Kalles før skallet bygges, så telleren er
/// oppdatert når sidene får den samme prøven.
pub fn install(app: &Rc<App>) {
    let w = Rc::downgrade(app);
    app.on_telemetry.connect(move |_| {
        let Some(a) = w.upgrade() else { return };
        let Some(t) = a.telemetry() else { return };
        let s = a.settings().power.clone();
        let mut m = a.watt.borrow_mut();
        let (r, extras) = reading(&t);
        let b = power::breakdown(&r, &m.facts(&t), &s);
        let gap = power::gap_limit_ms(t.interval_ms.max(a.settings().interval_ms));
        m.session.push(t.t, &b, gap);
        m.session.push_extras(t.t, &extras, gap);
        m.last = Some(b);
        m.reading = Some(r);
        m.extras = extras;
    });
    let w = Rc::downgrade(app);
    app.on_conn.connect(move |c| {
        if *c != Conn::Connected {
            return;
        }
        let w = w.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(FACTS_DELAY_MS), move || {
            if let Some(a) = w.upgrade()
                && !a.watt.borrow().facts_done
            {
                load_facts(&a);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use rigg_core::model::{GpuSample, PowerZone, SysSample};

    #[test]
    fn alle_kortene_og_pakkene_maales() {
        let mut t = Telemetry::default();
        t.gpus.insert("0000:01:00.0".into(), GpuSample { power: Some(150.0), ..Default::default() });
        t.gpus.insert("0000:02:00.0".into(), GpuSample { power: Some(30.0), ..Default::default() });
        t.gpus.insert("0000:03:00.0".into(), GpuSample::default());
        t.sys = SysSample { powercap: vec![PowerZone { id: "intel-rapl:0".into(), name: "package-0".into(), top: true, power: Some(44.0), err: None }], ..Default::default() };
        let (r, _) = reading(&t);
        assert_eq!(r.gpu_w, Some(180.0));
        assert_eq!(r.cpu_w, Some(44.0));
        assert_eq!(r.cpu_src, Some(power::CpuSource::Rapl));
        assert_eq!(reading(&Telemetry::default()).0.gpu_w, None, "uten kort: ingen måling");
        // hwmon: zenpower brukes bare når RAPL mangler, og vises ellers for seg.
        let zen = rigg_core::model::HwmonDevice {
            id: "hwmon3".into(),
            name: "zenpower".into(),
            sensors: vec![rigg_core::model::HwmonSensor { id: "hwmon3/power1".into(), kind: "power".into(), key: "power1".into(), label: "SVI2_P_Core".into(), value: Some(38.0), err: None }],
        };
        t.sys.hwmon = vec![zen];
        let (r, ex) = reading(&t);
        assert_eq!((r.cpu_w, ex.len()), (Some(44.0), 1), "RAPL vinner, zenpower står utenfor summen");
        t.sys.powercap.clear();
        let (r, ex) = reading(&t);
        assert_eq!((r.cpu_w, r.cpu_src, ex.len()), (Some(38.0), Some(power::CpuSource::Hwmon), 0));
    }

    #[test]
    fn disktypene_fra_get_system() {
        let mut m = Meter::default();
        m.adopt(&json!({"cpu": {"vendor": "AuthenticAMD", "name": "AMD Ryzen 7 2700X Eight-Core Processor"}, "disks": {"disks": [{"id": "S1", "kind": "HDD"}]}}));
        assert_eq!(m.spec_tdp, Some(105.0));
        assert!(m.facts_done);
        let mut t = Telemetry::default();
        t.sys.disks = vec![
            rigg_core::disk::DiskSample { id: "S1".into(), name: "sda".into(), ..Default::default() },
            rigg_core::disk::DiskSample { id: "S2".into(), name: "nvme0n1".into(), ..Default::default() },
        ];
        assert_eq!(m.facts(&t).disks, vec![DiskKind::Hdd, DiskKind::Nvme]);
        let mut u = Meter::default();
        u.adopt(&json!({"cpu": {"vendor": "GenuineIntel", "name": "Ukjent"}}));
        assert_eq!(u.spec_tdp, None);
        assert!(!u.facts_done, "uten diskliste hentes dataene igjen");
    }
}
