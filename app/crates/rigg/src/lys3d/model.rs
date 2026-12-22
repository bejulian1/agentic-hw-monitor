//! Skjermkortet (port av `web/js/lys3d/card-model.js`): geometri,
//! materialer, lag og plasseringen av lysdiodene. Alt i kortets
//! koordinater (mm, se `layout.rs`). Visningen flytter lagene og sentrerer.

use super::layout::*;
use super::mesh::{BoxUv, MeshBuilder, MeshData};
use super::textures::{Tex, atlas_point, atlas_uv, backplate_uv, bracket_uv};
use glam::{Mat4, Vec3};
use rigg_core::tr;
use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2, PI};

const DEG: f64 = PI / 180.0;

/// Et lag: id, retningen det løftes av i, hvor langt det flyttes ved
/// full eksplodert visning, og fra hvilket trinn det er tatt av
/// (0 Hel, 1 Uten deksel, 2 Uten kjøler, 3 Bare kretskort).
pub struct Layer {
    pub id: &'static str,
    pub dir: [f32; 3],
    pub spread: f32,
    pub step: usize,
}

pub const LAYERS: [Layer; 7] = [
    Layer { id: "deksel", dir: [0.0, 0.0, 1.0], spread: 124.0, step: 1 },
    Layer { id: "vifter", dir: [0.0, 0.0, 1.0], spread: 84.0, step: 1 },
    Layer { id: "kjoler", dir: [0.0, 0.0, 1.0], spread: 44.0, step: 2 },
    Layer { id: "kretskort", dir: [0.0, 0.0, 0.0], spread: 0.0, step: 99 },
    Layer { id: "kryss", dir: [0.0, 0.0, -1.0], spread: 16.0, step: 2 },
    Layer { id: "brakett", dir: [-1.0, 0.0, 0.0], spread: 34.0, step: 3 },
    Layer { id: "bakplate", dir: [0.0, 0.0, -1.0], spread: 36.0, step: 3 },
];

pub fn layer_index(id: &str) -> usize {
    LAYERS.iter().position(|l| l.id == id).unwrap_or(3)
}

pub type GroupDef = (&'static str, fn() -> &'static str, fn() -> &'static str, Option<&'static str>);

/// Delene som kan pekes på: id, navn, kort beskrivelse og sone (én fysisk lyssone).
pub const GROUPS: [GroupDef; 35] = [
    ("shroud", || tr!("Deksel"), || tr!("Plast, med lyslist og to lysringer"), None),
    ("bar", || tr!("Lyslist"), || tr!("Del av kortets ene fysiske lyssone"), Some("card")),
    ("ring1", || tr!("Lysring, vifte 1"), || tr!("Del av kortets ene fysiske lyssone"), Some("card")),
    ("ring2", || tr!("Lysring, vifte 2"), || tr!("Del av kortets ene fysiske lyssone"), Some("card")),
    ("fan1", || tr!("Vifte 1"), || tr!("90 mm, 11 blader"), None),
    ("fan2", || tr!("Vifte 2"), || tr!("90 mm, 11 blader"), None),
    ("fins", || tr!("Kjøleribbe"), || tr!("Lameller i aluminium"), None),
    ("pipes", || tr!("Varmerør"), || tr!("5 × Ø 6 mm, kobber"), None),
    ("plate", || tr!("Kontaktplate"), || tr!("Forniklet kobber over GPU-en"), None),
    ("midplate", || tr!("Kjøleplate"), || tr!("Over minnet"), None),
    ("vrmsink", || tr!("VRM-kjøler"), || tr!("Over spolene og effekttrinnene"), None),
    ("pads", || tr!("Termiske puter"), || tr!("Leder varme fra minnet og effekttrinnene"), None),
    ("xbracket", || tr!("Festekryss"), || tr!("Fjærstål, holder kjøleren mot GPU-en"), None),
    ("gpu", || tr!("GPU-brikke"), || tr!("TU104-klasse, 545 mm², 12 nm"), None),
    ("memory", || tr!("GDDR6-minne"), || tr!("8 × 1 GB, 256 bit, 14 Gbps"), None),
    ("chokes", || tr!("Spoler"), || tr!("Strømfaser: 8 for kjernen, 2 for minnet"), None),
    ("stages", || tr!("Effekttrinn"), || tr!("Én MOSFET-pakke per fase"), None),
    ("caps", || tr!("Polymerkondensatorer"), || tr!("Glatter spenningen fra fasene"), None),
    ("smd", || tr!("Små komponenter"), || tr!("Kondensatorer og motstander (0402 til 0805)"), None),
    ("ics", || tr!("Kontrollere"), || tr!("Spenningsregulering, BIOS og lys"), None),
    ("pcie", || tr!("PCIe x16-kontakt"), || tr!("Gullbelagte kontakter, 82 per side"), None),
    ("power", || tr!("Strømkontakter"), || tr!("8-pin og 6-pin, 12 V"), None),
    ("ports", || tr!("Utganger"), || tr!("3 × DisplayPort, HDMI og USB-C"), None),
    ("headers", || tr!("Pinnehoder"), || tr!("Vifter og lys"), None),
    ("pcb", || tr!("Kretskort"), || tr!("267 × 111 mm"), None),
    ("backcaps", || tr!("Kondensatorer bak GPU-en"), || tr!("Keramiske (MLCC)"), None),
    ("bracket", || tr!("Brakett"), || tr!("Stål, to spor"), None),
    ("backplate", || tr!("Bakplate"), || tr!("Aluminium, med vindu bak GPU-en"), None),
    ("inline", || tr!("Sikringer og målemotstander"), || tr!("I hver 12 V-inngang"), None),
    ("m-rotor", || tr!("Rotor"), || tr!("Viftehjulet, med ankerkoppen i stål"), None),
    ("m-magnet", || tr!("Magnetring"), || tr!("Permanentmagnet med vekslende poler"), None),
    ("m-coils", || tr!("Viklinger"), || tr!("Seks spoler i kobbertråd, to per fase"), None),
    ("m-stator", || tr!("Stator"), || tr!("Kjerne av laminert stål med seks poler"), None),
    ("m-pcb", || tr!("Driverkort"), || tr!("Styrer strømmen i de tre fasene"), None),
    ("m-base", || tr!("Motorfeste og lager"), || tr!("Holder akselen og statoren"), None),
];

pub fn group_index(id: &str) -> usize {
    GROUPS.iter().position(|g| g.0 == id).unwrap_or(0)
}

/// Materialet til en del (lineære farger, som skyggeleggeren venter).
#[derive(Clone, Copy)]
pub struct Mat {
    pub color: [f32; 3],
    pub rough: f32,
    pub metal: f32,
    pub map: Option<Tex>,
    pub alpha_test: f32,
    pub double: bool,
    pub holes: Option<[f32; 8]>,
    pub led: bool,
}

fn srgb(c: f64) -> f32 {
    (if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }) as f32
}

pub fn hex_lin(hex: &str) -> [f32; 3] {
    let n = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0);
    [srgb(((n >> 16) & 255) as f64 / 255.0), srgb(((n >> 8) & 255) as f64 / 255.0), srgb((n & 255) as f64 / 255.0)]
}

fn m(hex: &str, rough: f32, metal: f32) -> Mat {
    Mat { color: hex_lin(hex), rough, metal, map: None, alpha_test: 0.0, double: false, holes: None, led: false }
}
fn mt(tex: Tex, rough: f32, metal: f32) -> Mat {
    Mat { color: [1.0; 3], rough, metal, map: Some(tex), alpha_test: 0.0, double: false, holes: None, led: false }
}

pub struct Part {
    pub group: &'static str,
    pub layer: &'static str,
    pub mat: Mat,
    pub data: MeshData,
    pub cast: bool,
    /// Viftehjul 0 eller 1 (bygget rundt (0, 0), plasseres av visningen), ellers −1.
    pub rotor: i32,
    /// «near» eller «far» for lamellene (detaljert nær, stripet blokk på avstand).
    pub lod: Option<&'static str>,
}

pub struct Card {
    pub parts: Vec<Part>,
    pub led_pos: Vec<[f32; 3]>,
    pub bar_a: [f32; 3],
    pub bar_b: [f32; 3],
    pub fan_light: [[f32; 3]; 2],
    pub fan_centers: [[f32; 2]; 2],
    pub center: [f32; 3],
    /// Hvor langt lagene skilles, i forhold til `LAYERS`.
    pub spread: f32,
    /// Viftemotoren: ingen lysdioder og ikke noe gulv.
    pub motor: bool,
}

struct Opts {
    uv: Option<[f32; 2]>,
    cast: bool,
    rotor: i32,
    lod: Option<&'static str>,
}

impl Default for Opts {
    fn default() -> Self {
        Opts { uv: None, cast: true, rotor: -1, lod: None }
    }
}

fn t(x: f64, y: f64, z: f64) -> Mat4 {
    Mat4::from_translation(Vec3::new(x as f32, y as f32, z as f32))
}
fn rz(a: f64) -> Mat4 {
    Mat4::from_rotation_z(a as f32)
}

