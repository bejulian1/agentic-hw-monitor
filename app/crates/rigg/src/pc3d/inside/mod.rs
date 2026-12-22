//! Innsiden av komponentene: strømforsyningen, hovedkortet, prosessoren,
//! minnet, skjermkortet, kjølingen og diskene, delt opp i smådeler som kan
//! velges hver for seg.
//!
//! En komponent beskrives én gang, som en plantegning ([`plan`]): hvilke deler
//! den har, hvor de står, og hva som løftes av. [`shape`] bygger den i 3D og
//! [`paint`] tegner den i 2D, så de to visningene alltid har de samme delene.
//!
//! Målene i planen er millimeter med y nedover, og z opp fra kretskortet.
//! Innmaten er en skjematisk modell: den leses ikke av maskinen.
//!
//! Innsiden bygges først når den åpnes, og slippes når den lukkes.

pub mod paint;
pub mod shape;

use super::layout::{self, FAN_T, HDD, Layer, PSU, RAD_T, Rect, SSD};
use super::model::{self, M};
use super::{Comp, Config, Labels, Sub, Target};
use glam::{Mat4, Vec3};

/// Hvordan en smådel ser ut.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    Pcb(M),
    // Strømforsyningen
    Tray,
    Cover,
    Inlet,
    CommonMode,
    Film,
    YCap,
    Toroid,
    /// Elektrolyttkondensator med merket som står på siden.
    Can(&'static str),
    Sink,
    Chip(&'static str),
    Poly(M),
    Trafo(&'static str),
    DcDc,
    Modular,
    Wires,
    /// Vifte: størrelsen, og farten i forhold til de andre (0 står).
    Fan(f64, f64),
    /// Bare bladene (vifta i et skjermkort), med snuretningen.
    Rotor(f64),
    // Hovedkort, prosessor og minne
    Choke,
    Smd,
    /// Brikke på et eget underlag.
    Bga,
    Die,
    Cache,
    Tim,
    Ihs,
    Gold,
    Spreader,
    Light,
    // Diskene
    Platters,
    Hub,
    Arm,
    Head,
    Coil,
    Casting,
    Lid,
    Conn,
    Shell(bool),
    Shield,
    // Skjermkortet
    Shroud,
    Back,
    Ports,
    Plug,
    Fins,
    HeatPipes,
    // Kjølingen
    ColdPlate,
    MicroFins,
    House,
    Impeller,
    Stator,
    PumpTop,
    PumpPorts,
    Bracket,
    RadFins,
    RadTubes,
    RadTank,
    RadPorts,
    AirBase,
    AirPipes,
    AirFins,
    /// Delen er allerede tegnet på hovedkortet i den store modellen.
    Board(Comp),
}

/// En smådel: planen (y nedover), høyden, og løftet den følger.
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub sub: Sub,
    pub look: Look,
    pub r: Rect,
    pub z: (f64, f64),
    pub lift: u8,
}

/// Det som flytter seg samlet når komponenten åpnes. Nummer 0 er resten, som
/// står stille.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lift {
    /// Forskyvningen ved 100 % (x mot høyre, y bakover, z opp).
    pub to: [f64; 3],
    /// Forskyvningen på plantegningen.
    pub flat: (f64, f64),
    pub span: (f64, f64),
    /// Dekker noe, og løses opp når du ser på en del under.
    pub lid: bool,
}

impl Lift {
    pub fn matrix(&self, e: f64) -> Mat4 {
        let k = self.progress(e);
        Mat4::from_translation(Vec3::from(self.to.map(|v| (v * k) as f32)))
    }
    fn progress(&self, e: f64) -> f64 {
        layout::ease((e - self.span.0) / (self.span.1 - self.span.0))
    }
    pub fn shift(&self, r: &Rect, e: f64) -> Rect {
        let k = self.progress(e);
        Rect::new(r.x + self.flat.0 * k, r.y + self.flat.1 * k, r.w, r.h)
    }
}

#[derive(Clone, Debug)]
pub struct Inside {
    pub target: Target,
    /// Målene på plantegningen.
    pub w: f64,
    pub h: f64,
    pub parts: Vec<Part>,
    pub lifts: Vec<Lift>,
    /// Kameravinkelen den åpnes i (grader).
    pub view: (f32, f32),
}

impl Inside {
    fn new(target: Target, w: f64, h: f64, view: (f32, f32)) -> Inside {
        Inside { target, w, h, parts: Vec::new(), lifts: vec![Lift { to: [0.0; 3], flat: (0.0, 0.0), span: (0.0, 1.0), lid: false }], view }
    }

    fn lift(&mut self, to: [f64; 3], flat: (f64, f64), lid: bool) -> u8 {
        // Det som ligger øverst, går først.
        self.lifts.push(Lift { to, flat, span: if lid { (0.0, 0.85) } else { (0.12, 1.0) }, lid });
        self.lifts.len() as u8 - 1
    }

    fn add(&mut self, lift: u8, sub: Sub, look: Look, r: [f64; 4], z: (f64, f64)) {
        self.parts.push(Part { sub, look, r: Rect::new(r[0], r[1], r[2], r[3]), z, lift });
    }

