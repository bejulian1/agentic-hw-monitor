//! Komponentregisteret: hver del på kretskortet og i viftemotoren med
//! referanse, plass, typisk verdi og nettene den sitter på.

use crate::lys3d::layout::{self as l, Role};
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Gpu,
    Memory,
    Coil,
    PowerStage,
    PolyCap,
    Mlcc,
    Resistor,
    Shunt,
    Fuse,
    Controller,
    Flash,
    Crystal,
    Regulator,
    Monitor,
    LedDriver,
    UsbPd,
    PowerPlug,
    EdgePlug,
    VideoPort,
    Header,
    TestPad,
    // Viftemotoren.
    MotorDriver,
    Hall,
    Winding,
    Magnet,
    Bearing,
    Rotor,
}

impl Kind {
    pub const ALL: [Kind; 27] = [
        Kind::Gpu,
        Kind::Memory,
        Kind::Coil,
        Kind::PowerStage,
        Kind::PolyCap,
        Kind::Mlcc,
        Kind::Resistor,
        Kind::Shunt,
        Kind::Fuse,
        Kind::Controller,
        Kind::Flash,
        Kind::Crystal,
        Kind::Regulator,
        Kind::Monitor,
        Kind::LedDriver,
        Kind::UsbPd,
        Kind::PowerPlug,
        Kind::EdgePlug,
        Kind::VideoPort,
        Kind::Header,
        Kind::TestPad,
        Kind::MotorDriver,
        Kind::Hall,
        Kind::Winding,
        Kind::Magnet,
        Kind::Bearing,
        Kind::Rotor,
    ];
}

/// Nettene. Tallet er fasen, minnebrikken, linjen eller utgangen (1-basert).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Net {
    /// 12 V før sikringen: 1 = 8-pin, 2 = 6-pin, 3 = PCIe-sporet.
    In(u8),
    /// Mellom sikringen og målemotstanden.
    Fused(u8),
    V12,
    Switch(u8),
    Pwm(u8),
    Vcore,
    Vddq,
    V3,
    V18,
    AuxSwitch,
    Gnd,
    Dq(u8),
    /// PCIe, mellom hovedkortet og AC-kondensatorene.
    Lane(u8),
    /// PCIe, mellom AC-kondensatorene og GPU-en.
    Tx(u8),
    /// Skjermsignal før og etter AC-kondensatorene.
    Video(u8),
    VideoOut(u8),
    Spi,
    Xtal,
    I2c,
    FanPwm,
    FanTach,
    Led,
    Phase(u8),
    /// Stjernepunktet i motorviklingene.
    Star,
    HallSignal,
}

/// Fargegruppene i skjemaet og på kortet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    Input,
    Core,
    Memory,
    Aux,
    Data,
    Control,
    Ground,
}

impl Net {
    pub fn name(self) -> String {
        match self {
            Net::In(1) => "+12V_8PIN".into(),
            Net::In(2) => "+12V_6PIN".into(),
            Net::In(_) => "+12V_PCIE".into(),
            Net::Fused(n) => format!("+12V_F{n}"),
            Net::V12 => "+12V".into(),
            Net::Switch(n) => format!("SW{n}"),
            Net::Pwm(n) => format!("PWM{n}"),
            Net::Vcore => "VCORE".into(),
            Net::Vddq => "VDDQ".into(),
            Net::V3 => "+3V3".into(),
            Net::V18 => "+1V8".into(),
            Net::AuxSwitch => "SW_AUX".into(),
            Net::Gnd => "GND".into(),
            Net::Dq(n) => format!("DQ_M{n}"),
            Net::Lane(n) => format!("PEX_C{}", n - 1),
            Net::Tx(n) => format!("PEX_TX{}", n - 1),
            Net::Video(n) => format!("OUT{n}_GPU"),
            Net::VideoOut(n) => format!("OUT{n}"),
            Net::Spi => "SPI".into(),
            Net::Xtal => "XTAL".into(),
            Net::I2c => "I2C".into(),
            Net::FanPwm => "FAN_PWM".into(),
            Net::FanTach => "FAN_TACH".into(),
            Net::Led => "LED".into(),
            Net::Phase(1) => "PH_U".into(),
            Net::Phase(2) => "PH_V".into(),
            Net::Phase(_) => "PH_W".into(),
            Net::Star => "STAR".into(),
            Net::HallSignal => "HALL".into(),
        }
    }

