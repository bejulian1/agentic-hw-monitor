//! Oppsettet av kortet i millimeter (port av `web/js/lys3d/layout.js`): ett
//! sted for plasseringene, så teksturene og geometrien alltid stemmer.
//!
//! Koordinater: x langs kortet fra braketten (0) mot enden, y opp fra
//! PCIe-kanten (0) mot toppkanten, z ut av kretskortets komponentside (mot
//! viftene). Kretskortet ligger fra z = −1,6 til 0. Generisk kort i RTX
//! 2080-størrelse, uten produsentlogoer eller varemerker.

pub struct Rect4 {
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
}

pub const PCB: (f64, f64, f64, f64, f64) = (0.0, 267.0, 0.0, 111.0, 1.6); // x0, x1, y0, y1, t
pub const PCB_T: f64 = 1.6;
/// Teksturene for kretskortet dekker y fra −9 (under kontaktfingrene) til 111.
pub const PCB_TEX: Rect4 = Rect4 { x0: 0.0, x1: 267.0, y0: -9.0, y1: 111.0 };

pub struct Shroud {
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
    pub z_front: f64,
    pub z_chamfer: f64,
    pub z_back: f64,
}
pub const SHROUD: Shroud = Shroud { x0: 2.0, x1: 292.0, y0: 2.0, y1: 113.0, z_front: 46.0, z_chamfer: 41.0, z_back: 33.5 };

pub struct FanPos {
    pub cx: f64,
    pub cy: f64,
}
pub const FANS: [FanPos; 2] = [FanPos { cx: 77.0, cy: 57.5 }, FanPos { cx: 217.0, cy: 57.5 }];

pub struct Fan {
    pub r_hole: f64,
    pub r_rotor: f64,
    pub r_hub: f64,
    pub z_mid: f64,
    pub blades: usize,
}
pub const FAN: Fan = Fan { r_hole: 46.5, r_rotor: 44.6, r_hub: 15.5, z_mid: 40.5, blades: 11 };

pub const RING_R0: f64 = 48.4;
pub const RING_R1: f64 = 50.8;
pub const RING_LEDS: usize = 18;
pub const BAR_LEDS: usize = 20;
pub const BAR_X0: f64 = 22.0;
pub const BAR_X1: f64 = 272.0;

pub struct Gpu {
    pub cx: f64,
    pub cy: f64,
    pub sub: f64,
    pub die_w: f64,
    pub die_h: f64,
}
pub const GPU: Gpu = Gpu { cx: 112.0, cy: 60.0, sub: 40.0, die_w: 25.4, die_h: 21.5 };

pub struct Fingers {
    pub tab_a: (f64, f64),
    pub tab_b: (f64, f64),
    pub y0: f64,
    pub pitch: f64,
    pub w: f64,
}
// Standard x16: 164 kontakter, fordelt 11 + 71 på hver side av nøkkelen.
// Samtec PCIE-164: 1 mm deling, 11,65/71,65 mm kontaktrom og 1,78 mm nøkkel.
// https://suddendocs.samtec.com/prints/pcie-xxx-02-x-d-th-mkt.pdf
// Plasseringen på selve grafikkortet er illustrativ, ikke produsentens CAD.
pub const FINGERS: Fingers = Fingers { tab_a: (48.0, 59.65), tab_b: (61.43, 133.08), y0: -8.2, pitch: 1.0, w: 0.68 };
/// Fas ved innføringskanten; kortets tykkelse beholdes ved kontaktflatene.
pub const FINGER_BEVEL: f64 = 0.6;
pub const FINGER_BEVEL_Z: f64 = 0.35;

/// Fingrene langs PCIe-kanten (x for hver), med åpningen mellom de to tungene.
pub fn finger_xs() -> Vec<f64> {
    let mut out = Vec::with_capacity(82);
    for ((x0, x1), count) in [(FINGERS.tab_a, 11), (FINGERS.tab_b, 71)] {
        let first = (x0 + x1 - (count - 1) as f64 * FINGERS.pitch) / 2.0;
        for i in 0..count {
            out.push(first + i as f64 * FINGERS.pitch);
        }
    }
    out
}