    /// Smådelene som finnes, hver nevnt én gang, i planens rekkefølge.
    pub fn subs(&self) -> Vec<Sub> {
        let mut v: Vec<Sub> = Vec::new();
        for p in &self.parts {
            if !v.contains(&p.sub) {
                v.push(p.sub);
            }
        }
        v
    }
}

/// Laget komponenten følger i den store modellen, og hvor den står der:
/// fra komponentens egne mål (x til høyre, y opp på planen, z ut fra
/// kretskortet, origo midt i) til kabinettets.
pub fn home(t: Target, cfg: &Config) -> (Layer, Mat4) {
    let c = layout::case(cfg.form);
    let bd = &c.board;
    let at = |p: [f64; 3], x: Vec3, y: Vec3| Mat4::from_cols(x.extend(0.0), y.extend(0.0), x.cross(y).extend(0.0), Vec3::from(p.map(|v| v as f32)).extend(1.0));
    let (x, y, z) = (Vec3::X, Vec3::Y, Vec3::Z);
    let u = t.unit as usize;
    match t.comp {
        Comp::Psu => (Layer::Psu, at({ let mut p = layout::psu_center(&c); p[1] -= PSU[1] / 2.0 - 8.0; p }, x, -z)),
        Comp::Cpu => { let s = bd.socket; (Layer::Cpu, at(c.at(s.cx(), s.cy(), 3.6), x, y)) }
        Comp::Ram => {
            let slots = model::ram_slots(cfg);
            let r = bd.dimm[slots[u.min(slots.len() - 1)]];
            (Layer::Ram(t.unit), at(c.at(r.cx(), r.cy(), 3.2 + RAM_H / 2.0), y, z))
        }
        Comp::Gpu => (Layer::Gpu, at(layout::gpu_center(&c, cfg), x, z)),
        Comp::Nvme => { let r = bd.m2[u.min(bd.m2.len() - 1)]; (Layer::Nvme, at(c.at(r.x + 40.0, r.cy(), 0.0), x, y)) }
        Comp::Ssd => (Layer::Ssd(t.unit), at(layout::ssd_center(&c, u), x, y)),
        Comp::Hdd => (Layer::Hdd(t.unit), at(layout::hdd_center(&c, cfg.hdd.max(t.unit + 1), u), x, -z)),
        Comp::Pump | Comp::AirCooler => { let s = bd.socket; (Layer::Cooler, at(c.at(s.cx(), s.cy(), model::COOLER_Z), x, y)) }
        Comp::Radiator => (Layer::Rad, layout::rad_place(&c, cfg).m),
        _ => (Layer::Board, at(c.at(bd.w / 2.0, bd.h / 2.0, 0.0), x, y)),
    }
}

/// Høyden på en minnebrikke med lyslisten, fra kontaktene og ut.
const RAM_H: f64 = 41.0;

/// Plantegningen av en komponent som er åpnet.
pub fn plan(t: Target, cfg: &Config, labels: &Labels) -> Inside {
    let t = t.outer();
    match t.comp {
        Comp::Psu => psu(t),
        Comp::Cpu => cpu(t, &labels.cpu),
        Comp::Ram => ram(t),
        Comp::Gpu => gpu(t, cfg),
        Comp::Nvme => nvme(t),
        Comp::Ssd => ssd(t),
        Comp::Hdd => hdd(t),
        Comp::Pump => pump(t),
        Comp::Radiator => radiator(t, cfg),
        Comp::AirCooler => air(t),
        _ => board(t, cfg),
    }
}

