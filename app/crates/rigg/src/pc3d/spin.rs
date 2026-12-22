//! Viftene: hvilke appen faktisk kan lese farten på, og hvor fort de går i
//! modellen.
//!
//! Skjermkortet oppgir viftene sine selv. På hovedkortet må sensoren hete
//! det den måler («CPU Fan», «Rear Fan»). Ved ukjent fart kan 3D-modellen
//! anslå en visuell fart. Målt null er alltid stillstand.
//!
//! Farten er skalert ned. I virkelig fart ville bladene gått flere steg per
//! bilde, og viften sett ut til å stå, hoppe eller gå baklengs.

use super::{Comp, Layer, Mount};
use rigg_core::model::{GpuSample, HwmonDevice};

/// Det appen vet om farten til en vifte.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Fan {
    #[default]
    Unknown,
    /// Målt turtall (o/min).
    Rpm(f64),
    /// Bare viftefarten i prosent er oppgitt. Den gir ikke noe turtall.
    Percent(f64),
    /// Anslåtte omdreininger per sekund i 3D, aldri et sensortall.
    Estimated(f64),
}

/// En omdreining i modellen er 50 i virkeligheten: 1500 o/min går rundt på to
/// sekunder.
const SCALE: f64 = 1.0 / 50.0;
/// Omdreininger i sekundet. Med ni blader og 28 bilder i sekundet går bladene
/// da høyst en drøy tredel av veien til det neste for hvert bilde.
const MAX: f64 = 1.1;

impl Fan {
    /// Farten i modellen, i omdreininger per sekund.
    pub fn rate(self) -> f32 {
        let r = match self {
            Fan::Unknown => 0.0,
            Fan::Estimated(r) => r,
            Fan::Rpm(v) => v / 60.0 * SCALE,
            Fan::Percent(p) => p.min(100.0) / 100.0,
        };
        r.clamp(0.0, MAX) as f32
    }
}

/// Viftene som kan gå hver for seg.
pub const SLOTS: usize = 8;
pub const GPU: usize = 0;
const GPU_FANS: usize = 3;
pub const AIR: usize = 3;
pub const RADIATOR: usize = 4;
pub const PSU: usize = 5;
pub const REAR: usize = 6;
pub const FRONT: usize = 7;

pub type Fans = [Fan; SLOTS];

/// Plassen til en vifte i modellen. `nth` er nummeret blant viftene på
/// skjermkortet.
pub fn slot(comp: Comp, layer: Option<Layer>, nth: usize) -> usize {
    match comp {
        Comp::Gpu => GPU + nth.min(GPU_FANS - 1),
        Comp::AirCooler => AIR,
        Comp::Psu => PSU,
        Comp::Fans if layer == Some(Layer::FanRear) => REAR,
        Comp::Fans => FRONT,
        _ => RADIATOR,
    }
}

/// Plassene til viftene i en del.
pub fn slots_of(comp: Comp, mount: Mount) -> &'static [usize] {
    match comp {
        Comp::Gpu => &[0, 1, 2],
        Comp::AirCooler => &[AIR],
        Comp::Push | Comp::Pull | Comp::Radiator => &[RADIATOR],
        Comp::Psu => &[PSU],
        Comp::Fans if mount == Mount::Rear => &[FRONT],
        Comp::Fans if mount == Mount::Front => &[REAR],
        Comp::Fans => &[REAR, FRONT],
        _ => &[],
    }
}

/// Hvilken vifte en sensor på hovedkortet, kjølingen eller strømforsyningen
/// hører til, ut fra navnet den selv oppgir.
fn named(dev: &str, label: &str) -> Option<usize> {
    let (dev, l) = (dev.to_ascii_lowercase(), label.to_ascii_lowercase());
    let has = |w: &[&str]| w.iter().any(|w| l.contains(w));
    if has(&["pump"]) {
        return None;
    }
    if dev.starts_with("corsairpsu") || has(&["psu"]) {
        return Some(PSU);
    }
    if !has(&["fan"]) {
        return None;
    }
    if ["kraken", "x53", "z53"].iter().any(|k| dev.starts_with(k)) || has(&["radiator", "aio"]) {
        return Some(RADIATOR);
    }
    if has(&["cpu", "processor"]) {
        // «CPU_OPT» er et uttak til, og kan drive hva som helst.
        return (!has(&["opt"])).then_some(AIR);
    }
    if has(&["rear"]) {
        return Some(REAR);
    }
    has(&["front"]).then_some(FRONT)
}