/// Samme kontaktflate brukes av mesh, teksturer og 2D-reserven.
pub fn finger_rect(x: f64) -> [f64; 4] {
    [x - FINGERS.w / 2.0, FINGERS.y0 + FINGER_BEVEL + 0.15, x + FINGERS.w / 2.0, -0.6]
}

pub fn lane_pairs(back: bool) -> [[f64; 2]; 16] {
    let contacts = finger_xs();
    let first = if back {
        [16, 21, 25, 29, 35, 39, 43, 47, 52, 56, 60, 64, 68, 72, 76, 80]
    } else {
        [14, 19, 23, 27, 33, 37, 41, 45, 50, 54, 58, 62, 66, 70, 74, 78]
    };
    first.map(|pin| [contacts[pin - 1], contacts[pin]])
}

pub const TEST_PADS: [(f64, f64, &str); 5] = [
    (229.0, 71.0, "+12V"), (236.0, 71.0, "VCORE"), (243.0, 71.0, "VDDQ"),
    (250.0, 71.0, "+3V3"), (257.0, 71.0, "GND"),
];

pub fn package_caps() -> impl Iterator<Item = (f64, f64, bool)> {
    (0..4).flat_map(|side| {
        let vertical = side >= 2;
        let sign = if side % 2 == 0 { -1.0 } else { 1.0 };
        let count = if vertical { 16 } else { 18 };
        (0..count).map(move |index| {
            let offset = (f64::from(index) - f64::from(count - 1) / 2.0) * 1.35;
            if vertical {
                (GPU.cx + sign * (GPU.die_w / 2.0 + 2.5), GPU.cy + offset, true)
            } else {
                (GPU.cx + offset, GPU.cy + sign * (GPU.die_h / 2.0 + 2.5), false)
            }
        })
    })
}

/// Sammenhengende PCB-kontur, med åpent nøkkelspor og avriss av fasen.
pub fn pcb_outline() -> Vec<[f64; 2]> {
    let mut p = vec![[PCB.0, PCB.2]];
    for (x0, x1) in [FINGERS.tab_a, FINGERS.tab_b] {
        p.extend_from_slice(&[[x0, 0.0], [x0, FINGERS.y0 + FINGER_BEVEL], [x0 + FINGER_BEVEL, FINGERS.y0], [x1 - FINGER_BEVEL, FINGERS.y0], [x1, FINGERS.y0 + FINGER_BEVEL], [x1, 0.0]]);
    }
    p.extend_from_slice(&[[PCB.1, PCB.2], [PCB.1, PCB.3], [PCB.0, PCB.3]]);
    p
}

#[derive(Clone, Copy)]
pub struct Mem {
    pub x: f64,
    pub y: f64,
    pub r: bool,
    pub w: f64,
    pub h: f64,
    pub n: usize,
}

/// GDDR6, 14 × 12 mm. `r`: rotert (14 mm langs y).
pub fn memory() -> Vec<Mem> {
    [(72.0, 34.0, true), (72.0, 60.0, true), (72.0, 86.0, true), (101.0, 95.5, false), (123.0, 95.5, false), (152.0, 34.0, true), (152.0, 60.0, true), (152.0, 86.0, true)]
        .iter()
        .enumerate()
        .map(|(i, (x, y, r))| Mem { x: *x, y: *y, r: *r, w: if *r { 12.0 } else { 14.0 }, h: if *r { 14.0 } else { 12.0 }, n: i + 1 })
        .collect()
}

/// Strømfaser: 8 for kjernen i en kolonne til høyre, 2 for minnet oppe til
/// venstre. Rekkefølgen utenfra og inn mot GPU-en følger strømmen: effekttrinn,
/// spole, utgangskondensator.
pub fn chokes() -> Vec<(f64, f64, String)> {
    let mut v: Vec<(f64, f64, String)> = (0..8).map(|i| (180.0, 14.0 + i as f64 * 11.4, format!("L{}", i + 1))).collect();
    v.push((44.0, 92.0, "L9".into()));
    v.push((44.0, 80.5, "L10".into()));
    v
}

pub fn powerstages() -> Vec<(f64, f64)> {
    chokes().iter().enumerate().map(|(i, c)| (if i < 8 { 192.5 } else { 32.5 }, c.1)).collect()
}