/// Strømforsyningen: nettsiden til venstre, 12 V-siden og de avtagbare kablene
/// til høyre.
fn psu(t: Target) -> Inside {
    use Look::*;
    let mut k = Inside::new(t, 150.0, 150.0, (-18.0, 48.0));
    let fan = k.lift([92.0, 126.0, 34.0], (162.0, 80.0), true);
    let top = k.lift([-84.0, 153.0, 62.0], (162.0, -65.0), true);
    k.add(0, Sub::PsuCase, Tray, [0.0, 0.0, 150.0, 150.0], (-8.0, 78.0));
    k.add(0, Sub::PsuPcb, Pcb(M::PcbBrown), [3.0, 3.0, 144.0, 144.0], (-1.6, 0.0));
    k.add(0, Sub::PsuInlet, Inlet, [1.4, 98.0, 26.0, 42.0], (6.0, 46.0));
    k.add(0, Sub::PsuEmi, CommonMode, [9.0, 10.0, 25.0, 21.0], (0.0, 25.0));
    k.add(0, Sub::PsuEmi, CommonMode, [9.0, 37.0, 25.0, 21.0], (0.0, 25.0));
    k.add(0, Sub::PsuEmi, Film, [9.0, 64.0, 13.0, 27.0], (0.0, 21.0));
    k.add(0, Sub::PsuEmi, YCap, [26.0, 66.0, 5.0, 10.0], (0.0, 13.0));
    k.add(0, Sub::PsuEmi, YCap, [26.0, 80.0, 5.0, 10.0], (0.0, 13.0));
    k.add(0, Sub::PsuPfc, Toroid, [39.0, 6.0, 37.0, 37.0], (2.0, 21.0));
    k.add(0, Sub::PsuBulk, Can("can400"), [76.6, 8.0, 30.0, 30.0], (0.0, 48.0));
    k.add(0, Sub::PsuBulk, Can("can400"), [107.8, 8.0, 30.0, 30.0], (0.0, 48.0));
    k.add(0, Sub::PsuPrimSink, Sink, [38.0, 47.0, 72.0, 15.0], (0.0, 50.0));
    k.add(0, Sub::PsuPwm, Chip("pwm"), [116.0, 45.0, 9.0, 7.0], (0.0, 1.8));
    k.add(0, Sub::PsuPwm, Chip("pwm"), [40.0, 68.0, 7.0, 9.0], (0.0, 1.8));
    k.add(0, Sub::PsuTrafo, Trafo("pq32"), [54.0, 68.0, 38.0, 33.0], (0.0, 34.0));
    k.add(0, Sub::PsuStandby, Trafo("stby"), [33.0, 104.0, 20.0, 18.0], (0.0, 20.0));
    k.add(0, Sub::PsuSecSink, Sink, [98.0, 66.0, 13.0, 46.0], (0.0, 40.0));
    k.add(0, Sub::PsuDcDc, DcDc, [58.0, 107.0, 38.0, 6.0], (0.0, 30.0));
    for x in [57.0, 77.0] {
        k.add(0, Sub::PsuCoils, Toroid, [x, 118.0, 18.0, 18.0], (1.0, 10.0));
    }
    k.add(0, Sub::PsuCoils, Toroid, [115.0, 60.0, 19.0, 19.0], (1.0, 12.0));
    for i in 0..3 {
        for j in 0..2 {
            k.add(0, Sub::PsuCaps, Poly(if j == 0 { M::PolyRed } else { M::PolyPurple }), [116.0 + 10.0 * f64::from(j), 82.0 + 10.0 * f64::from(i), 8.4, 8.4], (0.0, 12.0));
        }
    }
    for x in [99.0, 112.0] {
        k.add(0, Sub::PsuCaps, Can("canlow"), [x, 116.0, 11.0, 11.0], (0.0, 24.0));
    }
    k.add(0, Sub::PsuWires, Wires, [99.0, 131.0, 38.0, 13.0], (0.0, 30.0));
    k.add(0, Sub::PsuModular, Modular, [139.0, 8.0, 10.0, 132.0], (2.0, 62.0));
    k.add(fan, Sub::PsuFan, Fan(120.0, 0.45), [15.0, 15.0, 120.0, 120.0], (50.0, 50.0 + FAN_T));
    k.add(top, Sub::PsuCover, Cover, [0.0, 0.0, 150.0, 150.0], (-8.0, 78.2));
    k
}