    pub fn family(self) -> Family {
        match self {
            Net::In(_) | Net::Fused(_) | Net::V12 => Family::Input,
            Net::Vcore => Family::Core,
            Net::Switch(n) if n <= 8 => Family::Core,
            Net::Vddq | Net::Switch(_) => Family::Memory,
            Net::V3 | Net::V18 | Net::AuxSwitch => Family::Aux,
            Net::Dq(_) | Net::Lane(_) | Net::Tx(_) | Net::Video(_) | Net::VideoOut(_) => Family::Data,
            Net::Phase(_) | Net::Star => Family::Core,
            Net::Gnd => Family::Ground,
            _ => Family::Control,
        }
    }
}

/// Én komponent. Målene er i kortets millimeter; `z` er toppen over (eller
/// under, med `back`) kortets overflate.
#[derive(Clone, Debug)]
pub struct Comp {
    pub id: String,
    pub kind: Kind,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub z: f64,
    pub back: bool,
    /// Typisk verdi, tom når det ikke gir mening.
    pub value: &'static str,
    pub nets: Vec<Net>,
    pub role: Option<Role>,
    /// Sitter i viftemotoren, ikke på hovedkortet.
    pub motor: bool,
}

impl Comp {
    /// Boksen rundt delen: (minste hjørne, største hjørne).
    pub fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        let (z0, z1) = if self.motor {
            super::motor::depth(self)
        } else if self.back {
            (-l::PCB_T - self.z, -l::PCB_T)
        } else {
            (0.0, self.z)
        };
        ([(self.x - self.w / 2.0) as f32, (self.y - self.h / 2.0) as f32, z0 as f32], [(self.x + self.w / 2.0) as f32, (self.y + self.h / 2.0) as f32, z1 as f32])
    }
}

/// Gruppen i 3D-modellen (`lys3d::model::GROUPS`) for en del.
pub fn group(c: &Comp) -> &'static str {
    match c.kind {
        Kind::Mlcc | Kind::Header if c.motor => "m-pcb",
        Kind::Gpu => "gpu",
        Kind::Memory => "memory",
        Kind::Coil => "chokes",
        Kind::PowerStage => "stages",
        Kind::PolyCap => "caps",
        Kind::Mlcc if c.back => "backcaps",
        Kind::Mlcc | Kind::Resistor => "smd",
        Kind::Shunt | Kind::Fuse => "inline",
        Kind::Controller | Kind::Flash | Kind::Crystal | Kind::Regulator | Kind::Monitor | Kind::LedDriver | Kind::UsbPd => "ics",
        Kind::PowerPlug => "power",
        Kind::EdgePlug => "pcie",
        Kind::VideoPort => "ports",
        Kind::Header => "headers",
        Kind::TestPad => "pcb",
        Kind::MotorDriver | Kind::Hall => "m-pcb",
        Kind::Winding => "m-coils",
        Kind::Magnet => "m-magnet",
        Kind::Bearing => "m-base",
        Kind::Rotor => "m-rotor",
    }
}

/// Referansen til skjermutgang `i` (indeks i [`l::PORTS`]).
pub fn port_ref(i: usize) -> String {
    format!("J{}", 11 + i)
}

/// Referansen til hver liten komponent, i samme rekkefølge som
/// [`l::small_parts`] og deretter [`l::back_caps`].
pub fn small_refs() -> Vec<String> {
    let (mut c, mut r) = (100, 0);
    l::small_parts()
        .iter()
        .chain(l::back_caps().iter())
        .map(|s| {
            if s.res {
                r += 1;
                format!("R{r}")
            } else {
                c += 1;
                format!("C{c}")
            }
        })
        .collect()
}