/// Retningen strømmen går gjennom fase `i` (mot venstre for kjernen).
pub fn phase_dir(i: usize) -> f64 {
    if i < 8 { -1.0 } else { 1.0 }
}

/// Polymerkondensatorer (Ø 6,3 mm): (x, y, r, h). C1–C8 på kjernespenningen,
/// C9 og C10 på minnespenningen, C11–C15 på 12 V inn.
pub fn caps() -> Vec<(f64, f64, f64, f64)> {
    let mut v: Vec<(f64, f64, f64, f64)> = (0..8).map(|i| (166.5, 14.0 + i as f64 * 11.4, 3.15, 5.8)).collect();
    for (x, y) in [(56.0, 92.0), (56.0, 80.5), (212.0, 80.0), (212.0, 92.0), (222.0, 86.0), (209.5, 58.0), (209.5, 47.0)] {
        v.push((x, y, 3.15, 5.8));
    }
    v
}

/// Sikringer og målemotstander i 12 V-inngangene (stående, strøm nedover fra
/// kontaktene og oppover fra PCIe-sporet).
pub struct Inline {
    pub reference: &'static str,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub fuse: bool,
}
pub const INLINE: [Inline; 6] = [
    Inline { reference: "F1", x: 234.7, y: 91.5, w: 2.7, h: 6.1, fuse: true },
    Inline { reference: "RS1", x: 234.7, y: 82.0, w: 3.2, h: 6.4, fuse: false },
    Inline { reference: "F2", x: 256.8, y: 91.5, w: 2.7, h: 6.1, fuse: true },
    Inline { reference: "RS2", x: 256.8, y: 82.0, w: 3.2, h: 6.4, fuse: false },
    Inline { reference: "F3", x: 50.0, y: 7.5, w: 2.7, h: 6.1, fuse: true },
    Inline { reference: "RS3", x: 50.0, y: 17.0, w: 3.2, h: 6.4, fuse: false },
];
/// Spolen i den lille DC/DC-omformeren (hjelpespenninger): x, y og side.
pub const AUX_COIL: (f64, f64, f64) = (236.5, 16.0, 4.6);
/// Krystallen, 27 MHz: x, y, bredde, høyde.
pub const CRYSTAL: (f64, f64, f64, f64) = (138.0, 22.5, 3.2, 2.5);

pub struct Power {
    pub x0: f64,
    pub x1: f64,
    pub pins: usize,
    pub label: &'static str,
    pub reference: &'static str,
    pub y0: f64,
    pub y1: f64,
    pub z1: f64,
}
pub const POWER: [Power; 2] = [
    Power { x0: 224.0, x1: 245.5, pins: 8, label: "8-PIN", reference: "J2", y0: 98.5, y1: 112.4, z1: 9.8 },
    Power { x0: 249.5, x1: 264.1, pins: 6, label: "6-PIN", reference: "J3", y0: 98.5, y1: 112.4, z1: 9.8 },
];

pub struct Port {
    pub label: &'static str,
    pub y0: f64,
    pub y1: f64,
    pub z0: f64,
    pub z1: f64,
    pub r: f64,
}
/// Utganger på braketten (y og z for åpningen; x går fra −3 til 14).
pub const PORTS: [Port; 5] = [
    Port { label: "USB-C", y0: 8.0, y1: 16.6, z0: 0.6, z1: 3.4, r: 1.3 },
    Port { label: "HDMI", y0: 22.0, y1: 37.0, z0: 0.5, z1: 6.1, r: 0.6 },
    Port { label: "DP", y0: 43.0, y1: 59.0, z0: 0.5, z1: 6.6, r: 0.6 },
    Port { label: "DP", y0: 64.0, y1: 80.0, z0: 0.5, z1: 6.6, r: 0.6 },
    Port { label: "DP", y0: 85.0, y1: 101.0, z0: 0.5, z1: 6.6, r: 0.6 },
];

pub struct Bracket {
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
    pub z0: f64,
    pub z1: f64,
}
pub const BRACKET: Bracket = Bracket { x0: -2.2, x1: -1.4, y0: -12.0, y1: 118.0, z0: -6.5, z1: 34.3 };