/// Hovedkortet: delene fra den store modellen, med kjølerne som løft, og det
/// som ligger under dem.
fn board(t: Target, cfg: &Config) -> Inside {
    use Look::{Bga, Board, Chip};
    let bd = layout::board(cfg.form);
    let mut k = Inside::new(t, bd.w, bd.h, (12.0, 50.0));
    let a = |r: &Rect| [r.x, r.y, r.w, r.h];
    let around = |(x, y, r): (f64, f64, f64)| [x - r, y - r, 2.0 * r, 2.0 * r];
    k.add(0, Sub::BrdPcb, Board(Comp::Board), [0.0, 0.0, bd.w, bd.h], (-1.6, 0.0));
    for (i, r) in bd.vrm.iter().enumerate() {
        let l = if i == 0 { k.lift([-18.0, 0.0, 58.0], (-r.x - r.w - 12.0, 0.0), true) } else { k.lift([0.0, 14.0, 58.0], (0.0, -r.y - r.h - 10.0), true) };
        k.add(l, Sub::VrmSink, Board(Comp::Vrm), a(r), (1.2, 27.0));
        // Effekttrinnene i en rad under kjøleren.
        let (long, tall) = (r.w.max(r.h), r.h > r.w);
        let n = (long / 13.0) as usize;
        for j in 0..n {
            let c = 3.0 + (long - 6.0) * (j as f64 + 0.5) / n as f64;
            let (x, y) = if tall { (r.cx(), r.y + c) } else { (r.x + c, r.cy()) };
            k.add(0, Sub::VrmFets, Chip("fet"), [x - 2.6, y - 2.6, 5.2, 5.2], (0.0, 1.0));
        }
    }
    for r in &bd.chokes {
        k.add(0, Sub::VrmChokes, Board(Comp::Power), a(r), (0.0, 7.2));
    }
    for c in &bd.caps {
        k.add(0, Sub::VrmCaps, Board(Comp::Power), around(*c), (0.0, 8.6));
    }
    for (sub, r) in model::small_chips(cfg.form) {
        k.add(0, sub, Board(Comp::Case), a(&r), (0.0, 1.2));
    }
    k.add(0, Sub::BrdSocket, Board(Comp::Socket), a(&bd.socket), (0.0, 5.4));
    let s = bd.socket;
    let l = k.lift([0.0, 0.0, 34.0], (0.0, 0.0), true);
    k.add(l, Sub::BrdCpu, Board(Comp::Cpu), [s.cx() - 19.5, s.cy() - 22.5, 39.0, 45.0], (3.6, 8.1));
    for r in &bd.dimm {
        k.add(0, Sub::BrdDimm, Board(Comp::DimmSlots), a(r), (0.0, 9.6));
    }
    for (i, slot) in model::ram_slots(cfg).into_iter().enumerate() {
        let r = bd.dimm[slot];
        let l = k.lift([12.0 * i as f64, 0.0, 52.0 + 9.0 * i as f64], (bd.w - r.x + 12.0 + 10.0 * i as f64, 0.0), true);
        k.add(l, Sub::BrdRam, Board(Comp::Ram), [r.cx() - 3.6, r.cy() - 66.5, 7.2, 133.0], (3.2, 44.2));
    }
    let r = bd.chipset;
    k.add(0, Sub::PchDie, Bga, [r.cx() - 12.0, r.cy() - 12.0, 24.0, 24.0], (0.0, 1.5));
    // På små kort står brikkesettet ut for minnet; da legges kjøleren utenfor.
    let past = if bd.dimm.iter().any(|d| d.y + d.h > r.y) { 10.0 * f64::from(cfg.ram) + 8.0 } else { 0.0 };
    let l = k.lift([20.0, -6.0, 34.0], (bd.w - r.x + 12.0 + past, 0.0), true);
    k.add(l, Sub::PchSink, Board(Comp::Chipset), a(&r), (1.6, 10.8));
    for (i, r) in bd.x16.iter().chain(&bd.x1).enumerate() {
        k.add(0, if i == 0 { Sub::BrdX16 } else { Sub::BrdPcie }, Board(Comp::Pcie), a(r), (0.0, 10.9));
    }
    for (i, r) in bd.m2.iter().enumerate() {
        k.add(0, Sub::BrdM2, Board(Comp::M2), [r.x - 3.0, r.y, 7.0, r.h], (0.0, 4.2));
        if i < cfg.nvme as usize {
            let l = k.lift([0.0, 0.0, 14.0], (0.0, 0.0), false);
            k.add(l, Sub::BrdNvme, Board(Comp::Nvme), [r.x, r.y + 0.5, 80.0, 22.0], (2.2, 4.4));
        }
        let right = r.cx() > bd.w / 2.0 + 30.0;
        let l = k.lift([0.0, -8.0, 46.0], (if right { bd.w - r.x + 12.0 } else { -r.x - r.w - 6.0 }, 0.0), true);
        k.add(l, Sub::M2Shield, Board(Comp::M2), [r.x + 3.6, r.y + 0.3, r.w - 7.0, 22.4], (5.0, 10.4));
    }
    for (sub, comp, list, z) in [
        (Sub::BrdAtx24, Comp::Atx24, vec![bd.atx24], 13.0),
        (Sub::BrdEps, Comp::Eps, bd.eps.clone(), 13.0),
        (Sub::BrdSata, Comp::Sata, bd.sata.clone(), 8.8),
        (Sub::BrdBattery, Comp::Battery, vec![Rect::new(bd.battery.0 - 10.5, bd.battery.1 - 10.5, 21.0, 21.0)], 5.2),
        (Sub::BrdBios, Comp::Bios, vec![bd.bios], 2.2),
        (Sub::AudioChip, Comp::Audio, vec![Rect::new(bd.audio.x + 4.0, bd.audio.y + 4.0, 12.0, 12.0)], 2.7),
        (Sub::AudioCaps, Comp::Audio, bd.audio_caps.iter().map(|c| around(*c)).map(|r| Rect::new(r[0], r[1], r[2], r[3])).collect(), 10.0),
        (Sub::BrdHeaders, Comp::Headers, bd.headers.clone(), 8.0),
        (Sub::BrdIo, Comp::Io, vec![bd.io], 33.6),
    ] {
        for r in list {
            k.add(0, sub, Board(comp), a(&r), (0.0, z));
        }
    }
    k
}

/// Hva navnet på prosessoren sier om brikkene inni.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chiplets {
    /// Kjernebrikker ved siden av en I/O-brikke; 0 når alt er på én brikke.
    pub ccd: u8,
    pub cache: bool,
}

/// Ryzen for stasjonære maskiner er delt opp i brikker, bortsett fra dem som
/// bygger på mobilbrikkene (G-modellene, 8000-serien, 5500 og 5700 uten X). Alt annet
/// tegnes som én brikke.
pub fn chiplets(cpu: &str) -> Chiplets {
    let one = Chiplets { ccd: 0, cache: false };
    let up = cpu.to_uppercase();
    if !up.contains("RYZEN") || up.contains("THREADRIPPER") {
        return one;
    }
    let Some((num, tail)) = up.split_whitespace().find_map(|w| {
        let end = w.find(|c: char| !c.is_ascii_digit()).unwrap_or(w.len());
        (end == 4).then(|| (w[..4].parse::<u32>().unwrap_or(0), w[4..].to_string()))
    }) else {
        return one;
    };
    let mobile = tail.is_empty() && matches!(num, 5500 | 5700);
    let desktop = matches!(tail.as_str(), "" | "X" | "XT" | "F" | "X3D" | "X3D2") && matches!(num / 1000, 3 | 5 | 7 | 9);
    if mobile || !desktop {
        return one;
    }
    Chiplets { ccd: if num % 1000 >= 900 { 2 } else { 1 }, cache: tail.starts_with("X3D") }
}