thread_local! {
    static ALL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Lar viftene uten måling gå (`RIGG_PC_DEL=maal`), så tegningen kan
/// sammenlignes med da alle gikk hele tiden.
pub(crate) fn debug_all() {
    ALL.with(|a| a.set(true));
}

/// Viftene slik de er målt i siste prøve.
pub fn read(gpu: Option<&GpuSample>, hwmon: &[HwmonDevice]) -> Fans {
    let mut out = [Fan::Unknown; SLOTS];
    let ok = |v: Option<f64>| v.filter(|v| v.is_finite() && *v >= 0.0);
    if let Some(g) = gpu {
        // Et kort med tre vifter oppgir ofte to: de siste deler styring.
        let n = g.fan_rpm.len().max(g.fans.len());
        for (i, f) in out[GPU..GPU + GPU_FANS].iter_mut().enumerate() {
            let at = |v: &[Option<f64>]| ok(v.get(i.min(n.saturating_sub(1))).copied().flatten());
            *f = match (at(&g.fan_rpm), at(&g.fans).or(ok(g.fan))) {
                (Some(rpm), _) => Fan::Rpm(rpm),
                (None, Some(p)) => Fan::Percent(p),
                _ => Fan::Unknown,
            };
        }
    }
    let mut seen = [0; SLOTS];
    for (d, s) in hwmon.iter().flat_map(|d| d.sensors.iter().filter(|s| s.kind == "fan").map(move |s| (d, s))) {
        let Some(i) = named(&d.name, &s.label) else { continue };
        seen[i] += 1;
        // To sensorer med samme navn: ingen av dem kan plasseres.
        out[i] = ok(s.value).filter(|_| seen[i] == 1).map_or(Fan::Unknown, Fan::Rpm);
    }
    if ALL.with(std::cell::Cell::get) {
        out.iter_mut().filter(|f| **f == Fan::Unknown).for_each(|f| *f = Fan::Rpm(1200.0));
    }
    out
}

/// En egen kopi for 3D. Kjøleren følger CPU-en, skjermkortet sin egen
/// temperatur og kabinettet den varmeste av de to. Uten temperatur brukes
/// rolig grunnfart. Push og pull deler radiatorens plass og dermed fart.
pub fn for_3d(mut fans: Fans, cpu: Option<f64>, gpu: Option<f64>) -> Fans {
    let heat = |t: Option<f64>| {
        let t = t.filter(|t| t.is_finite()).unwrap_or(30.0);
        ((t - 30.0) / 55.0).clamp(0.0, 1.0)
    };
    let (cpu, gpu) = (heat(cpu), heat(gpu));
    let case = cpu.max(gpu);
    for (i, fan) in fans.iter_mut().enumerate() {
        if *fan == Fan::Unknown {
            *fan = Fan::Estimated(match i {
                AIR | RADIATOR => 0.25 + 0.45 * cpu,
                FRONT | REAR => 0.20 + 0.30 * case,
                PSU => 0.15 + 0.25 * case,
                _ => 0.28 + 0.52 * gpu,
            });
        }
    }
    fans
}

/// Hvor langt hver vifte har gått, og farten nå.
#[derive(Clone, Debug)]
pub struct Wheels {
    pub fans: Fans,
    pub angle: [f32; SLOTS],
    rate: [f32; SLOTS],
}

/// Vinkelen viftene står i før de har gått.
pub const REST: [f32; SLOTS] = [1.1, 1.1, 1.1, 0.4, 0.4, 0.18, 0.4, 0.4];

impl Default for Wheels {
    fn default() -> Wheels {
        Wheels { fans: [Fan::Unknown; SLOTS], angle: REST, rate: [0.0; SLOTS] }
    }
}

impl Wheels {
    /// Nye målinger. `true` når en vifte som står, skal begynne å gå.
    pub fn set(&mut self, fans: &Fans) -> bool {
        // Når første avlesning viser null, skal et tidligere anslag
        // ikke få viften til å fortsette å snurre.
        for (i, f) in fans.iter().enumerate() {
            if matches!(self.fans[i], Fan::Estimated(_)) && f.rate() == 0.0 {
                self.rate[i] = 0.0;
            }
        }
        let start = fans.iter().zip(&self.rate).any(|(f, r)| f.rate() > 0.0 && *r == 0.0);
        self.fans = *fans;
        start
    }

    /// Ett steg. `shown` er viftene som synes; bare de holder tegningen i gang.
    /// `true` når minst én av dem har gått videre.
    pub fn step(&mut self, dt: f32, full: bool, shown: &[bool; SLOTS]) -> bool {
        let mut moved = false;
        for (i, seen) in shown.iter().enumerate() {
            let goal = self.fans[i].rate();
            let r = &mut self.rate[i];
            if !full {
                *r = 0.0;
                continue;
            }
            // Farten endres mykt, også når viften stopper.
            *r = if *seen { super::smooth_to(*r, goal, dt, 0.7) } else { goal };
            if (*r - goal).abs() < 0.01 {
                *r = goal;
            }
            if *seen && *r > 0.0 {
                let turn = std::f32::consts::TAU;
                self.angle[i] = (self.angle[i] + *r * turn * dt).rem_euclid(100.0 * turn);
                moved = true;
            }
        }
        moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rigg_core::model::HwmonSensor;

    fn dev(name: &str, fans: &[(&str, Option<f64>)]) -> HwmonDevice {
        let sensors = fans.iter().map(|(l, v)| HwmonSensor { kind: "fan".into(), label: (*l).into(), value: *v, ..Default::default() }).collect();
        HwmonDevice { name: name.into(), sensors, ..Default::default() }
    }

    fn gpu(rpm: &[Option<f64>], pct: &[Option<f64>], max: Option<f64>) -> GpuSample {
        GpuSample { fan_rpm: rpm.to_vec(), fans: pct.to_vec(), fan: max, ..Default::default() }
    }

    #[test]
    fn hver_gpu_vifte_folger_sitt_eget_turtall() {
        let f = read(Some(&gpu(&[Some(1500.0), Some(0.0), None], &[Some(50.0), Some(30.0), Some(40.0)], Some(50.0))), &[]);
        assert_eq!(f[..3], [Fan::Rpm(1500.0), Fan::Rpm(0.0), Fan::Percent(40.0)]);
        assert_eq!(f[1].rate(), 0.0, "0 o/min står stille selv om prosenten er 30");
        assert!(f[2].rate() > 0.0);
        assert!(f[3..].iter().all(|f| *f == Fan::Unknown));
        // To oppgitte vifter på et kort med tre: den tredje følger den andre.
        let f = read(Some(&gpu(&[Some(1000.0), Some(1200.0)], &[], None)), &[]);
        assert_eq!(f[..3], [Fan::Rpm(1000.0), Fan::Rpm(1200.0), Fan::Rpm(1200.0)]);
        // Bare den samlede prosenten.
        let f = read(Some(&gpu(&[], &[], Some(35.0))), &[]);
        assert_eq!(f[..3], [Fan::Percent(35.0); 3]);
        assert_eq!(read(Some(&gpu(&[], &[], None)), &[])[0], Fan::Unknown);
        assert_eq!(read(Some(&gpu(&[Some(f64::NAN)], &[Some(-1.0)], None)), &[])[0], Fan::Unknown);
    }

    #[test]
    fn hovedkortet_ma_si_hvilken_vifte_det_er() {
        let one = |name: &str, l: &str| read(None, &[dev(name, &[(l, Some(900.0))])]);
        let only = |f: Fans, i: usize| f.iter().enumerate().all(|(k, v)| *v == if k == i { Fan::Rpm(900.0) } else { Fan::Unknown });
        assert!(only(one("asusec", "CPU Fan"), AIR));
        assert!(only(one("dell_smm", "Processor Fan"), AIR));
        assert!(only(one("dell_smm", "Rear Fan"), REAR));
        assert!(only(one("dell_smm", "Front Fan"), FRONT));
        assert!(only(one("corsairpsu", "psu fan"), PSU));
        assert!(only(one("z53", "Fan speed"), RADIATOR));
        for (name, l) in [("nct6798", ""), ("nct6798", "fan1"), ("asus", "Chassis Fan 2"), ("asus", "CPU Optional Fan"), ("asus", "AIO Pump"), ("z53", "Pump speed"), ("nct6798", "SYSFANIN")] {
            assert_eq!(one(name, l), [Fan::Unknown; SLOTS], "{name} {l}");
        }
        // To med samme navn, og en uten verdi.
        assert_eq!(read(None, &[dev("a", &[("Rear Fan", Some(700.0)), ("Rear Fan", Some(900.0))])])[REAR], Fan::Unknown);
        assert_eq!(read(None, &[dev("a", &[("CPU Fan", None)])])[AIR], Fan::Unknown);
        assert_eq!(read(None, &[dev("a", &[("CPU Fan", Some(0.0))])])[AIR], Fan::Rpm(0.0), "0 er målt");
    }

    #[test]
    fn bare_ukjent_fart_anslaas_i_3d() {
        let gpu = gpu(&[Some(0.0), None, None], &[Some(50.0), Some(0.0), Some(35.0)], None);
        let raw = read(Some(&gpu), &[dev("kort", &[("Rear Fan", Some(900.0)), ("AIO Fan", Some(0.0))])]);
        let model = for_3d(raw, Some(90.0), Some(80.0));
        assert_eq!(model[..3], [Fan::Rpm(0.0), Fan::Percent(0.0), Fan::Percent(35.0)]);
        assert_eq!(model[REAR], Fan::Rpm(900.0));
        assert_eq!(model[RADIATOR].rate(), 0.0);
        assert!(matches!(model[FRONT], Fan::Estimated(_)));
        assert_eq!(raw[FRONT], Fan::Unknown);
    }

    #[test]
    fn maaling_paa_null_stopper_et_anslag_med_en_gang() {
        let mut wheels = Wheels::default();
        let all = [true; SLOTS];
        wheels.set(&for_3d(Fans::default(), None, None));
        assert!(wheels.step(0.1, true, &all));
        let at = wheels.angle;
        wheels.set(&[Fan::Rpm(0.0); SLOTS]);
        assert!(!wheels.step(0.1, true, &all));
        assert_eq!(wheels.angle, at);
    }

    #[test]
    fn anslaget_folger_temperaturen_og_har_en_rolig_grunnfart() {
        let model = |cpu, gpu| for_3d(Fans::default(), cpu, gpu);
        let base = model(None, None);
        assert_eq!(base, model(Some(f64::NAN), Some(f64::INFINITY)));
        let cpu = model(Some(85.0), None);
        let gpu = model(None, Some(85.0));
        for i in 0..SLOTS {
            assert!(base[i].rate() > 0.0);
            assert_eq!(cpu[i].rate() > base[i].rate(), i >= GPU_FANS);
            assert_eq!(gpu[i].rate() > base[i].rate(), !matches!(i, AIR | RADIATOR));
        }
        assert_eq!(model(Some(85.0), Some(85.0)), model(Some(150.0), Some(150.0)));
    }

    #[test]
    fn farten_er_rolig_og_stiger_med_turtallet() {
        let mut last = 0.0;
        for v in 1..=40 {
            let r = Fan::Rpm(f64::from(v) * 100.0).rate();
            assert!(r >= last && r > 0.0);
            last = r;
        }
        // Ni blader: høyst 40 % av veien til neste blad per bilde ved 28 b/s.
        for f in [Fan::Rpm(1e6), Fan::Percent(100.0), Fan::Percent(900.0)] {
            assert!(f.rate() / 28.0 * 9.0 < 0.4, "{f:?} blinker");
        }
        assert_eq!(Fan::Unknown.rate(), 0.0);
    }

    #[test]
    fn bare_synlige_vifter_i_gang_holder_tegningen_i_gang() {
        let mut w = Wheels::default();
        let all = [true; SLOTS];
        assert!(!w.step(0.04, true, &all), "ingen måling, ingen bevegelse");
        let mut fans = [Fan::Unknown; SLOTS];
        fans[1] = Fan::Rpm(1500.0);
        fans[2] = Fan::Rpm(0.0);
        assert!(w.set(&fans));
        let before = w.angle;
        assert!(w.step(0.04, true, &all));
        assert!(w.angle[1] != before[1], "vifte 2 går");
        assert!((0..SLOTS).filter(|i| *i != 1).all(|i| w.angle[i] == before[i]), "de andre står");
        // Skjult: ingenting å tegne.
        let mut hidden = all;
        hidden[1] = false;
        assert!(!w.step(0.04, true, &hidden));
        // Uten full bevegelse står alt, uansett turtall.
        let at = w.angle;
        assert!(!w.step(0.04, false, &all));
        assert_eq!(w.angle, at);
        // Stopper viften, glir den ned og faller helt til ro.
        w.step(0.04, true, &all);
        fans[1] = Fan::Rpm(0.0);
        assert!(!w.set(&fans), "ingenting skal starte");
        let n = (0..400).take_while(|_| w.step(0.04, true, &all)).count();
        assert!((1..200).contains(&n), "{n} steg til ro");
    }
}