pub const HOLES: [(f64, f64); 9] = [
    (112.0 - 26.5, 60.0 - 26.5),
    (112.0 + 26.5, 60.0 - 26.5),
    (112.0 - 26.5, 60.0 + 26.5),
    (112.0 + 26.5, 60.0 + 26.5),
    (8.0, 104.0),
    (8.0, 7.0),
    (205.0, 104.0),
    (205.0, 6.0),
    (261.0, 7.0),
];

pub struct Ic {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub reference: &'static str,
    pub label: &'static str,
}
pub const ICS: [Ic; 7] = [
    Ic { x: 214.0, y: 32.0, w: 6.0, h: 6.0, reference: "U3", label: "PWM 8" },
    Ic { x: 214.0, y: 14.0, w: 5.0, h: 4.0, reference: "U12", label: "BIOS" },
    Ic { x: 36.0, y: 66.0, w: 4.0, h: 4.0, reference: "U5", label: "PWM 2" },
    Ic { x: 240.0, y: 30.0, w: 3.5, h: 3.5, reference: "U7", label: "LED" },
    Ic { x: 228.0, y: 16.0, w: 4.0, h: 4.0, reference: "U9", label: "DC/DC" },
    Ic { x: 245.8, y: 84.0, w: 4.0, h: 4.0, reference: "U10", label: "MON" },
    Ic { x: 26.0, y: 7.0, w: 4.0, h: 4.0, reference: "U11", label: "USB-PD" },
];
pub const HEADERS: [Ic; 2] = [Ic { x: 254.0, y: 12.0, w: 8.4, h: 3.2, reference: "J5", label: "FAN" }, Ic { x: 254.0, y: 21.0, w: 8.4, h: 3.2, reference: "J6", label: "LED" }];

pub struct Box3 {
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
    pub z0: f64,
    pub z1: f64,
}
pub const PLATE: Box3 = Box3 { x0: 112.0 - 18.0, x1: 112.0 + 18.0, y0: 60.0 - 18.0, y1: 60.0 + 18.0, z0: 2.45, z1: 8.0 };
pub struct Fins {
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
    pub z0: f64,
    pub z1: f64,
    pub pitch: f64,
    pub t: f64,
}
pub const FINS: Fins = Fins { x0: 8.0, x1: 288.0, y0: 6.0, y1: 106.0, z0: 10.0, z1: 33.0, pitch: 2.5, t: 0.42 };
/// Varmerørene: y og om bøyen er til venstre.
pub const PIPES: [(f64, bool); 5] = [(30.0, true), (45.0, false), (60.0, true), (75.0, false), (90.0, true)];
pub const VRM: Box3 = Box3 { x0: 174.0, x1: 197.0, y0: 8.0, y1: 104.0, z0: 6.9, z1: 9.6 };

pub struct Backplate {
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
    pub z0: f64,
    pub z1: f64,
    pub win: Rect4,
}
pub const BACKPLATE: Backplate = Backplate { x0: 0.5, x1: 270.0, y0: 1.0, y1: 110.0, z0: -4.2, z1: -2.6, win: Rect4 { x0: 112.0 - 31.0, x1: 112.0 + 31.0, y0: 60.0 - 31.0, y1: 60.0 + 31.0 } };

/// Fast pseudotilfeldighet (samme tekstur hver gang), som demoens `rng`.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    pub fn next(&mut self) -> f64 {
        self.0 = (self.0 * 16807) % 2_147_483_647;
        (self.0 as f64 - 1.0) / 2_147_483_646.0
    }
}

/// Hva en liten komponent gjør, og hvor den hører til (tallene er 1-basert).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Avkobling tett ved GPU-pakken.
    Gpu,
    /// Avkobling ved minnebrikke n.
    Memory(u8),
    /// Keramisk inngangskondensator for fase n.
    PhaseIn(u8),
    /// Keramisk utgangskondensator for fase n.
    PhaseOut(u8),
    /// Bootstrap- og dempeledd ved effekttrinn n.
    PhaseGate(u8),
    /// AC-kobling i PCIe-linje n.
    Lane(u8),
    /// AC-kobling i skjermutgang n.
    Video(u8),
    /// Støttekomponent for en krets (indeks i [`ICS`]).
    Support(u8),
    /// Lastkondensatorene til krystallen.
    Crystal,
    /// Bakgrunnsfilter på 12 V inn.
    Bulk,
}