fn cpu(t: Target, name: &str) -> Inside {
    use Look::{Cache, Die, Ihs, Pcb, Smd, Tim};
    let mut k = Inside::new(t, 39.0, 45.0, (20.0, 42.0));
    let tim = k.lift([0.0, 9.0, 14.0], (0.0, 0.0), true);
    let ihs = k.lift([0.0, 23.0, 30.0], (-46.0, 0.0), true);
    k.add(0, Sub::CpuSubstrate, Pcb(M::Substrate), [0.0, 0.0, 39.0, 45.0], (0.0, 1.4));
    let c = chiplets(name);
    let mut hot: Vec<[f64; 4]> = Vec::new();
    if c.ccd == 0 {
        hot.push([13.5, 12.0, 12.0, 21.0]);
        k.add(0, Sub::CpuDie, Die, hot[0], (1.4, 2.2));
    } else {
        let iod = [10.5, 8.0, 18.0, 12.0];
        k.add(0, Sub::CpuIod, Die, iod, (1.4, 2.2));
        hot.push(iod);
        for i in 0..c.ccd {
            let r = [if i == 0 { 8.0 } else { 20.5 }, 25.0, 10.5, 9.0];
            k.add(0, Sub::CpuCcd, Die, r, (1.4, 2.2));
            hot.push(r);
        }
        if c.cache {
            let r = hot[1];
            let mini = k.lift([0.0, 3.0, 4.5], (0.0, 13.0), false);
            k.add(mini, Sub::CpuCache, Cache, [r[0] + 2.4, r[1] + 1.5, r[2] - 4.8, r[3] - 3.0], (2.2, 2.6));
        }
    }
    for r in &hot {
        k.add(tim, Sub::CpuTim, Tim, [r[0] + 0.5, r[1] + 0.5, r[2] - 1.0, r[3] - 1.0], (2.25, 2.45));
    }
    // Kondensatorene står i rader rundt brikkene.
    for r in [[6.0, 3.0, 27.0, 3.0], [6.0, 39.0, 27.0, 3.0], [3.0, 10.0, 3.0, 25.0], [33.0, 10.0, 3.0, 25.0]] {
        k.add(0, Sub::CpuMlcc, Smd, r, (1.4, 2.0));
    }
    k.add(ihs, Sub::CpuIhs, Ihs, [2.1, 2.5, 34.8, 40.0], (1.4, 4.45));
    k
}

fn ram(t: Target) -> Inside {
    use Look::{Chip, Gold, Light, Pcb, Smd, Spreader};
    let mut k = Inside::new(t, 133.0, RAM_H, (14.0, 44.0));
    let front = k.lift([0.0, 30.0, 34.0], (0.0, -50.0), true);
    let back = k.lift([0.0, -38.0, -8.0], (0.0, 50.0), true);
    let light = k.lift([0.0, 14.0, 6.0], (0.0, -8.0), false);
    k.add(back, Sub::RamSink, Spreader, [0.6, 5.0, 131.8, 31.0], (-3.2, -2.0));
    k.add(0, Sub::RamPcb, Pcb(M::Pcb), [0.0, 10.0, 133.0, 31.0], (-0.65, 0.65));
    k.add(0, Sub::RamPins, Gold, [3.0, 36.8, 127.0, 3.8], (-0.75, 0.75));
    for i in 0..8 {
        let x = 5.0 + 15.0 * f64::from(i) + if i >= 4 { 7.0 } else { 0.0 };
        k.add(0, Sub::RamDram, Chip("dram"), [x, 13.5, 11.0, 14.0], (0.65, 1.8));
        k.add(0, Sub::RamDram, Chip("dram"), [x, 13.5, 11.0, 14.0], (-1.8, -0.65));
    }
    k.add(0, Sub::RamSpd, Chip("spd"), [64.0, 13.6, 4.6, 3.6], (0.65, 1.4));
    for r in [[5.0, 30.0, 58.0, 4.4], [71.0, 30.0, 58.0, 4.4], [63.4, 19.0, 6.0, 8.0]] {
        k.add(0, Sub::RamSmd, Smd, r, (0.65, 1.1));
    }
    k.add(light, Sub::RamLight, Light, [5.0, 0.6, 123.0, 8.4], (-2.1, 2.1));
    k.add(front, Sub::RamSink, Spreader, [0.6, 5.0, 131.8, 31.0], (2.0, 3.4));
    k
}