fn build() -> Vec<Comp> {
    use Kind::*;
    let mut v: Vec<Comp> = Vec::with_capacity(640);
    let mut add = |id: String, kind: Kind, r: [f64; 5], value: &'static str, nets: Vec<Net>| {
        v.push(Comp { id, kind, x: r[0], y: r[1], w: r[2], h: r[3], z: r[4], back: false, value, nets, role: None, motor: false });
    };
    let mut gpu = vec![Net::Vcore, Net::Vddq, Net::V18, Net::Gnd, Net::Spi, Net::Xtal, Net::I2c, Net::FanPwm, Net::FanTach];
    gpu.extend((1..=8).map(Net::Dq));
    gpu.extend((1..=16).map(Net::Tx));
    gpu.extend((1..=5).map(Net::Video));
    add("U1".into(), Gpu, [l::GPU.cx, l::GPU.cy, l::GPU.sub, l::GPU.sub, 2.4], "TU104", gpu);
    for m in l::memory() {
        add(format!("M{}", m.n), Memory, [m.x, m.y, m.w, m.h, 1.4], "GDDR6 8 Gb", vec![Net::Dq(m.n as u8), Net::Vddq, Net::V18, Net::Gnd]);
    }
    for (i, (x, y, name)) in l::chokes().into_iter().enumerate() {
        let n = i as u8 + 1;
        add(name, Coil, [x, y, 11.6, 10.0, 6.0], "220 nH", vec![Net::Switch(n), if i < 8 { Net::Vcore } else { Net::Vddq }]);
    }
    for (i, (x, y)) in l::powerstages().into_iter().enumerate() {
        let n = i as u8 + 1;
        add(format!("Q{n}"), PowerStage, [x, y, 5.7, 6.0, 1.0], "50 A", vec![Net::V12, Net::Switch(n), Net::Pwm(n), Net::Gnd]);
    }
    for (i, (x, y, r, h)) in l::caps().into_iter().enumerate() {
        let (value, net) = match i {
            0..=7 => ("470 µF · 2 V", Net::Vcore),
            8 | 9 => ("330 µF · 2 V", Net::Vddq),
            _ => ("270 µF · 16 V", Net::V12),
        };
        add(format!("C{}", i + 1), PolyCap, [x, y, r * 2.0 + 0.2, r * 2.0 + 0.2, h + 0.1], value, vec![net, Net::Gnd]);
    }
    for p in &l::INLINE {
        let n = p.reference.as_bytes()[p.reference.len() - 1] - b'0';
        if p.fuse {
            add(p.reference.into(), Fuse, [p.x, p.y, p.w, p.h, 1.5], "15 A", vec![Net::In(n), Net::Fused(n)]);
        } else {
            add(p.reference.into(), Shunt, [p.x, p.y, p.w, p.h, 0.9], "5 mΩ", vec![Net::Fused(n), Net::V12]);
        }
    }
    for ic in &l::ICS {
        let (kind, value, mut nets) = match ic.reference {
            "U3" => (Controller, "8-PH", (1..=8).map(Net::Pwm).chain([Net::Vcore, Net::I2c]).collect::<Vec<_>>()),
            "U5" => (Controller, "2-PH", vec![Net::Pwm(9), Net::Pwm(10), Net::Vddq, Net::I2c]),
            "U12" => (Flash, "8 Mb", vec![Net::Spi, Net::V18]),
            "U7" => (LedDriver, "RGB", vec![Net::I2c, Net::Led, Net::V3]),
            "U9" => (Regulator, "+3V3 · +1V8", vec![Net::V12, Net::AuxSwitch, Net::V3, Net::V18]),
            "U10" => (Monitor, "3-CH", vec![Net::Fused(1), Net::Fused(2), Net::Fused(3), Net::V12, Net::I2c, Net::V3]),
            _ => (UsbPd, "USB-C", vec![Net::VideoOut(1), Net::I2c, Net::V3]),
        };
        nets.push(Net::Gnd);
        add(ic.reference.into(), kind, [ic.x, ic.y, ic.w, ic.h, 0.95], value, nets);
    }
    let (x, y, s) = l::AUX_COIL;
    add("L11".into(), Coil, [x, y, s, s, 2.4], "2 µH", vec![Net::AuxSwitch, Net::V3]);
    let (x, y, w, h) = l::CRYSTAL;
    add("Y1".into(), Crystal, [x, y, w, h, 0.8], "27 MHz", vec![Net::Xtal]);
    for (i, p) in l::POWER.iter().enumerate() {
        add(p.reference.into(), PowerPlug, [(p.x0 + p.x1) / 2.0, (p.y0 + p.y1) / 2.0, p.x1 - p.x0, p.y1 - p.y0, p.z1 + 1.8], if i == 0 { "8-pin · 12 V" } else { "6-pin · 12 V" }, vec![Net::In(i as u8 + 1), Net::Gnd]);
    }
    let (a, b) = (l::FINGERS.tab_a.0, l::FINGERS.tab_b.1);
    let mut edge = vec![Net::In(3), Net::Gnd];
    edge.extend((1..=16).map(Net::Lane));
    add("J1".into(), EdgePlug, [(a + b) / 2.0, (l::FINGERS.y0 - 0.6) / 2.0, b - a, -l::FINGERS.y0 - 0.6, 0.1], "PCIe 3.0 x16", edge);
    for (i, p) in l::PORTS.iter().enumerate() {
        let name = match p.label {
            "DP" => "DisplayPort",
            other => other,
        };
        add(port_ref(i), VideoPort, [5.5, (p.y0 + p.y1) / 2.0, 17.0, p.y1 - p.y0, p.z1], name, vec![Net::VideoOut(i as u8 + 1), Net::Gnd]);
    }
    add("J5".into(), Header, [l::HEADERS[0].x, l::HEADERS[0].y, l::HEADERS[0].w, l::HEADERS[0].h, 3.5], "4-pin PWM", vec![Net::V12, Net::FanPwm, Net::FanTach, Net::Gnd]);
    add("J6".into(), Header, [l::HEADERS[1].x, l::HEADERS[1].y, l::HEADERS[1].w, l::HEADERS[1].h, 3.5], "RGB", vec![Net::V12, Net::Led, Net::Gnd]);
    for (i, (x, y, net)) in l::TEST_PADS.into_iter().enumerate() {
        let net = match net {
            "VCORE" => Net::Vcore,
            "VDDQ" => Net::Vddq,
            "+3V3" => Net::V3,
            "GND" => Net::Gnd,
            _ => Net::V12,
        };
        add(format!("TP{}", i + 1), TestPad, [x, y, 2.2, 2.2, 0.06], "", vec![net]);
    }
    let front = l::small_parts();
    let count = front.len();
    for (i, (s, id)) in front.into_iter().chain(l::back_caps()).zip(small_refs()).enumerate() {
        let (value, nets) = small_value(&s);
        v.push(Comp { id, kind: if s.res { Resistor } else { Mlcc }, x: s.x, y: s.y, w: s.w + 0.1, h: s.h + 0.1, z: s.t, back: i >= count, value, nets, role: Some(s.role), motor: false });
    }
    v.extend(super::motor::comps());
    v
}