#[derive(Clone, Copy, Debug)]
pub struct Smd {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub t: f64,
    pub res: bool,
    pub role: Role,
}

type Area = [f64; 4];

fn area(x: f64, y: f64, w: f64, h: f64, margin: f64) -> Area {
    [x - w / 2.0 - margin, y - h / 2.0 - margin, x + w / 2.0 + margin, y + h / 2.0 + margin]
}

/// Flatene små komponenter ikke kan stå på: større deler, hull og tekst.
fn keepouts() -> Vec<Area> {
    let mut v = vec![area(GPU.cx, GPU.cy, GPU.sub, GPU.sub, 1.0)];
    v.extend(memory().iter().map(|m| area(m.x, m.y, m.w, m.h, 0.9)));
    v.extend(chokes().iter().map(|c| area(c.0, c.1, 11.6, 10.0, 0.4)));
    v.extend(powerstages().iter().map(|p| area(p.0, p.1, 5.8, 6.0, 0.4)));
    v.extend(caps().iter().map(|c| area(c.0, c.1, 6.6, 6.6, 0.3)));
    v.extend(POWER.iter().map(|p| [p.x0 - 1.0, p.y0 - 1.0, p.x1 + 1.0, p.y1]));
    v.extend(HOLES.iter().map(|h| area(h.0, h.1, 6.4, 6.4, 0.6)));
    v.extend(ICS.iter().chain(HEADERS.iter()).map(|i| area(i.x, i.y, i.w, i.h, 0.9)));
    v.extend(INLINE.iter().map(|i| area(i.x, i.y, i.w, i.h, 0.6)));
    v.push(area(AUX_COIL.0, AUX_COIL.1, AUX_COIL.2, AUX_COIL.2, 0.5));
    v.push(area(CRYSTAL.0, CRYSTAL.1, CRYSTAL.2, CRYSTAL.3, 0.4));
    // Prøvepunktene, kortnavnet, utgangene og kantene.
    v.extend([[224.0, 66.0, 262.0, 75.0], [228.0, 48.0, 264.0, 57.0], [-3.0, 3.0, 16.0, 104.0], [0.0, 0.0, 267.0, 1.8], [0.0, 109.2, 267.0, 111.0], [265.0, 0.0, 267.0, 111.0]]);
    v
}