fn gpu(t: Target, cfg: &Config) -> Inside {
    use Look::*;
    let [l, h, _] = layout::gpu_size(cfg.gpu_fans.max(2));
    let mut k = Inside::new(t, l, h, (14.0, 44.0));
    let back = k.lift([0.0, -104.0, -8.0], (0.0, 142.0), true);
    let cooler = k.lift([0.0, 62.0, 46.0], (0.0, -138.0), true);
    let shroud = k.lift([0.0, 118.0, 100.0], (0.0, -276.0), true);
    let fans = k.lift([0.0, 170.0, 146.0], (0.0, -414.0), true);
    k.add(back, Sub::GpuBack, Back, [2.0, 2.0, l - 2.0, h - 4.0], (-25.0, -23.0));
    k.add(0, Sub::GpuPcb, Pcb(M::Pcb), [3.0, 8.0, l - 29.0, h - 11.0], (-19.8, -18.2));
    let z0 = -18.2;
    let sx = layout::board(cfg.form).x16[0].x + 7.0;
    k.add(0, Sub::GpuEdge, Gold, [sx, h - 3.6, 85.0, 10.0], (-19.9, -18.1));
    k.add(0, Sub::GpuPorts, Ports, [-2.4, 6.0, 15.0, h - 4.0], (-25.0, 22.0));
    let px = l / 2.0 + model::gpu_plug_x(cfg);
    k.add(0, Sub::GpuPower, Plug, [px - 19.0, 4.0, 38.0, 13.0], (z0, z0 + 9.0));
    // Brikken midt på, minnet rundt.
    let (dx, dy) = (l * 0.40, h * 0.52);
    k.add(0, Sub::GpuDie, Bga, [dx - 21.0, dy - 21.0, 42.0, 42.0], (z0, z0 + 2.4));
    let mut mem = |x: f64, y: f64| k.add(0, Sub::GpuMem, Chip("gddr"), [x, y, 12.5, 14.5], (z0, z0 + 1.2));
    for i in 0..3 {
        let y = dy - 26.0 + 18.5 * f64::from(i);
        mem(dx - 40.0, y);
        mem(dx + 27.5, y);
    }
    for i in 0..2 {
        mem(dx - 16.0 + 19.0 * f64::from(i), dy - 42.0);
    }
    // Strømfasene: transistor, spole og kondensator i rad, på hver side.
    for (x, n, dir) in [(dx + 48.0, 6, 1.0), (dx - 47.0, 5, -1.0)] {
        for i in 0..n {
            let y = dy - 31.0 + 11.6 * f64::from(i);
            let at = |o: f64, w: f64| if dir > 0.0 { x + o } else { x - o - w };
            k.add(0, Sub::GpuCaps, Poly(M::CapTop), [at(0.0, 5.0), y + 1.8, 5.0, 5.0], (z0, z0 + 6.0));
            k.add(0, Sub::GpuCoils, Choke, [at(7.0, 9.4), y, 9.4, 9.4], (z0, z0 + 6.0));
            k.add(0, Sub::GpuFets, Chip("fet"), [at(18.6, 5.4), y + 2.0, 5.4, 5.4], (z0, z0 + 1.0));
        }
    }
    k.add(cooler, Sub::Pipes, HeatPipes, [dx - 24.0, dy - 24.0, l - dx + 12.0, 48.0], (-15.6, -5.0));
    // To pakker med lameller; rørene synes i mellomrommet.
    let mid = 8.0 + (l - 14.0) * 0.52;
    for (a, b) in [(8.0, mid - 5.0), (mid + 5.0, l - 6.0)] {
        k.add(cooler, Sub::Fins, Fins, [a, 5.0, b - a, h - 12.0], (-5.0, 12.0));
    }
    k.add(shroud, Sub::GpuShroud, Shroud, [2.0, 0.0, l - 2.0, h], (-9.0, 25.0));
    let n = f64::from(cfg.gpu_fans.max(2));
    let (r, step) = (if n > 2.5 { 45.0 } else { 47.5 }, (l - 10.0) / n);
    for i in 0..cfg.gpu_fans.max(2) {
        let x = 6.0 + step * (f64::from(i) + 0.5);
        k.add(fans, Sub::GpuFans, Rotor(if i % 2 == 0 { 1.0 } else { -1.0 }), [x - r, h / 2.0 - r, 2.0 * r, 2.0 * r], (12.0, 22.0));
    }
    k
}

fn nvme(t: Target) -> Inside {
    use Look::{Chip, Gold, Pcb, Shield, Smd};
    let mut k = Inside::new(t, 80.0, 22.0, (14.0, 44.0));
    let top = k.lift([0.0, 22.0, 20.0], (0.0, -30.0), true);
    k.add(0, Sub::FlashPcb, Pcb(M::Pcb), [0.0, 0.0, 80.0, 22.0], (2.2, 3.0));
    k.add(0, Sub::M2Edge, Gold, [-2.6, 1.4, 4.4, 19.2], (2.3, 2.9));
    k.add(0, Sub::FlashCtrl, Chip("ctrl"), [9.0, 4.5, 13.0, 13.0], (3.0, 4.2));
    k.add(0, Sub::CacheDram, Chip("cache"), [25.0, 6.0, 9.0, 10.0], (3.0, 4.0));
    for x in [38.0, 57.0] {
        k.add(0, Sub::Nand, Chip("nand"), [x, 3.0, 16.0, 16.0], (3.0, 4.2));
    }
    for r in [[3.0, 4.0, 4.4, 14.0], [24.6, 1.4, 11.0, 3.0], [24.6, 17.4, 11.0, 3.0]] {
        k.add(0, Sub::FlashCaps, Smd, r, (3.0, 3.6));
    }
    k.add(top, Sub::M2Shield, Shield, [3.6, -0.2, 73.4, 22.4], (5.0, 10.2));
    k
}