/// Typisk verdi og nettene for en liten komponent, ut fra oppgaven.
fn small_value(s: &l::Smd) -> (&'static str, Vec<Net>) {
    if s.res {
        return match s.role {
            Role::PhaseGate(n) => ("2 Ω", vec![Net::Switch(n), Net::Gnd]),
            Role::Support(i) => ("10 kΩ", vec![support_net(i), Net::Gnd]),
            _ => ("100 Ω", vec![Net::V18, Net::Gnd]),
        };
    }
    match s.role {
        Role::Gpu => (if s.w.max(s.h) > 1.2 { "22 µF" } else { "1 µF" }, vec![Net::Vcore, Net::Gnd]),
        Role::Memory(_) => (if s.w.max(s.h) > 1.2 { "10 µF" } else { "1 µF" }, vec![Net::Vddq, Net::Gnd]),
        Role::PhaseIn(_) => ("10 µF · 25 V", vec![Net::V12, Net::Gnd]),
        Role::PhaseOut(n) => ("22 µF", vec![if n <= 8 { Net::Vcore } else { Net::Vddq }, Net::Gnd]),
        Role::PhaseGate(n) => ("100 nF", vec![Net::Switch(n), Net::Gnd]),
        Role::Lane(n) => ("220 nF", vec![Net::Lane(n), Net::Tx(n)]),
        Role::Video(n) => ("100 nF", vec![Net::Video(n), Net::VideoOut(n)]),
        Role::Support(i) => ("100 nF", vec![support_net(i), Net::Gnd]),
        Role::Crystal => ("12 pF", vec![Net::Xtal, Net::Gnd]),
        Role::Bulk => ("10 µF · 25 V", vec![Net::V12, Net::Gnd]),
    }
}