/// Små komponenter (0402, 0603 og 0805) i ordnede rekker ved det de hører til.
/// Rekkefølgen er fast og gir referansene i `board::parts`.
pub fn small_parts() -> Vec<Smd> {
    let blocked = keepouts();
    let mut out: Vec<Smd> = Vec::with_capacity(420);
    // size: 0 = 0402, 1 = 0603, 2 = 0805. rot: langsiden står langs y.
    let mut place = |x: f64, y: f64, size: usize, rot: bool, res: bool, role: Role| {
        let (w, h, t) = [(1.0, 0.5, 0.35), (1.6, 0.8, 0.5), (2.0, 1.25, 0.8)][size];
        let (w, h) = if rot { (h, w) } else { (w, h) };
        let r = area(x, y, w, h, 0.18);
        let hit = |a: &Area| r[0] < a[2] && r[2] > a[0] && r[1] < a[3] && r[3] > a[1];
        if blocked.iter().any(hit) || out.iter().any(|o| hit(&area(o.x, o.y, o.w, o.h, 0.18))) {
            return;
        }
        out.push(Smd { x, y, w, h, t, res, role });
    };
    for (lane, [left, right]) in lane_pairs(false).into_iter().enumerate() {
        for x in [left - 0.2, right + 0.2] {
            place(x, 13.0, 0, true, false, Role::Lane(lane as u8 + 1));
        }
    }
    // Rundt GPU-pakken: to rekker mot PCIe, og hjørnene mellom minnebussene.
    for i in 0..20 {
        let x = GPU.cx - 19.0 + f64::from(i) * 2.0;
        place(x, GPU.cy - 22.4, 1, true, false, Role::Gpu);
        place(x, GPU.cy - 24.9, 0, true, i % 5 == 2, Role::Gpu);
        if !(-12.0..=12.0).contains(&(x - GPU.cx)) {
            place(x, GPU.cy + 22.4, 1, true, false, Role::Gpu);
        }
    }
    for side in [-1.0, 1.0] {
        for dy in [-19.0, -17.4, -6.7, -5.4, 5.4, 6.7, 17.4, 19.0] {
            place(GPU.cx + side * 22.6, GPU.cy + dy, if dy.abs() > 10.0 { 1 } else { 0 }, false, false, Role::Gpu);
        }
    }
    for m in memory() {
        let role = Role::Memory(m.n as u8);
        for k in 0..4 {
            let along = (f64::from(k) - 1.5) * 2.6;
            for side in [-1.0, 1.0] {
                if m.r {
                    place(m.x + along, m.y + side * (m.h / 2.0 + 1.9), 0, true, false, role);
                } else {
                    place(m.x + side * (m.w / 2.0 + 1.9), m.y + along, 0, false, false, role);
                }
            }
            // Raden på utsiden, vekk fra bussen.
            if m.r {
                let outward = (m.x - GPU.cx).signum();
                place(m.x + outward * (m.w / 2.0 + 1.9), m.y + along, 1, true, false, role);
            } else {
                place(m.x + along, m.y + m.h / 2.0 + 1.9, 1, true, false, role);
            }
        }
    }
    for (i, (x, y)) in powerstages().into_iter().enumerate() {
        let n = i as u8 + 1;
        let dir = phase_dir(i);
        for dy in [-2.4, 0.0, 2.4] {
            place(x - dir * 5.6, y + dy, 2, false, false, Role::PhaseIn(n));
        }
        for (k, dx) in [-1.7, 0.0, 1.7].into_iter().enumerate() {
            place(x + dx, y + 5.0, 0, true, k == 1, Role::PhaseGate(n));
        }
        let output = chokes()[i].0 + dir * 7.7;
        for dy in [-1.6, 1.6] {
            place(output, y + dy, 1, true, false, Role::PhaseOut(n));
        }
    }
    for (index, port) in PORTS.iter().enumerate() {
        for pair in [-2.25, -0.75, 0.75, 2.25] {
            // Forskjøvet, som på ekte kort: paret ligger tettere enn kondensatorene er brede.
            for (x, side) in [(22.6, -0.23), (24.4, 0.23)] {
                place(x, (port.y0 + port.y1) / 2.0 + pair + side, 0, false, false, Role::Video(index as u8 + 1));
            }
        }
    }
    for (index, ic) in ICS.iter().enumerate() {
        let role = Role::Support(index as u8);
        let count = (ic.w / 1.5).floor() as i32 + 1;
        for ring in 0..2 {
            let gap = 2.1 + f64::from(ring) * 1.9;
            for k in 0..count {
                let along = (f64::from(k) - f64::from(count - 1) / 2.0) * 1.5;
                let res = (k + ring) % 3 == 1;
                place(ic.x + along, ic.y + ic.h / 2.0 + gap, 0, true, res, role);
                place(ic.x + along, ic.y - ic.h / 2.0 - gap, 0, true, !res, role);
                if ring == 0 {
                    place(ic.x - ic.w / 2.0 - gap, ic.y + along, 0, false, res, role);
                    place(ic.x + ic.w / 2.0 + gap, ic.y + along, 0, false, false, role);
                }
            }
        }
    }
    for side in [-1.0, 1.0] {
        place(CRYSTAL.0 + side * 1.1, CRYSTAL.1 + 2.7, 0, true, false, Role::Crystal);
    }
    // Keramiske rekker mellom de store kondensatorene på 12 V inn.
    for y in [60.6, 58.0, 55.4, 49.6, 47.0, 44.4] {
        place(215.2, y, 2, false, false, Role::Bulk);
    }
    for x in [207.0, 209.5, 212.0, 214.5, 217.0] {
        place(x, 86.0, 1, true, false, Role::Bulk);
        place(x, 98.0, 1, true, false, Role::Bulk);
    }
    out
}