pub fn build() -> Card {
    let mut parts: Vec<Part> = Vec::new();
    let mut part = |group: &'static str, layer: &'static str, mat: Mat, opts: Opts, f: &mut dyn FnMut(&mut MeshBuilder)| {
        let mut b = MeshBuilder::new();
        if let Some(uv) = opts.uv {
            b.default_uv = uv;
        }
        f(&mut b);
        if b.count() == 0 {
            return;
        }
        parts.push(Part { group, layer, mat, data: b.build(), cast: opts.cast, rotor: opts.rotor, lod: opts.lod });
    };
    let o = Opts::default;
    let ou = |uv: [f32; 2]| Opts { uv: Some(uv), ..Opts::default() };
    let nocast = || Opts { cast: false, ..Opts::default() };

    // ---- Materialer ----
    let pcb_front = mt(Tex::PcbFront, 0.34, 0.0);
    let pcb_back = mt(Tex::PcbBack, 0.34, 0.0);
    let pcb_edge = m("#4a4733", 0.8, 0.0);
    let gold = m("#e4ae52", 0.3, 0.76);
    let tin = m("#c9cbcd", 0.35, 1.0);
    let mem_m = mt(Tex::Atlas, 0.55, 0.0);
    let die = mt(Tex::Atlas, 0.065, 0.78);
    let sub = mt(Tex::Atlas, 0.45, 0.0);
    let choke = mt(Tex::Atlas, 0.5, 0.3);
    let ps_m = mt(Tex::Atlas, 0.5, 0.0);
    let cap_m = mt(Tex::Atlas, 0.32, 0.76);
    let ic_m = mt(Tex::Atlas, 0.42, 0.0);
    let hdr_m = m("#d0cdc3", 0.64, 0.0);
    let hub_m = mt(Tex::Atlas, 0.5, 0.0);
    let bga = m("#08090a", 0.9, 0.0);
    let solder = m("#b9bcc0", 0.28, 1.0);
    let smd_cap = m("#8c7049", 0.5, 0.0);
    let smd_res = m("#141415", 0.5, 0.0);
    let plastic = m("#141518", 0.55, 0.0);
    let hole = m("#040404", 1.0, 0.0);
    let port_metal = m("#b3bac2", 0.33, 0.84);
    let bracket_m = Mat { alpha_test: 0.5, double: true, ..Mat { color: hex_lin("#b3b8be"), ..mt(Tex::Bracket, 0.36, 1.0) } };
    let bracket_edge = m("#9ea3a9", 0.4, 1.0);
    let backplate_m = Mat { alpha_test: 0.5, double: true, color: hex_lin("#525965"), ..mt(Tex::Backplate, 0.32, 0.77) };
    let backplate_edge = m("#3a3e44", 0.35, 0.7);
    let screw = m("#8e949b", 0.32, 1.0);
    let pad = m("#7d8996", 0.9, 0.0);
    let nickel = m("#d0cdc7", 0.16, 1.0);
    let midplate = m("#1d1f23", 0.5, 0.4);
    let alu = m("#c6cbd1", 0.34, 1.0);
    let fin_alu = m("#a1acb7", 0.39, 0.82);
    let fin_block = mt(Tex::FinStripe, 0.41, 0.74);
    let xbr = m("#17181b", 0.42, 0.5);
    let holes = [FANS[0].cx as f32, FANS[0].cy as f32, FAN.r_hole as f32, 1.0, FANS[1].cx as f32, FANS[1].cy as f32, FAN.r_hole as f32, 1.0];
    let shroud_m = Mat { double: true, holes: Some(holes), ..m("#20242a", 0.54, 0.14) };
    let skirt = Mat { double: true, ..m("#363d47", 0.42, 0.32) };
    let trim = m("#101114", 0.2, 0.0);
    let duct = Mat { double: true, ..m("#16171a", 0.7, 0.0) };
    let blade = Mat { double: true, ..m("#22272e", 0.48, 0.12) };
    let hub_side = m("#202328", 0.45, 0.0);
    let motor = m("#141518", 0.6, 0.0);
    let led_m = Mat { led: true, ..m("#30353c", 0.32, 0.0) };

    // ---- Kretskort ----
    let tex_uv = |x: f64, y: f64, back: bool| -> [f32; 2] {
        let u = ((x - PCB_TEX.x0) / (PCB_TEX.x1 - PCB_TEX.x0)) as f32;
        [if back { 1.0 - u } else { u }, ((y - PCB_TEX.y0) / (PCB_TEX.y1 - PCB_TEX.y0)) as f32]
    };
    let board = [[PCB.0, PCB.2, PCB.1, PCB.3], [FINGERS.tab_a.0, FINGERS.y0 + FINGER_BEVEL, FINGERS.tab_a.1, 0.0], [FINGERS.tab_b.0, FINGERS.y0 + FINGER_BEVEL, FINGERS.tab_b.1, 0.0]];
    part("pcb", "kretskort", pcb_front, o(), &mut |b| {
        for [x0, y0, x1, y1] in board {
            b.quad([x0, y0, 0.0], [x1, y0, 0.0], [x1, y1, 0.0], [x0, y1, 0.0], [0.0, 0.0, 1.0], Some([tex_uv(x0, y0, false), tex_uv(x1, y0, false), tex_uv(x1, y1, false), tex_uv(x0, y1, false)]));
        }
    });
    part("pcb", "kretskort", pcb_back, o(), &mut |b| {
        let z = -PCB_T;
        for [x0, y0, x1, y1] in board {
            b.quad([x1, y0, z], [x0, y0, z], [x0, y1, z], [x1, y1, z], [0.0, 0.0, -1.0], Some([tex_uv(x1, y0, true), tex_uv(x0, y0, true), tex_uv(x0, y1, true), tex_uv(x1, y1, true)]));
        }
    });
    part("pcb", "kretskort", pcb_edge, o(), &mut |b| {
        // Kun ytterkonturen: ingen vegg tvers gjennom roten av PCIe-tungene.
        let outline = pcb_outline();
        let inset = |y: f64| if y == FINGERS.y0 { FINGER_BEVEL_Z } else { 0.0 };
        for i in 0..outline.len() {
            let [x0, y0] = outline[i];
            let [x1, y1] = outline[(i + 1) % outline.len()];
            let len = (x1 - x0).hypot(y1 - y0);
            b.quad([x0, y0, -PCB_T + inset(y0)], [x1, y1, -PCB_T + inset(y1)], [x1, y1, -inset(y1)], [x0, y0, -inset(y0)], [(y1 - y0) / len, (x0 - x1) / len, 0.0], None);
        }
        for (x0, x1) in [FINGERS.tab_a, FINGERS.tab_b] {
            // Fas på begge sider av innføringskanten, uten gull på snittflaten.
            let y0 = FINGERS.y0;
            let y1 = y0 + FINGER_BEVEL;
            let len = FINGER_BEVEL.hypot(FINGER_BEVEL_Z);
            b.quad([x0 + FINGER_BEVEL, y0, -FINGER_BEVEL_Z], [x1 - FINGER_BEVEL, y0, -FINGER_BEVEL_Z], [x1, y1, 0.0], [x0, y1, 0.0], [0.0, -FINGER_BEVEL_Z / len, FINGER_BEVEL / len], None);
            b.quad([x0, y1, -PCB_T], [x1, y1, -PCB_T], [x1 - FINGER_BEVEL, y0, -PCB_T + FINGER_BEVEL_Z], [x0 + FINGER_BEVEL, y0, -PCB_T + FINGER_BEVEL_Z], [0.0, -FINGER_BEVEL_Z / len, -FINGER_BEVEL / len], None);
        }
    });
    part("pcie", "kretskort", gold, o(), &mut |b| {
        for x in finger_xs() {
            let [x0, y0, x1, y1] = finger_rect(x);
            // Små avfasede hjørner gir separate kontaktflater, ikke gullblokker.
            let tip = 0.12;
            let pad = [[x0 + tip, y0], [x1 - tip, y0], [x1, y0 + tip], [x1, y1], [x0, y1], [x0, y0 + tip]];
            b.extrude_convex(&pad, 0.0, 0.025, true, false, true);
            b.extrude_convex(&pad, -PCB_T - 0.025, -PCB_T, false, true, true);
        }
    });
    part("gpu", "kretskort", bga, o(), &mut |b| {
        b.boxs([GPU.cx, GPU.cy, 0.22], [GPU.sub - 2.0, GPU.sub - 2.0, 0.44]);
    });
    part("gpu", "kretskort", nickel, o(), &mut |b| {
        for side in [-1.0, 1.0] {
            b.boxs([GPU.cx + side * 17.3, GPU.cy, 1.87], [1.4, 34.0, 0.55]);
            b.boxs([GPU.cx, GPU.cy + side * 16.3, 1.87], [33.2, 1.4, 0.55]);
        }
    });
    for (terminal, mat) in [(false, smd_cap), (true, tin)] {
        part("gpu", "kretskort", mat, nocast(), &mut |b| {
            for (cx, cy, vertical) in package_caps() {
                let angle = if vertical { FRAC_PI_2 } else { 0.0 };
                b.with(t(cx, cy, 1.78) * rz(angle), |mesh| {
                    if terminal {
                        for side in [-0.41, 0.41] {
                            mesh.boxs([side, 0.0, 0.0], [0.2, 0.52, 0.38]);
                        }
                    } else {
                        mesh.boxs([0.0; 3], [0.63, 0.5, 0.36]);
                    }
                });
            }
        });
    }
    part("memory", "kretskort", bga, nocast(), &mut |b| {
        for chip in memory() {
            b.boxs([chip.x, chip.y, 0.15], [chip.w - 0.6, chip.h - 0.6, 0.3]);
        }
    });
    part("gpu", "kretskort", sub, ou(atlas_point("sub")), &mut |b| {
        b.rounded_box([GPU.cx, GPU.cy, 1.02], [GPU.sub, GPU.sub, 1.15], 0.3, 1, Some(atlas_uv("sub", 0.0)));
    });
    part("gpu", "kretskort", die, ou(atlas_point("die")), &mut |b| {
        b.rounded_box([GPU.cx, GPU.cy, 1.97], [GPU.die_w, GPU.die_h, 0.75], 0.12, 1, Some(atlas_uv("die", 2.0)));
    });
    part("memory", "kretskort", mem_m, ou(atlas_point("mem")), &mut |b| {
        for mm in memory() {
            let mx = t(mm.x, mm.y, 0.0) * if mm.r { rz(90.0 * DEG) } else { Mat4::IDENTITY };
            b.with(mx, |b| {
                b.rounded_box([0.0, 0.0, 0.85], [14.0, 12.0, 1.1], 0.25, 1, Some(atlas_uv("mem", 4.0)));
            });
        }
    });
    part("chokes", "kretskort", choke, ou(atlas_point("choke")), &mut |b| {
        for c in chokes() {
            b.rounded_box([c.0, c.1, 3.0], [10.6, 10.0, 6.0], 0.7, 2, Some(atlas_uv("choke", 6.0)));
        }
    });
    part("chokes", "kretskort", tin, o(), &mut |b| {
        for c in chokes() {
            b.boxs([c.0 - 5.42, c.1, 1.1], [0.3, 6.4, 2.2]);
            b.boxs([c.0 + 5.42, c.1, 1.1], [0.3, 6.4, 2.2]);
        }
    });
    part("chokes", "kretskort", solder, nocast(), &mut |b| {
        for c in chokes() {
            for side in [-1.0, 1.0] {
                b.fillet([c.0 + side * 5.56, c.1, 0.0], [side, 0.0], 6.6, 0.48, 0.95, 1.0);
            }
        }
    });
    part("stages", "kretskort", ps_m, ou(atlas_point("ps")), &mut |b| {
        for p in powerstages() {
            b.bx([p.0, p.1, 0.5], [5.0, 6.0, 0.95], BoxUv { pz: Some(atlas_uv("ps", 4.0)), skip: &[] });
        }
    });
    part("stages", "kretskort", tin, nocast(), &mut |b| {
        for (cx, cy) in powerstages() {
            for side in [-2.62, 2.62] {
                for index in 0..8 {
                    b.boxs([cx + side, cy + (f64::from(index) - 3.5) * 0.67, 0.15], [0.46, 0.34, 0.3]);
                    b.fillet([cx + side * 1.088, cy + (f64::from(index) - 3.5) * 0.67, 0.0], [side.signum(), 0.0], 0.34, 0.3, 0.24, 1.0);
                }
            }
        }
    });
    part("caps", "kretskort", tin, nocast(), &mut |b| {
        for (cx, cy, radius, height) in caps() {
            b.tube(cx, cy, radius + 0.05, radius - 0.34, height - 0.38, height + 0.1, 28);
        }
    });
    let cu = atlas_uv("cap", 0.0);
    part("caps", "kretskort", cap_m, ou([cu[0] + 0.004, cu[1] + 0.06]), &mut |b| {
        for c in caps() {
            b.cylinder(c.0, c.1, c.2, 0.45, c.3, 28, (false, true), Some(atlas_uv("cap", 2.0)), None);
        }
    });
    part("caps", "kretskort", plastic, o(), &mut |b| {
        for c in caps() {
            b.boxs([c.0, c.1, 0.22], [6.6, 6.6, 0.44]);
        }
    });
    part("ics", "kretskort", ic_m, ou(atlas_point("ic0")), &mut |b| {
        for (i, ic) in ICS.iter().enumerate() {
            b.rounded_box([ic.x, ic.y, 0.49], [ic.w, ic.h, 0.9], 0.12, 1, Some(atlas_uv(&format!("ic{i}"), 3.0)));
        }
        let (x, y, s) = AUX_COIL;
        b.rounded_box([x, y, 1.2], [s, s, 2.3], 0.45, 2, Some(atlas_uv("aux", 3.0)));
    });
    part("ics", "kretskort", tin, nocast(), &mut |b| {
        for ic in &ICS {
            for (dx, dy, vertical) in super::pcbtex::ic_pins(ic) {
                let (x, y) = (ic.x + dx, ic.y + dy);
                let dir = if vertical { [0.0, dy.signum()] } else { [dx.signum(), 0.0] };
                if ic.reference == "U12" {
                    // SOIC: bøyde bein utenfor kapslingen.
                    b.boxs([x, ic.y + dir[1] * (ic.h / 2.0 + 0.15), 0.5], [0.42, 0.34, 0.14]);
                    b.boxs([x, ic.y + dir[1] * (ic.h / 2.0 + 0.33), 0.3], [0.42, 0.14, 0.5]);
                    b.boxs([x, ic.y + dir[1] * (ic.h / 2.0 + 0.6), 0.09], [0.42, 0.6, 0.14]);
                } else {
                    b.boxs([x - dir[0] * 0.1, y - dir[1] * 0.1, 0.1], if vertical { [0.24, 0.3, 0.2] } else { [0.3, 0.24, 0.2] });
                    b.fillet([x + dir[0] * 0.05, y + dir[1] * 0.05, 0.0], dir, 0.24, 0.26, 0.2, 1.0);
                }
            }
        }
        let (x, y, s) = AUX_COIL;
        for side in [-1.0, 1.0] {
            b.boxs([x + side * s / 2.0, y, 0.35], [0.12, 3.0, 0.7]);
            b.fillet([x + side * (s / 2.0 + 0.06), y, 0.0], [side, 0.0], 3.2, 0.3, 0.5, 1.0);
        }
        // Krystallen: metallokk på en keramisk sokkel.
        let (x, y, w, h) = CRYSTAL;
        for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            b.boxs([x + sx * 1.1, y + sy * 0.8, 0.12], [1.1, 0.95, 0.2]);
        }
        let _ = (w, h);
    });
    part("ics", "kretskort", mt(Tex::Atlas, 0.28, 0.85), ou(atlas_point("xtal")), &mut |b| {
        let (x, y, w, h) = CRYSTAL;
        b.rounded_box([x, y, 0.56], [w - 0.3, h - 0.3, 0.42], 0.15, 1, Some(atlas_uv("xtal", 3.0)));
    });
    part("ics", "kretskort", m("#c9c3ae", 0.7, 0.0), nocast(), &mut |b| {
        let (x, y, w, h) = CRYSTAL;
        b.boxs([x, y, 0.26], [w, h, 0.34]);
    });
    // Sikringer og målemotstander i 12 V-inngangene.
    for (fuse, tex, rough) in [(true, "fuse", 0.55), (false, "shunt", 0.4)] {
        part("inline", "kretskort", mt(Tex::Atlas, rough, 0.0), ou(atlas_point(tex)), &mut |b| {
            for i in INLINE.iter().filter(|i| i.fuse == fuse) {
                let t = if fuse { 1.4 } else { 0.8 };
                b.bx([i.x, i.y, t / 2.0 + 0.05], [i.w - 0.1, i.h * 0.66, t], BoxUv { pz: Some(atlas_uv(tex, 3.0)), skip: &[] });
            }
        });
    }
    part("inline", "kretskort", tin, nocast(), &mut |b| {
        for i in &INLINE {
            let t = if i.fuse { 1.42 } else { 0.84 };
            for side in [-1.0, 1.0] {
                b.boxs([i.x, i.y + side * i.h * 0.415, t / 2.0 + 0.04], [i.w, i.h * 0.17, t + 0.04]);
                b.fillet([i.x, i.y + side * i.h / 2.0, 0.0], [0.0, side], i.w, 0.55, t * 0.62, 1.0);
            }
        }
    });
    part("headers", "kretskort", hdr_m, o(), &mut |b| {
        for header in &HEADERS {
            b.boxs([header.x, header.y, 0.4], [header.w, header.h, 0.8]);
            for side in [-1.0, 1.0] {
                b.boxs([header.x, header.y + side * 1.35, 2.0], [header.w, 0.5, 2.4]);
                b.boxs([header.x + side * 3.95, header.y, 2.0], [0.5, 2.2, 2.4]);
            }
        }
    });
    part("headers", "kretskort", gold, nocast(), &mut |b| {
        for header in &HEADERS {
            for offset in [-2.7, -0.9, 0.9, 2.7] {
                b.boxs([header.x + offset, header.y, 2.15], [0.55, 0.55, 2.7]);
            }
        }
    });
    part("pcb", "kretskort", gold, nocast(), &mut |b| {
        for (cx, cy, _) in TEST_PADS {
            b.cylinder(cx, cy, 1.1, 0.0, 0.05, 16, (false, true), None, None);
        }
    });
    // Små komponenter: kropp og tinnender.
    let smd = small_parts();
    for (res, mat) in [(false, smd_cap), (true, smd_res)] {
        part("smd", "kretskort", mat, nocast(), &mut |b| {
            for p in smd.iter().filter(|p| p.res == res) {
                let along = p.w > p.h;
                b.boxs([p.x, p.y, p.t / 2.0], if along { [p.w * 0.62, p.h, p.t] } else { [p.w, p.h * 0.62, p.t] });
            }
        });
    }
    let ends = |b: &mut MeshBuilder, p: &Smd, back: bool| {
        let along = p.w > p.h;
        let (length, width) = if along { (p.w, p.h) } else { (p.h, p.w) };
        let e = length * 0.2;
        let (z, sz) = if back { (-PCB_T - p.t / 2.0, -1.0) } else { (p.t / 2.0, 1.0) };
        for s in [-1.0, 1.0] {
            let c = s * (length / 2.0 - e / 2.0);
            let (cx, cy, size, dir) = if along { (p.x + c, p.y, [e, width + 0.03, p.t + 0.03], [s, 0.0]) } else { (p.x, p.y + c, [width + 0.03, e, p.t + 0.03], [0.0, s]) };
            b.bx([cx, cy, z], size, BoxUv { skip: if back { &["pz"] } else { &["nz"] }, ..Default::default() });
            b.fillet([p.x + dir[0] * length / 2.0, p.y + dir[1] * length / 2.0, if back { -PCB_T } else { 0.0 }], dir, width, 0.14 + length * 0.03, p.t * 0.72, sz);
        }
    };
    part("smd", "kretskort", solder, nocast(), &mut |b| {
        smd.iter().for_each(|p| ends(b, p, false));
    });
    let back = back_caps();
    part("backcaps", "kretskort", smd_cap, nocast(), &mut |b| {
        for p in &back {
            b.boxs([p.x, p.y, -PCB_T - p.t / 2.0], [p.w * 0.62, p.h, p.t]);
        }
    });
    part("backcaps", "kretskort", solder, nocast(), &mut |b| {
        back.iter().for_each(|p| ends(b, p, true));
    });
    // Loddede bein på baksiden: små kjegler rundt hvert gjennomhull.
    let joint = |b: &mut MeshBuilder, x: f64, y: f64, r: f64| {
        b.with(t(x, y, -PCB_T) * Mat4::from_rotation_x(PI as f32), |b| {
            b.cylinder(0.0, 0.0, r, 0.0, r * 0.5, 14, (false, false), None, Some(r * 0.42));
            b.cylinder(0.0, 0.0, r * 0.42, r * 0.5, r * 1.05, 10, (false, true), None, Some(r * 0.3));
        });
    };
    part("power", "kretskort", solder, nocast(), &mut |b| {
        for p in &POWER {
            let cols = p.pins / 2;
            let pitch = (p.x1 - p.x0 - 0.9) / cols as f64;
            for i in 0..cols {
                for y in [101.0, 105.5] {
                    joint(b, p.x0 + 0.45 + pitch * (i as f64 + 0.5), y, 1.15);
                }
            }
        }
    });
    part("headers", "kretskort", solder, nocast(), &mut |b| {
        for header in &HEADERS {
            for offset in [-2.7, -0.9, 0.9, 2.7] {
                joint(b, header.x + offset, header.y, 0.62);
            }
        }
    });
    part("ports", "kretskort", solder, nocast(), &mut |b| {
        for p in &PORTS {
            for side in [-1.0, 1.0] {
                for x in [3.0, 11.0] {
                    joint(b, x, (p.y0 + p.y1) / 2.0 + side * ((p.y1 - p.y0) / 2.0 - 1.2), 0.8);
                }
            }
        }
    });
    // Strømkontakter.
    part("power", "kretskort", plastic, o(), &mut |b| {
        for p in &POWER {
            let cx = (p.x0 + p.x1) / 2.0;
            let depth = 4.0;
            b.rounded_box([cx, (p.y0 + p.y1 - depth) / 2.0, p.z1 / 2.0], [p.x1 - p.x0, p.y1 - p.y0 - depth, p.z1], 0.6, 1, None);
            let socket = p.y1 - depth / 2.0;
            for level in [0.34, p.z1 / 2.0, p.z1 - 0.34] {
                b.boxs([cx, socket, level], [p.x1 - p.x0, depth, 0.68]);
            }
            let count = p.pins / 2;
            for index in 0..=count {
                let pos = p.x0 + 0.45 + index as f64 * (p.x1 - p.x0 - 0.9) / count as f64;
                b.boxs([pos, socket, p.z1 / 2.0], [0.9, depth, p.z1 - 1.36]);
            }
            b.boxs([(p.x0 + p.x1) / 2.0, p.y1 - 4.2, p.z1 + 0.7], [4.2, 6.4, 1.4]);
            b.boxs([(p.x0 + p.x1) / 2.0, p.y1 - 1.0, p.z1 + 1.3], [4.2, 1.6, 1.0]);
        }
    });
    part("power", "kretskort", tin, nocast(), &mut |b| {
        for p in &POWER {
            let cols = p.pins / 2;
            let pitch = (p.x1 - p.x0 - 0.9) / cols as f64;
            for i in 0..cols {
                let cx = p.x0 + 0.45 + pitch * (i as f64 + 0.5);
                for j in 0..2 {
                    b.boxs([cx, p.y1 - 2.7, 2.45 + j as f64 * 4.9], [1.0, 2.8, 1.0]);
                }
            }
        }
    });
    // Utganger.
    part("ports", "kretskort", port_metal, o(), &mut |b| {
        for p in &PORTS {
            b.rounded_box([5.5, (p.y0 + p.y1) / 2.0, (p.z0 + p.z1) / 2.0], [17.0, p.y1 - p.y0, p.z1 - p.z0], p.r.min(1.1), 1, None);
        }
    });
    part("ports", "kretskort", hole, nocast(), &mut |b| {
        for p in &PORTS {
            let ins = 0.55;
            let x = -3.03;
            b.quad([x, p.y0 + ins, p.z1 - ins], [x, p.y1 - ins, p.z1 - ins], [x, p.y1 - ins, p.z0 + ins], [x, p.y0 + ins, p.z0 + ins], [-1.0, 0.0, 0.0], None);
            for offset in [-0.22, 0.22] {
                let cy = (p.y0 + p.y1) / 2.0 + offset * (p.y1 - p.y0);
                b.rounded_box([5.5, cy, p.z1 + 0.04], [4.0, 1.35, 0.08], 0.4, 2, None);
            }
        }
    });
    part("ports", "kretskort", gold, nocast(), &mut |b| {
        for port in &PORTS {
            let count = if port.label == "USB-C" { 12 } else { 19 };
            let pitch = (port.y1 - port.y0 - 3.0) / f64::from(count);
            for index in 0..count {
                let cy = port.y0 + 1.5 + (f64::from(index) + 0.5) * pitch;
                b.boxs([-3.09, cy, (port.z0 + port.z1) / 2.0], [0.11, pitch * 0.55, 0.45]);
            }
        }
    });

    // ---- Brakett ----
    let br = &BRACKET;
    part("bracket", "brakett", bracket_m, o(), &mut |b| {
        let uv = |y: f64, z: f64| bracket_uv(y, z);
        b.quad([br.x1, br.y0, br.z0], [br.x1, br.y0, br.z1], [br.x1, br.y1, br.z1], [br.x1, br.y1, br.z0], [1.0, 0.0, 0.0], Some([uv(br.y0, br.z0), uv(br.y0, br.z1), uv(br.y1, br.z1), uv(br.y1, br.z0)]));
        b.quad([br.x0, br.y0, br.z1], [br.x0, br.y0, br.z0], [br.x0, br.y1, br.z0], [br.x0, br.y1, br.z1], [-1.0, 0.0, 0.0], Some([uv(br.y0, br.z1), uv(br.y0, br.z0), uv(br.y1, br.z0), uv(br.y1, br.z1)]));
    });
    part("bracket", "brakett", bracket_edge, o(), &mut |b| {
        b.bx([(br.x0 + br.x1) / 2.0, (br.y0 + br.y1) / 2.0, (br.z0 + br.z1) / 2.0], [br.x1 - br.x0, br.y1 - br.y0, br.z1 - br.z0], BoxUv { skip: &["px", "nx"], ..Default::default() });
        b.boxs([(br.x0 + 10.5) / 2.0, br.y1 - 0.4, (br.z0 + br.z1) / 2.0], [10.5 - br.x0, 0.8, br.z1 - br.z0]);
        b.boxs([(br.x0 + br.x1) / 2.0, br.y0 - 6.0, 2.8], [br.x1 - br.x0, 12.0, 7.5]);
    });

    // ---- Bakplate ----
    let bp = &BACKPLATE;
    part("backplate", "bakplate", backplate_m, o(), &mut |b| {
        let uv = |x: f64, y: f64| backplate_uv(x, y);
        b.quad([bp.x1, bp.y0, bp.z0], [bp.x0, bp.y0, bp.z0], [bp.x0, bp.y1, bp.z0], [bp.x1, bp.y1, bp.z0], [0.0, 0.0, -1.0], Some([uv(bp.x1, bp.y0), uv(bp.x0, bp.y0), uv(bp.x0, bp.y1), uv(bp.x1, bp.y1)]));
        b.quad([bp.x0, bp.y0, bp.z1], [bp.x1, bp.y0, bp.z1], [bp.x1, bp.y1, bp.z1], [bp.x0, bp.y1, bp.z1], [0.0, 0.0, 1.0], Some([uv(bp.x0, bp.y0), uv(bp.x1, bp.y0), uv(bp.x1, bp.y1), uv(bp.x0, bp.y1)]));
    });
    part("backplate", "bakplate", backplate_edge, o(), &mut |b| {
        let zc = (bp.z0 + bp.z1) / 2.0;
        let dz = bp.z1 - bp.z0;
        b.bx([(bp.x0 + bp.x1) / 2.0, (bp.y0 + bp.y1) / 2.0, zc], [bp.x1 - bp.x0, bp.y1 - bp.y0, dz], BoxUv { skip: &["pz", "nz"], ..Default::default() });
        let w = &bp.win;
        b.bx([(w.x0 + w.x1) / 2.0, w.y0 + 0.01, zc], [w.x1 - w.x0 - 6.0, 0.02, dz], BoxUv { skip: &["ny", "pz", "nz", "px", "nx"], ..Default::default() });
        b.bx([(w.x0 + w.x1) / 2.0, w.y1 - 0.01, zc], [w.x1 - w.x0 - 6.0, 0.02, dz], BoxUv { skip: &["py", "pz", "nz", "px", "nx"], ..Default::default() });
        b.bx([w.x0 + 0.01, (w.y0 + w.y1) / 2.0, zc], [0.02, w.y1 - w.y0 - 6.0, dz], BoxUv { skip: &["nx", "pz", "nz", "py", "ny"], ..Default::default() });
        b.bx([w.x1 - 0.01, (w.y0 + w.y1) / 2.0, zc], [0.02, w.y1 - w.y0 - 6.0, dz], BoxUv { skip: &["px", "pz", "nz", "py", "ny"], ..Default::default() });
    });
    part("backplate", "bakplate", screw, o(), &mut |b| {
        for (x, y) in [(6.0, 6.0), (6.0, 105.0), (154.0, 6.0), (154.0, 105.0), (264.0, 6.0), (264.0, 105.0)] {
            b.cylinder(x, y, 2.3, bp.z0 - 0.9, bp.z0, 20, (false, true), None, None);
        }
    });

    // ---- Festekryss ----
    let xz0 = -PCB_T - 0.85;
    part("xbracket", "kryss", xbr, o(), &mut |b| {
        for a in [45.0, 135.0] {
            b.with(t(GPU.cx, GPU.cy, xz0 + 0.4) * rz(a * DEG), |b| {
                b.rounded_box([0.0, 0.0, 0.0], [80.0, 7.0, 0.8], 0.3, 1, None);
            });
        }
        b.cylinder(GPU.cx, GPU.cy, 10.0, xz0, xz0 + 0.8, 36, (true, true), None, None);
    });
    part("xbracket", "kryss", screw, o(), &mut |b| {
        for (x, y) in HOLES.iter().take(4) {
            b.cylinder(*x, *y, 2.7, xz0 - 1.2, xz0, 24, (true, false), None, None);
            b.boxs([*x, *y, xz0 - 1.21], [3.2, 0.7, 0.04]);
            b.boxs([*x, *y, xz0 - 1.21], [0.7, 3.2, 0.04]);
        }
    });

    // ---- Kjøler ----
    part("plate", "kjoler", nickel, o(), &mut |b| {
        let p = &PLATE;
        b.rounded_box([(p.x0 + p.x1) / 2.0, (p.y0 + p.y1) / 2.0, (p.z0 + p.z1) / 2.0], [p.x1 - p.x0, p.y1 - p.y0, p.z1 - p.z0], 0.9, 2, None);
    });
    part("pads", "kjoler", pad, o(), &mut |b| {
        for mm in memory() {
            b.boxs([mm.x, mm.y, 2.0], [mm.w + 0.6, mm.h + 0.6, 1.2]);
        }
        for p in powerstages() {
            b.boxs([p.0, p.1, 1.7], [5.6, 6.4, 1.4]);
        }
        for c in chokes() {
            b.boxs([c.0, c.1, 6.45], [10.2, 9.6, 0.9]);
        }
    });
    part("midplate", "kjoler", midplate, o(), &mut |b| {
        let z = 3.3;
        b.rounded_box([74.0, 59.0, z], [32.0, 94.0, 1.4], 0.6, 1, None);
        b.rounded_box([148.0, 59.0, z], [32.0, 94.0, 1.4], 0.6, 1, None);
        b.rounded_box([112.0, 95.0, z], [42.0, 22.0, 1.4], 0.6, 1, None);
        b.rounded_box([112.0, 28.0, z], [42.0, 22.0, 1.4], 0.6, 1, None);
    });
    part("vrmsink", "kjoler", alu, o(), &mut |b| {
        let v = &VRM;
        b.rounded_box([(v.x0 + v.x1) / 2.0, (v.y0 + v.y1) / 2.0, (v.z0 + v.z1) / 2.0], [v.x1 - v.x0, v.y1 - v.y0, v.z1 - v.z0], 0.8, 1, None);
        b.rounded_box([192.5, (v.y0 + v.y1) / 2.0, 6.0], [8.0, v.y1 - v.y0, 7.2], 0.8, 1, None);
        b.rounded_box([44.0, 86.5, 8.25], [12.0, 24.0, 2.7], 0.8, 1, None);
        b.rounded_box([33.6, 86.5, 6.0], [9.6, 24.0, 7.2], 0.8, 1, None);
    });
    let f = &FINS;
    let banks = [(f.x0, 94.0), (102.0, 191.0), (199.0, f.x1)];
    part("fins", "kjoler", fin_block, Opts { lod: Some("far"), ..Opts::default() }, &mut |b| {
        let uvx = |x: f64| ((x - f.x0) / f.pitch) as f32;
        let (y0, y1, z0, z1) = (f.y0, f.y1, f.z0, f.z1);
        let end = [0.06f32, 0.5];
        let side = |a: f64, c: f64| Some([[uvx(a), 0.0], [uvx(c), 0.0], [uvx(c), 1.0], [uvx(a), 1.0]]);
        for (x0, x1) in banks {
            b.quad([x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1], [0.0, 0.0, 1.0], side(x0, x1));
            b.quad([x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [0.0, 0.0, -1.0], side(x1, x0));
            b.quad([x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0], [0.0, 1.0, 0.0], side(x0, x1));
            b.quad([x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1], [0.0, -1.0, 0.0], side(x0, x1));
            b.quad([x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [1.0, 0.0, 0.0], Some([end; 4]));
            b.quad([x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0], [-1.0, 0.0, 0.0], Some([end; 4]));
        }
    });
    part("fins", "kjoler", fin_alu, Opts { lod: Some("near"), ..Opts::default() }, &mut |b| {
        for (start, stop) in banks {
            let count = ((stop - start) / f.pitch).round();
            for index in 0..=count as usize {
                let cx = start + (stop - start) * index as f64 / count;
                let end = index == 0 || index == count as usize;
                b.boxs([cx, (f.y0 + f.y1) / 2.0, (f.z0 + f.z1) / 2.0], [if end { 0.8 } else { f.t }, f.y1 - f.y0, f.z1 - f.z0]);
            }
        }
    });
    part("fins", "kjoler", alu, o(), &mut |b| {
        b.boxs([(f.x0 + f.x1) / 2.0, f.y1 - 0.3, f.z1 - 0.2], [f.x1 - f.x0, 0.6, 0.4]);
        b.boxs([(f.x0 + f.x1) / 2.0, f.y0 + 0.3, f.z1 - 0.2], [f.x1 - f.x0, 0.6, 0.4]);
    });
    part("pipes", "kjoler", nickel, o(), &mut |b| {
        let ry = Mat4::from_rotation_y(FRAC_PI_2 as f32);
        let run = |b: &mut MeshBuilder, y: f64, z: f64, xa: f64, xb: f64| {
            b.with(ry, |b| {
                b.cylinder(-z, y, 3.0, xa, xb, 20, (false, false), None, None);
            });
        };
        let cap = |b: &mut MeshBuilder, y: f64, z: f64, x: f64, dir: f64| {
            b.with(t(x, y, z) * Mat4::from_rotation_y((dir * FRAC_PI_2) as f32), |b| {
                b.cylinder(0.0, 0.0, 3.0, 0.0, 0.6, 20, (false, true), None, Some(2.2));
            });
        };
        for (y, left) in PIPES {
            if left {
                let xl = 12.0;
                run(b, y, 11.0, xl, 282.0);
                run(b, y, 27.0, xl, xl + 112.0);
                b.torus_arc([xl, y, 19.0], 8.0, 3.0, FRAC_PI_2, 3.0 * FRAC_PI_2, 14, 18);
                cap(b, y, 11.0, 282.0, 1.0);
                cap(b, y, 27.0, xl + 112.0, 1.0);
            } else {
                let xr = 282.0;
                run(b, y, 11.0, 12.0, xr);
                run(b, y, 27.0, xr - 112.0, xr);
                b.torus_arc([xr, y, 19.0], 8.0, 3.0, -FRAC_PI_2, FRAC_PI_2, 14, 18);
                cap(b, y, 11.0, 12.0, -1.0);
                cap(b, y, 27.0, xr - 112.0, -1.0);
            }
        }
    });

    // ---- Deksel ----
    let s = &SHROUD;
    let a_pts = [[s.x0, 15.0], [15.0, s.y0], [s.x1 - 13.0, s.y0], [s.x1, 15.0], [s.x1, s.y1 - 10.0], [s.x1 - 5.0, s.y1 - 5.0], [s.x0 + 5.0, s.y1 - 5.0], [s.x0, s.y1 - 10.0]];
    let b_pts = [[s.x0, 15.0], [15.0, s.y0], [s.x1 - 13.0, s.y0], [s.x1, 15.0], [s.x1, s.y1 - 5.0], [s.x1 - 5.0, s.y1], [s.x0 + 5.0, s.y1], [s.x0, s.y1 - 5.0]];
    part("shroud", "deksel", shroud_m, o(), &mut |b| {
        b.extrude_convex(&a_pts, s.z_front - 2.0, s.z_front, true, true, false);
    });
    part("shroud", "deksel", skirt, o(), &mut |b| {
        let loft = |b: &mut MeshBuilder, p: &[[f64; 2]], za: f64, q: &[[f64; 2]], zb: f64| {
            for i in 0..p.len() {
                let j = (i + 1) % p.len();
                let a = [p[i][0], p[i][1], za];
                let c = [p[j][0], p[j][1], za];
                let d = [q[j][0], q[j][1], zb];
                let e = [q[i][0], q[i][1], zb];
                let u = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                let v = [e[0] - a[0], e[1] - a[1], e[2] - a[2]];
                let mut n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
                let out = [u[1], -u[0], 0.0];
                if n[0] * out[0] + n[1] * out[1] + n[2] * out[2] + n[2] * 0.001 < 0.0 {
                    n = [-n[0], -n[1], -n[2]];
                }
                let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-9);
                n = [n[0] / l, n[1] / l, n[2] / l];
                let ia = b.vert(a, n, None);
                let ic = b.vert(c, n, None);
                let id = b.vert(d, n, None);
                let ie = b.vert(e, n, None);
                b.add_quad_oriented(ia, ic, id, ie);
            }
        };
        loft(b, &a_pts, s.z_front, &b_pts, s.z_chamfer);
        loft(b, &b_pts, s.z_chamfer, &b_pts, s.z_back);
        for fp in &FANS {
            let seg = 72;
            let base = b.count();
            for i in 0..=seg {
                let a = i as f64 / seg as f64 * std::f64::consts::TAU;
                let n = [-a.cos(), -a.sin(), 0.0];
                b.vert([fp.cx + a.cos() * FAN.r_hole, fp.cy + a.sin() * FAN.r_hole, s.z_front - 2.0], n, None);
                b.vert([fp.cx + a.cos() * FAN.r_hole, fp.cy + a.sin() * FAN.r_hole, s.z_front], n, None);
            }
            for i in 0..seg as u32 {
                let a = base + i * 2;
                b.add_quad_oriented(a, a + 2, a + 3, a + 1);
            }
        }
    });
    part("shroud", "deksel", duct, o(), &mut |b| {
        for fp in &FANS {
            b.tube(fp.cx, fp.cy, FAN.r_hole + 1.4, FAN.r_hole, 34.5, s.z_front - 2.0, 72);
        }
    });
    part("shroud", "deksel", trim, o(), &mut |b| {
        let (z0, z1) = (s.z_front, s.z_front + 0.8);
        b.extrude_convex(&[[134.4, 14.2], [150.9, 14.2], [156.7, 97.1], [140.2, 97.1]], z0, z1, true, true, true);
        b.extrude_convex(&[[279.4, 15.4], [288.2, 25.2], [288.2, 81.3], [279.4, 91.0]], z0, z1, true, true, true);
        b.extrude_convex(&[[6.9, 20.3], [13.7, 14.2], [13.7, 98.4], [6.9, 91.0]], z0, z1, true, true, true);
        for fan in FANS {
            b.tube(fan.cx, fan.cy, RING_R1 + 0.65, RING_R0 - 0.65, z0 - 0.2, z0 + 0.12, 96);
        }
    });
    let fasteners = [(22.0, 20.0), (22.0, 94.0), (142.0, 21.0), (149.5, 90.0), (272.0, 20.0), (272.0, 94.0)];
    part("shroud", "deksel", screw, nocast(), &mut |b| {
        for (cx, cy) in fasteners {
            b.cylinder(cx, cy, 1.85, s.z_front, s.z_front + 1.05, 16, (false, true), None, Some(1.55));
        }
    });
    part("shroud", "deksel", hole, nocast(), &mut |b| {
        for (cx, cy) in fasteners {
            b.cylinder(cx, cy, 0.85, s.z_front + 1.05, s.z_front + 1.1, 6, (false, true), None, None);
        }
    });
    part("shroud", "deksel", backplate_edge, o(), &mut |b| {
        for side in [-1.0, 1.0] {
            for index in 0..12 {
                let cy = 28.0 + f64::from(index) * 5.0;
                let cx = 145.5 + (cy - 56.0) * 0.07;
                for (mid, width) in [(cx + side * 4.0, 6.0), (147.0 + side * 136.5, 5.5)] {
                    b.with(t(mid, cy, s.z_front + 1.0) * rz(side * 0.31), |mesh| {
                        mesh.boxs([0.0; 3], [width, 1.05, 0.6]);
                    });
                }
            }
        }
    });

    // ---- Lysdiodene ----
    let mut led_pos: Vec<[f32; 3]> = Vec::with_capacity(56);
    let sq = FRAC_1_SQRT_2;
    part("bar", "deksel", led_m, o(), &mut |b| {
        let seg_w = (BAR_X1 - BAR_X0) / BAR_LEDS as f64;
        for i in 0..BAR_LEDS {
            b.led_index = i as f32;
            let cx = BAR_X0 + (i as f64 + 0.5) * seg_w;
            let cy = s.y1 - 2.5;
            let cz = s.z_front - 2.5;
            b.with(t(cx, cy, cz) * Mat4::from_rotation_x((-45.0 * DEG) as f32), |b| {
                b.rounded_box([0.0, 0.0, 0.25], [seg_w - 1.6, 2.9, 0.7], 0.3, 1, None);
            });
            led_pos.push([cx as f32, (cy + 0.5 * sq) as f32, (cz + 0.5 * sq) as f32]);
        }
    });
    let rings = ring_leds();
    for (fi, fp) in FANS.iter().enumerate() {
        part(if fi == 1 { "ring2" } else { "ring1" }, "deksel", led_m, o(), &mut |b| {
            for (i, l) in rings.iter().filter(|l| l.fan == fi).enumerate() {
                b.led_index = (20 + fi * 18 + i) as f32;
                b.arc_strip(fp.cx, fp.cy, RING_R0, RING_R1, l.a0, l.a1, s.z_front - 0.1, s.z_front + 0.55, 6);
                let am = (l.a0 + l.a1) / 2.0;
                let rm = (RING_R0 + RING_R1) / 2.0;
                led_pos.push([(fp.cx + am.cos() * rm) as f32, (fp.cy + am.sin() * rm) as f32, (s.z_front + 0.7) as f32]);
            }
        });
    }

    // ---- Vifter ----
    for (fi, fp) in FANS.iter().enumerate() {
        let g = if fi == 1 { "fan2" } else { "fan1" };
        let rot = Opts { cast: false, rotor: fi as i32, ..Opts::default() };
        part(g, "vifter", blade, rot, &mut |b| {
            for k in 0..FAN.blades {
                let phi = k as f64 / FAN.blades as f64 * std::f64::consts::TAU;
                b.grid(8, 7, |u, v| {
                    let r = FAN.r_hub - 0.8 + (FAN.r_rotor - FAN.r_hub + 0.8) * v;
                    let width = 0.5 + 0.12 * v;
                    let sweep = -0.42 * v * v;
                    let th = phi + sweep + (u - 0.5) * width;
                    let pitch = 9.2 - 3.6 * v;
                    let camber = 1.1 * (u * PI).sin() * (1.0 - 0.3 * v);
                    let z = FAN.z_mid - (u - 0.5) * pitch + camber;
                    [th.cos() * r, th.sin() * r, z]
                });
            }
        });
        part(g, "vifter", hub_side, Opts { cast: false, rotor: fi as i32, ..Opts::default() }, &mut |b| {
            b.cylinder(0.0, 0.0, FAN.r_hub, 35.5, 45.0, 40, (false, false), None, None);
        });
        part(g, "vifter", hub_m, Opts { cast: false, rotor: fi as i32, uv: Some(atlas_point("hub")), ..Opts::default() }, &mut |b| {
            b.cylinder(0.0, 0.0, FAN.r_hub, 45.0, 45.3, 40, (false, false), None, Some(FAN.r_hub - 0.6));
            b.disc(0.0, 0.0, FAN.r_hub - 0.6, 45.3, 1.0, 40, Some(atlas_uv("hub", 4.0)), 0.0);
        });
        part(g, "vifter", motor, o(), &mut |b| {
            b.cylinder(fp.cx, fp.cy, 14.0, 31.5, 35.6, 32, (true, false), None, None);
            for a in [100.0, 220.0, 340.0] {
                b.with(t(fp.cx, fp.cy, 33.0) * rz(a * DEG), |b| {
                    b.boxs([30.5, 0.0, 0.0], [33.0, 3.2, 2.0]);
                });
            }
        });
    }

    let f32v = |v: [f64; 3]| [v[0] as f32, v[1] as f32, v[2] as f32];
    Card {
        parts,
        led_pos,
        bar_a: f32v([BAR_X0 + 6.0, s.y1 + 1.5, s.z_front + 4.0]),
        bar_b: f32v([BAR_X1 - 6.0, s.y1 + 1.5, s.z_front + 4.0]),
        fan_light: [f32v([FANS[0].cx, FANS[0].cy, s.z_front + 7.0]), f32v([FANS[1].cx, FANS[1].cy, s.z_front + 7.0])],
        fan_centers: [[FANS[0].cx as f32, FANS[0].cy as f32], [FANS[1].cx as f32, FANS[1].cy as f32]],
        center: [((s.x0 + s.x1) / 2.0 - 2.0) as f32, 56.0, 20.0],
        spread: 1.0,
        motor: false,
    }
}