/// Forsyningen kretsen med indeks `i` i [`l::ICS`] filtreres på.
fn support_net(i: u8) -> Net {
    match l::ICS[i as usize].reference {
        "U3" | "U5" | "U9" => Net::V12,
        "U12" => Net::V18,
        _ => Net::V3,
    }
}

/// Alle komponentene, bygget én gang.
pub fn all() -> &'static [Comp] {
    static ALL: OnceLock<Vec<Comp>> = OnceLock::new();
    ALL.get_or_init(build)
}

pub fn index(id: &str) -> Option<usize> {
    static BY_ID: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    BY_ID.get_or_init(|| all().iter().enumerate().map(|(i, c)| (c.id.as_str(), i)).collect()).get(id).copied()
}

pub fn get(id: &str) -> Option<&'static Comp> {
    index(id).map(|i| &all()[i])
}

/// Komponentene på et nett.
pub fn on_net(net: Net) -> impl Iterator<Item = usize> {
    all().iter().enumerate().filter(move |(_, c)| c.nets.contains(&net)).map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn hver_komponent_har_egen_referanse_og_gyldig_gruppe() {
        let mut seen = HashSet::new();
        for c in all() {
            assert!(seen.insert(c.id.as_str()), "{} finnes to ganger", c.id);
            assert_eq!(get(&c.id).unwrap().id, c.id);
            assert!(!c.nets.is_empty() || matches!(c.kind, Kind::Magnet | Kind::Bearing | Kind::Rotor), "{}", c.id);
            assert!(crate::lys3d::model::GROUPS.iter().any(|g| g.0 == group(c)), "{}", c.id);
            let (min, max) = c.bounds();
            assert!((0..3).all(|k| min[k] < max[k]), "{}", c.id);
        }
        for kind in Kind::ALL {
            assert!(all().iter().any(|c| c.kind == kind), "{kind:?} mangler");
        }
    }

    #[test]
    fn store_deler_overlapper_ikke() {
        let big: Vec<_> = all().iter().filter(|c| !c.back && !c.motor && !matches!(c.kind, Kind::EdgePlug)).collect();
        for (i, a) in big.iter().enumerate() {
            for b in &big[i + 1..] {
                let hit = (a.x - b.x).abs() < (a.w + b.w) / 2.0 - 0.05 && (a.y - b.y).abs() < (a.h + b.h) / 2.0 - 0.05;
                assert!(!hit, "{} ({}, {}) og {} ({}, {})", a.id, a.x, a.y, b.id, b.x, b.y);
            }
        }
    }

    #[test]
    fn hvert_nett_binder_minst_to_deler() {
        let nets: HashSet<Net> = all().iter().flat_map(|c| c.nets.iter().copied()).collect();
        for net in nets {
            assert!(on_net(net).count() >= 2, "{}", net.name());
        }
    }

    #[test]
    fn hver_fase_har_alle_leddene() {
        for n in 1..=10u8 {
            for role in [Role::PhaseIn(n), Role::PhaseOut(n), Role::PhaseGate(n)] {
                assert!(all().iter().any(|c| c.role == Some(role)), "{role:?}");
            }
            assert!(get(&format!("Q{n}")).unwrap().nets.contains(&Net::Switch(n)));
            assert!(get(&format!("L{n}")).unwrap().nets.contains(&Net::Switch(n)));
        }
        for lane in 1..=16 {
            assert_eq!(all().iter().filter(|c| c.role == Some(Role::Lane(lane))).count(), 2);
        }
    }
}