/// MLCC-rutenettet bak GPU-en (baksiden).
pub fn back_caps() -> Vec<Smd> {
    let mut out = Vec::new();
    for j in 0..7 {
        for i in 0..7 {
            if (i == 3 && j == 3) || ((i == 0 || i == 6) && (j == 0 || j == 6)) {
                continue;
            }
            out.push(Smd { x: GPU.cx - 10.5 + i as f64 * 3.5, y: GPU.cy - 10.5 + j as f64 * 3.5, w: 1.6, h: 0.8, t: 0.5, res: false, role: Role::Gpu });
        }
    }
    for side in [-1.0, 1.0] {
        for index in 0..12 {
            let offset = (f64::from(index) - 5.5) * 2.5;
            for (cx, cy) in [(GPU.cx + offset, GPU.cy + side * 15.5), (GPU.cx + side * 15.5, GPU.cy + offset)] {
                out.push(Smd { x: cx, y: cy, w: 1.0, h: 0.5, t: 0.35, res: false, role: Role::Gpu });
            }
        }
    }
    out
}

/// Én lysdiode i ringene: sone (0 eller 1), indeks og vinkler (y opp).
pub struct RingLed {
    pub fan: usize,
    pub a0: f64,
    pub a1: f64,
}

/// Ringene i samme rekkefølge og med samme u som rgb.rs. I SVG er y ned og
/// vinkelen går med klokka; her er y opp, så vinkelen speiles.
pub fn ring_leds() -> Vec<RingLed> {
    let mut v = Vec::new();
    for fan in 0..2 {
        for i in 0..RING_LEDS {
            let a0 = i as f64 / RING_LEDS as f64 * std::f64::consts::TAU - std::f64::consts::FRAC_PI_2 + 0.03;
            let a1 = (i + 1) as f64 / RING_LEDS as f64 * std::f64::consts::TAU - std::f64::consts::FRAC_PI_2 - 0.03;
            v.push(RingLed { fan, a0: -a1, a1: -a0 });
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faste_deler_er_like_hver_gang() {
        let a = small_parts();
        let b = small_parts();
        assert_eq!(a.len(), b.len());
        assert!(a.len() > 200, "{}", a.len());
        assert_eq!(back_caps().len(), 44 + 48);
        assert_eq!(ring_leds().len(), 36);
        assert_eq!(finger_xs().len(), 82);
    }

    #[test]
    fn signalpar_folger_kontaktene_og_koblingskondensatorene() {
        let installed = small_parts();
        for back in [false, true] {
            let pairs = lane_pairs(back);
            assert!(pairs.windows(2).all(|pair| pair[0][1] < pair[1][0]));
            for [left, right] in pairs {
                assert!(left > FINGERS.tab_b.0 && right < FINGERS.tab_b.1);
                assert!((right - left - FINGERS.pitch).abs() < 1e-6);
                if !back {
                    for position in [left - 0.2, right + 0.2] {
                        assert!(installed.iter().any(|part| part.x == position && part.y == 13.0 && !part.res));
                    }
                }
            }
        }
    }

    #[test]
    fn x16_fingre_ligger_paa_tungene_uten_aa_krysse_noekkelen() {
        let xs = finger_xs();
        for (pins, (x0, x1), count) in [(&xs[..11], FINGERS.tab_a, 11), (&xs[11..], FINGERS.tab_b, 71)] {
            assert_eq!(pins.len(), count);
            for pair in pins.windows(2) {
                assert!((pair[1] - pair[0] - 1.0).abs() < 1e-9);
            }
            for &x in pins {
                let [left, bottom, right, top] = finger_rect(x);
                assert!(left > x0 && right < x1);
                assert!(bottom > FINGERS.y0 + FINGER_BEVEL && bottom < top && top < 0.0);
            }
        }
        assert!((FINGERS.tab_b.0 - FINGERS.tab_a.1 - 1.78).abs() < 1e-9);
        let outline = pcb_outline();
        assert!(outline.windows(2).any(|p| p == [[FINGERS.tab_a.1, 0.0], [FINGERS.tab_b.0, 0.0]]));
    }
}