/// Viftemotoren, løftet fra hverandre i de samme lagene som kortet: rotoren
/// er «deksel», magnetringen «vifter», statoren «kjoler», driverkortet
/// «kretskort» og festet «bakplate». Midten av akselen er (0, 0).
pub fn build_motor() -> Card {
    use crate::board::motor as mo;
    let mut parts: Vec<Part> = Vec::new();
    let mut part = |group: &'static str, layer: &'static str, mat: Mat, rotor: i32, f: &mut dyn FnMut(&mut MeshBuilder)| {
        let mut b = MeshBuilder::new();
        if mat.map == Some(Tex::Atlas) {
            b.default_uv = atlas_point("mdrv");
        }
        f(&mut b);
        parts.push(Part { group, layer, mat, data: b.build(), cast: rotor < 0, rotor, lod: None });
    };
    let steel = m("#9aa1a9", 0.36, 0.95);
    let lamination = m("#6f757c", 0.42, 0.9);
    let copper = m("#c8703a", 0.26, 0.95);
    let tin = m("#c9cbcd", 0.3, 1.0);
    let black = m("#17191c", 0.5, 0.0);
    let bobbin = m("#1d2025", 0.6, 0.0);
    let cap = m("#8c7049", 0.5, 0.0);

    // Driverkortet.
    let (ri, ro) = mo::PCB_R;
    part("m-pcb", "kretskort", mt(Tex::Motor, 0.34, 0.0), -1, &mut |b| {
        let seg = 96;
        let base = b.count();
        for i in 0..=seg {
            let a = i as f64 / seg as f64 * std::f64::consts::TAU;
            for r in [ro, ri] {
                let (x, y) = (a.cos() * r, a.sin() * r);
                b.vert([x, y, 0.0], [0.0, 0.0, 1.0], Some([(0.5 + x / ro / 2.0) as f32, (0.5 + y / ro / 2.0) as f32]));
            }
        }
        for i in 0..seg as u32 {
            let a = base + i * 2;
            b.add_quad_oriented(a, a + 2, a + 3, a + 1);
        }
    });
    part("m-pcb", "kretskort", m("#4a4733", 0.8, 0.0), -1, &mut |b| {
        b.tube(0.0, 0.0, ro, ri, -mo::PCB_T, -0.02, 96);
    });
    part("m-pcb", "kretskort", mt(Tex::Atlas, 0.45, 0.0), -1, &mut |b| {
        let (x, y, s) = mo::DRIVER;
        b.rounded_box([x, y, 0.49], [s, s, 0.85], 0.12, 1, Some(atlas_uv("mdrv", 3.0)));
        b.rounded_box([mo::HALL.0, mo::HALL.1, 0.55], [2.9, 1.4, 0.9], 0.15, 1, None);
    });
    part("m-pcb", "kretskort", tin, -1, &mut |b| {
        let (x, y, s) = mo::DRIVER;
        for k in 0..6 {
            let along = (f64::from(k) - 2.5) * 0.6;
            for side in [-1.0, 1.0] {
                b.fillet([x + side * s / 2.0, y + along, 0.0], [side, 0.0], 0.28, 0.3, 0.22, 1.0);
                b.fillet([x + along, y + side * s / 2.0, 0.0], [0.0, side], 0.28, 0.3, 0.22, 1.0);
            }
        }
        for (dx, dy) in [(-0.95, -1.0), (0.95, -1.0), (0.0, 1.0)] {
            b.boxs([mo::HALL.0 + dx, mo::HALL.1 + dy * 0.95, 0.12], [0.4, 0.6, 0.16]);
        }
        for (x, y) in mo::CAPS {
            for side in [-1.0, 1.0] {
                b.boxs([x + side * 0.65, y, 0.3], [0.32, 0.83, 0.6]);
                b.fillet([x + side * 0.81, y, 0.0], [side, 0.0], 0.8, 0.22, 0.4, 1.0);
            }
        }
        // Loddede ledninger, og endene av viklingene.
        for (x, _) in mo::WIRES {
            b.cylinder(x, mo::WIRE_Y, 0.85, 0.0, 0.35, 16, (false, true), None, Some(0.55));
        }
        for i in 0..mo::POLES {
            let a = mo::pole_angle(i) + 0.3;
            b.cylinder(a.cos() * 17.6, a.sin() * 17.6, 0.7, 0.0, 0.4, 14, (false, true), None, Some(0.4));
        }
    });
    part("m-pcb", "kretskort", cap, -1, &mut |b| {
        for (x, y) in mo::CAPS {
            b.boxs([x, y, 0.29], [1.0, 0.8, 0.57]);
        }
    });
    for (i, color) in ["#25272b", "#b8382d", "#c9a227", "#2f6fb3"].into_iter().enumerate() {
        part("m-pcb", "kretskort", m(color, 0.5, 0.0), -1, &mut |b| {
            let x = mo::WIRES[i].0;
            let bend: Vec<[f64; 3]> = (0..=14).map(|k| f64::from(k) / 14.0).map(|u| [x + (x * 0.25) * u, mo::WIRE_Y + 0.4 + u * 15.0, 0.75 + (u * PI).sin() * 1.6 - u * 1.2]).collect();
            b.tube_path(&bend, [1.0, 0.0, 0.0], 0.52, 10, false);
        });
    }

    // Statoren: poler, isolasjon og viklinger.
    let zc = (mo::COIL_Z.0 + mo::COIL_Z.1) / 2.0;
    let poles = |b: &mut MeshBuilder, f: &mut dyn FnMut(&mut MeshBuilder)| {
        for i in 0..mo::POLES {
            b.with(rz(mo::pole_angle(i)), |b| f(b));
        }
    };
    part("m-stator", "kjoler", lamination, -1, &mut |b| {
        // Lameller: tynne plater med en liten sprekk mellom.
        for layer in 0..9 {
            let z = 3.4 + f64::from(layer) * 0.86;
            b.tube(0.0, 0.0, 6.6, mo::HOUSING_R + 0.1, z, z + 0.74, 48);
            poles(b, &mut |b| {
                b.boxs([10.6, 0.0, z + 0.37], [9.4, 3.0, 0.74]);
                let span = 0.4;
                let tip: Vec<[f64; 2]> = (0..=8).map(|k| (f64::from(k) / 4.0 - 1.0) * span).map(|a| [a.cos() * mo::TOOTH_R, a.sin() * mo::TOOTH_R]).chain([[14.6, 2.0], [14.6, -2.0]]).collect();
                b.extrude_convex(&tip, z, z + 0.74, true, true, true);
            });
        }
    });
    part("m-stator", "kjoler", bobbin, -1, &mut |b| {
        poles(b, &mut |b| {
            for r in [mo::COIL_R.0 - 0.35, mo::COIL_R.1 + 0.35] {
                b.rounded_box([r, 0.0, zc], [0.5, mo::COIL_W + 0.9, mo::COIL_Z.1 - mo::COIL_Z.0 + 1.2], 0.2, 1, None);
            }
        });
        b.tube(0.0, 0.0, 6.9, mo::HOUSING_R + 0.15, 2.4, 3.3, 48);
        b.tube(0.0, 0.0, 6.9, mo::HOUSING_R + 0.15, 11.1, 12.0, 48);
    });
    part("m-coils", "kjoler", copper, -1, &mut |b| {
        let wire = 0.215;
        let turns = ((mo::COIL_R.1 - mo::COIL_R.0) / (wire * 2.0)) as usize;
        poles(b, &mut |b| {
            for turn in 0..turns {
                // To lag, det ytterste litt kortere, som i en ekte vikling.
                for layer in 0..2 {
                    if layer == 1 && (turn == 0 || turn + 1 == turns) {
                        continue;
                    }
                    let r = mo::COIL_R.0 + wire + turn as f64 * wire * 2.0 + if layer == 1 { wire } else { 0.0 };
                    let grow = f64::from(layer) * 0.38;
                    let (hw, hh) = (mo::COIL_W / 2.0 - 0.6 + grow, (mo::COIL_Z.1 - mo::COIL_Z.0) / 2.0 - 0.6 + grow);
                    let c = 1.2;
                    let mut loop_pts = Vec::with_capacity(20);
                    for (sx, sz, from) in [(1.0, 1.0, 0.0), (-1.0, 1.0, 0.5), (-1.0, -1.0, 1.0), (1.0, -1.0, 1.5)] {
                        for k in 0..5 {
                            let a = (from + f64::from(k) / 8.0) * PI;
                            loop_pts.push([r, sx * (hw - c) + a.cos() * c, zc + sz * (hh - c) + a.sin() * c]);
                        }
                    }
                    b.tube_path(&loop_pts, [1.0, 0.0, 0.0], wire, 7, true);
                }
            }
        });
    });

    // Magnetringen og rotoren går rundt; festet og lageret står.
    part("m-magnet", "vifter", m("#33363b", 0.62, 0.25), 0, &mut |b| {
        b.tube(0.0, 0.0, mo::MAGNET_R.1, mo::MAGNET_R.0, mo::COIL_Z.0, mo::COIL_Z.1 + 0.4, 96);
    });
    part("m-magnet", "vifter", m("#8f969e", 0.5, 0.3), 0, &mut |b| {
        // Merkene mellom polene.
        for i in 0..8 {
            let a = f64::from(i) / 8.0 * std::f64::consts::TAU;
            b.with(rz(a), |b| {
                b.boxs([(mo::MAGNET_R.0 + mo::MAGNET_R.1) / 2.0, 0.0, mo::COIL_Z.1 + 0.42], [mo::MAGNET_R.1 - mo::MAGNET_R.0 - 0.3, 0.3, 0.06]);
            });
        }
    });
    let (z0, z1) = mo::HUB_Z;
    part("m-rotor", "deksel", Mat { double: true, ..steel }, 0, &mut |b| {
        b.tube(0.0, 0.0, mo::CUP_R - 0.7, mo::MAGNET_R.1 + 0.1, z0, z1 - 1.2, 96);
        b.cylinder(0.0, 0.0, 1.5, -2.0, z1 - 1.0, 24, (true, false), None, None);
    });
    part("m-rotor", "deksel", Mat { double: true, ..m("#22272e", 0.48, 0.12) }, 0, &mut |b| {
        b.cylinder(0.0, 0.0, mo::CUP_R, z0, z1 - 0.6, 96, (false, false), None, None);
        b.cylinder(0.0, 0.0, mo::CUP_R, z1 - 0.6, z1, 96, (false, false), None, Some(mo::CUP_R - 0.6));
        b.disc(0.0, 0.0, mo::CUP_R - 0.6, z1, 1.0, 96, None, 0.0);
        b.disc(0.0, 0.0, mo::CUP_R - 0.8, z1 - 1.1, -1.0, 96, None, 0.0);
        for k in 0..FAN.blades {
            let phi = k as f64 / FAN.blades as f64 * std::f64::consts::TAU;
            b.grid(8, 7, |u, v| {
                let r = mo::CUP_R - 0.3 + (FAN.r_rotor - mo::CUP_R + 0.3) * v;
                let th = phi - 0.3 * v * v + (u - 0.5) * (0.46 + 0.1 * v);
                let z = 8.2 - (u - 0.5) * (9.0 - 3.4 * v) + 0.9 * (u * PI).sin() * (1.0 - 0.3 * v);
                [th.cos() * r, th.sin() * r, z]
            });
        }
    });
    part("m-rotor", "deksel", m("#5d6570", 0.4, 0.3), 0, &mut |b| {
        b.tube(0.0, 0.0, mo::CUP_R - 1.6, mo::CUP_R - 2.0, z1, z1 + 0.08, 96);
        b.tube(0.0, 0.0, 6.4, 6.1, z1, z1 + 0.08, 64);
    });
    let (b0, b1) = mo::BASE_Z;
    part("m-base", "bakplate", black, -1, &mut |b| {
        b.tube(0.0, 0.0, mo::PCB_R.1 + 1.6, 3.0, b0, b1, 96);
        b.tube(0.0, 0.0, mo::PCB_R.1 + 1.6, mo::PCB_R.1 + 0.4, b1, 0.6, 96);
    });
    part("m-base", "bakplate", steel, -1, &mut |b| {
        b.tube(0.0, 0.0, mo::HOUSING_R - 0.1, 3.0, b1, mo::COIL_Z.1 + 0.4, 48);
        // Kulelageret øverst: to ringer.
        b.tube(0.0, 0.0, 2.9, 2.45, 10.6, mo::COIL_Z.1 + 0.6, 40);
        b.tube(0.0, 0.0, 1.95, 1.55, 10.6, mo::COIL_Z.1 + 0.6, 40);
        for i in 0..9 {
            let a = f64::from(i) / 9.0 * std::f64::consts::TAU;
            b.rounded_box([a.cos() * 2.2, a.sin() * 2.2, mo::COIL_Z.1 + 0.2], [0.6, 0.6, 0.6], 0.29, 2, None);
        }
    });

    Card {
        parts,
        led_pos: vec![[0.0; 3]; 56],
        bar_a: [0.0; 3],
        bar_b: [1.0, 0.0, 0.0],
        fan_light: [[0.0; 3]; 2],
        fan_centers: [[0.0; 2]; 2],
        center: [0.0, 0.0, 5.0],
        spread: 0.24,
        motor: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kortet_bygges_med_alle_lysdiodene() {
        let c = build();
        assert_eq!(c.led_pos.len(), 56);
        assert!(c.parts.len() > 40, "{}", c.parts.len());
        for p in &c.parts {
            assert!(GROUPS.iter().any(|g| g.0 == p.group), "{}", p.group);
            assert!(LAYERS.iter().any(|l| l.id == p.layer), "{}", p.layer);
            assert!(p.data.idx.iter().all(|i| (*i as usize) < p.data.verts()));
        }
        let leds: f32 = c.parts.iter().filter(|p| p.mat.led).flat_map(|p| p.data.led.iter()).cloned().fold(-1.0, f32::max);
        assert_eq!(leds, 55.0);
    }

    #[test]
    fn motoren_har_en_vikling_per_pol_og_gyldig_geometri() {
        let c = build_motor();
        for p in &c.parts {
            assert!(GROUPS.iter().any(|g| g.0 == p.group), "{}", p.group);
            assert!(p.data.pos.iter().chain(&p.data.nrm).all(|v| v.is_finite()), "{}", p.group);
            assert!(p.data.idx.iter().all(|i| (*i as usize) < p.data.verts()));
        }
        let coils = c.parts.iter().find(|p| p.group == "m-coils").unwrap();
        let r = crate::board::motor::COIL_R;
        for i in 0..crate::board::motor::POLES {
            let a = crate::board::motor::pole_angle(i);
            let (x, y) = ((a.cos() * (r.0 + r.1) / 2.0) as f32, (a.sin() * (r.0 + r.1) / 2.0) as f32);
            assert!(coils.data.pos.chunks_exact(3).any(|p| (p[0] - x).hypot(p[1] - y) < 3.2), "pol {i}");
        }
        // Rotoren går klar av statoren, og viklingene av magnetringen.
        assert!(crate::board::motor::TOOTH_R < crate::board::motor::MAGNET_R.0);
    }
}