fn ssd(t: Target) -> Inside {
    use Look::*;
    let (w, h) = (SSD[0], SSD[1]);
    let mut k = Inside::new(t, w, h, (18.0, 46.0));
    let top = k.lift([-26.0, 70.0, 40.0], (-w - 10.0, 0.0), true);
    k.add(0, Sub::SsdBase, Shell(false), [0.0, 0.0, w, h], (-3.5, 3.0));
    k.add(0, Sub::FlashPcb, Pcb(M::Pcb), [4.0, 34.0, 62.0, 61.0], (-1.0, 0.2));
    for (x, y) in [(8.0, 38.0), (25.0, 38.0), (8.0, 60.0), (25.0, 60.0)] {
        k.add(0, Sub::Nand, Chip("nand"), [x, y, 14.0, 19.0], (0.2, 1.4));
    }
    k.add(0, Sub::FlashCtrl, Chip("ctrl"), [44.0, 57.0, 15.0, 15.0], (0.2, 1.5));
    k.add(0, Sub::CacheDram, Chip("cache"), [45.0, 38.0, 12.0, 14.0], (0.2, 1.3));
    for i in 0..4 {
        k.add(0, Sub::FlashCaps, Poly(M::CapTop), [42.0 + 5.4 * f64::from(i), 77.0, 4.6, 4.6], (0.2, 2.8));
    }
    k.add(0, Sub::FlashCaps, Smd, [8.0, 82.0, 30.0, 4.0], (0.2, 0.8));
    k.add(0, Sub::DriveConn, Conn, [21.0, 93.0, 40.0, 7.0], (-2.0, 2.0));
    k.add(top, Sub::SsdCover, Shell(true), [0.0, 0.0, w, h], (2.9, 3.56));
    k
}

/// Midten av platene og armens dreiepunkt på planen av en harddisk.
pub const PLATTER: (f64, f64, f64) = (96.0, 50.5, 46.5);
pub const PIVOT: (f64, f64) = (30.0, 69.0);
/// Lesehodet: et stykke inn på platen.
pub const HEAD: (f64, f64) = (72.0, 40.0);

fn hdd(t: Target) -> Inside {
    use Look::*;
    let (w, h) = (HDD[0], HDD[2]);
    let mut k = Inside::new(t, w, h, (16.0, 44.0));
    let pcb = k.lift([0.0, -112.0, 2.0], (w + 6.0, -h / 2.0 - 6.0), true);
    let lid = k.lift([0.0, 84.0, 52.0], (0.0, -h - 12.0), true);
    k.add(pcb, Sub::HddPcb, Pcb(M::PcbBlue), [4.0, 10.0, 96.0, 80.0], (-13.0, -11.6));
    k.add(pcb, Sub::DriveConn, Conn, [3.0, 26.0, 7.0, 42.0], (-13.4, -8.0));
    k.add(pcb, Sub::HddCtrl, Chip("hddctrl"), [40.0, 40.0, 17.0, 17.0], (-11.6, -10.2));
    k.add(pcb, Sub::CacheDram, Chip("cache"), [64.0, 42.0, 11.0, 13.0], (-11.6, -10.5));
    k.add(pcb, Sub::HddPcb, Chip("smooth"), [40.0, 66.0, 11.0, 11.0], (-11.6, -10.5));
    k.add(pcb, Sub::HddPcb, Smd, [16.0, 74.0, 20.0, 8.0], (-11.6, -10.8));
    k.add(0, Sub::HddBody, Casting, [0.0, 0.0, w, h], (-11.0, 10.4));
    let (px, py, r) = PLATTER;
    k.add(0, Sub::HddPlatters, Platters, [px - r, py - r, 2.0 * r, 2.0 * r], (-5.0, 5.2));
    k.add(0, Sub::HddSpindle, Hub, [px - 14.0, py - 14.0, 28.0, 28.0], (-8.0, 8.0));
    k.add(0, Sub::HddCoil, Coil, [4.0, 66.0, 22.0, 31.0], (-7.0, 6.4));
    k.add(0, Sub::HddArm, Arm, [PIVOT.0 - 8.0, HEAD.1, HEAD.0 - PIVOT.0 + 8.0, PIVOT.1 + 8.0 - HEAD.1], (-7.0, 8.0));
    k.add(0, Sub::HddHead, Head, [HEAD.0 - 4.0, HEAD.1 - 3.4, 8.0, 6.4], (5.4, 7.6));
    k.add(lid, Sub::HddLid, Lid, [0.0, 0.0, w, h], (10.6, 13.0));
    k
}

fn pump(t: Target) -> Inside {
    use Look::*;
    let mut k = Inside::new(t, 80.0, 80.0, (20.0, 34.0));
    let sq = |r: f64| [40.0 - r, 40.0 - r, 2.0 * r, 2.0 * r];
    // Lagene skilles på skrå oppover, så hvert av dem synes.
    let mut step = |i: f64, flat: (f64, f64)| k.lift([15.0 * i, 26.0 * i, 37.0 * i], flat, true);
    let (mount, house, wheel, motor, top) = (step(-1.0, (0.0, 0.0)), step(1.0, (80.0, 0.0)), step(2.0, (-92.0, 90.0)), step(3.0, (0.0, 90.0)), step(4.0, (84.0, 90.0)));
    k.lifts[mount as usize] = Lift { to: [-80.0, -6.0, 4.0], flat: (-92.0, 0.0), span: (0.0, 0.85), lid: true };
    k.add(0, Sub::PumpPlate, ColdPlate, sq(27.0), (0.0, 3.4));
    k.add(0, Sub::PumpFins, MicroFins, sq(14.0), (3.4, 6.0));
    k.add(mount, Sub::Mount, Bracket, sq(38.0), (2.0, 15.0));
    k.add(house, Sub::PumpHouse, House, sq(36.0), (4.0, 20.0));
    k.add(house, Sub::PumpPorts, PumpPorts, [74.0, 23.0, 18.0, 34.0], (12.0, 34.0));
    k.add(wheel, Sub::PumpWheel, Impeller, sq(17.0), (14.0, 26.0));
    k.add(motor, Sub::PumpMotor, Stator, sq(26.0), (24.0, 38.0));
    k.add(top, Sub::PumpTop, PumpTop, sq(35.2), (38.0, 46.5));
    k
}

fn radiator(t: Target, cfg: &Config) -> Inside {
    use Look::*;
    let r = layout::radiator(cfg.radiator);
    let mut k = Inside::new(t, r.len, r.wid, (18.0, 46.0));
    let push = k.lift([0.0, -r.wid - 26.0, -20.0], (0.0, r.wid + 18.0), true);
    let tubes = k.lift([0.0, 40.0, 44.0], (0.0, -r.wid - 18.0), true);
    let pull = k.lift([0.0, 104.0, 96.0], (0.0, -2.0 * r.wid - 36.0), true);
    let core = r.fan * r.fans as f64 - 2.0;
    let x0 = (r.len - core) / 2.0;
    let (half, gap) = (RAD_T / 2.0, FAN_T);
    k.add(0, Sub::RadFins, RadFins, [x0, 0.0, core, r.wid], (-half, half));
    k.add(0, Sub::RadTanks, RadTank, [0.0, 0.0, x0, r.wid], (-half, half));
    k.add(0, Sub::RadTanks, RadTank, [r.len - x0, 0.0, x0, r.wid], (-half, half));
    k.add(tubes, Sub::RadTubes, RadTubes, [x0, 4.0, core, r.wid - 8.0], (-half + 2.0, half - 2.0));
    // Stussene peker opp eller ned etter hvor radiatoren sitter.
    let z = if cfg.mount == super::Mount::Front { (half, half + 8.0) } else { (-half - 8.0, -half) };
    for y in [-21.0, 21.0] {
        k.add(0, Sub::RadPorts, RadPorts, [r.len - 9.4 - 8.0, r.wid / 2.0 + y - 8.0, 16.0, 16.0], z);
    }
    for i in 0..r.fans {
        let sq = [x0 - 1.0 + r.fan * i as f64, (r.wid - r.fan) / 2.0, r.fan, r.fan];
        k.add(push, Sub::RadPush, Fan(r.fan, 1.0), sq, (-half - gap, -half));
        if cfg.push_pull {
            k.add(pull, Sub::RadPull, Fan(r.fan, 1.0), sq, (half, half + gap));
        }
    }
    k
}

fn air(t: Target) -> Inside {
    use Look::*;
    // Plantegningen er tårnet sett ovenfra, med viften på høyre side.
    let mut k = Inside::new(t, 100.0, 126.0, (24.0, 20.0));
    let fins = k.lift([-96.0, 20.0, 10.0], (-66.0, 0.0), true);
    let fan = k.lift([70.0, 0.0, 0.0], (46.0, 0.0), true);
    k.add(0, Sub::AirBase, AirBase, [30.0, 18.0, 40.0, 90.0], (0.0, 17.0));
    k.add(0, Sub::Pipes, AirPipes, [32.0, 13.0, 36.0, 100.0], (4.0, model::TOWER_H + 1.0));
    k.add(fins, Sub::Fins, AirFins, [25.4, 0.6, 49.2, 124.8], (38.0, model::TOWER_H - 0.6));
    k.add(fan, Sub::AirFan, Fan(120.0, 1.0), [75.2, 3.0, FAN_T, 120.0], (31.0, 151.0));
    k
}

#[cfg(test)]
mod tests;
