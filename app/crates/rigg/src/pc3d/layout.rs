//! Målene i PC-modellen, delt av 3D-geometrien, hovedkortteksturen og
//! 2D-visningen. Alt er i millimeter.
//!
//! Kabinettet: x går fra baksiden (−) til fronten (+), y oppover og z fra
//! hovedkortplaten mot sideglasset. Origo er midt i kabinettet. Hovedkortet
//! har sitt eget plan: x fra bakkanten (porter) mot fronten og y nedover fra
//! toppkanten, som på en tegning av kortet.

use super::{Config, Mount};
use glam::{Mat4, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Atx,
    Matx,
    Itx,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn cx(&self) -> f64 {
        self.x + self.w / 2.0
    }
    pub fn cy(&self) -> f64 {
        self.y + self.h / 2.0
    }
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
    #[cfg(test)]
    pub fn overlaps(&self, o: &Rect) -> bool {
        self.x < o.x + o.w - 1e-6 && o.x < self.x + self.w - 1e-6 && self.y < o.y + o.h - 1e-6 && o.y < self.y + self.h - 1e-6
    }
}

/// Plasseringen av alt på hovedkortet (kortets eget plan, y nedover).
#[derive(Clone, Debug)]
pub struct Board {
    pub w: f64,
    pub h: f64,
    /// Sokkelen med ramme.
    pub socket: Rect,
    pub io: Rect,
    pub vrm: [Rect; 2],
    /// Spolene: stående rad og liggende rad.
    pub chokes: Vec<Rect>,
    /// Kondensatorene rundt sokkelen (x, y, radius).
    pub caps: Vec<(f64, f64, f64)>,
    pub dimm: Vec<Rect>,
    pub atx24: Rect,
    pub eps: Vec<Rect>,
    pub x16: Vec<Rect>,
    pub x1: Vec<Rect>,
    pub m2: Vec<Rect>,
    pub chipset: Rect,
    pub sata: Vec<Rect>,
    pub battery: (f64, f64),
    pub audio: Rect,
    pub audio_caps: Vec<(f64, f64, f64)>,
    pub bios: Rect,
    /// Hoder for vifter, USB og frontpanel.
    pub headers: Vec<Rect>,
    pub holes: Vec<(f64, f64)>,
}

/// Fysisk lengde på et DIMM-spor med låser, og på et x16-spor.
const DIMM_W: f64 = 7.0;
const X16: (f64, f64) = (89.0, 7.6);
const M2_LEN: f64 = 82.0;
const M2_W: f64 = 23.0;

fn m2_at(x: f64, cy: f64) -> Rect {
    Rect::new(x, cy - M2_W / 2.0, M2_LEN, M2_W)
}
fn x16_at(x: f64, cy: f64) -> Rect {
    Rect::new(x, cy - X16.1 / 2.0, X16.0, X16.1)
}

pub fn board(form: Form) -> Board {
    let row = |n: usize, x: f64, y: f64, dx: f64, dy: f64, s: f64| -> Vec<Rect> { (0..n).map(|i| Rect::new(x + dx * i as f64, y + dy * i as f64, s, s)).collect() };
    if form == Form::Itx {
        let mut chokes = row(6, 37.5, 26.0, 0.0, 12.0, 8.5);
        chokes.extend(row(5, 52.0, 18.0, 13.0, 0.0, 8.5));
        let mut caps: Vec<(f64, f64, f64)> = (0..6).map(|i| (49.6, 40.0 + 11.0 * f64::from(i), 2.4)).collect();
        caps.extend((0..5).map(|i| (58.0 + 11.0 * f64::from(i), 31.5, 2.4)));
        return Board {
            w: 170.0,
            h: 170.0,
            socket: Rect::new(54.0, 38.0, 56.0, 68.0),
            io: Rect::new(0.0, 16.0, 33.0, 96.0),
            vrm: [Rect::new(24.0, 18.0, 11.5, 92.0), Rect::new(48.0, 4.0, 74.0, 12.0)],
            chokes,
            caps,
            dimm: vec![Rect::new(131.0, 6.0, DIMM_W, 140.0), Rect::new(141.0, 6.0, DIMM_W, 140.0)],
            atx24: Rect::new(157.0, 22.0, 10.0, 52.0),
            eps: vec![Rect::new(24.0, 1.0, 19.0, 13.0)],
            x16: vec![x16_at(44.0, 160.0)],
            x1: vec![],
            m2: vec![m2_at(42.0, 130.0)],
            chipset: Rect::new(6.0, 118.0, 30.0, 27.0),
            sata: vec![Rect::new(154.0, 84.0, 16.0, 15.0), Rect::new(154.0, 103.0, 16.0, 15.0)],
            battery: (150.0, 158.0),
            audio: Rect::new(3.0, 149.0, 34.0, 19.0),
            audio_caps: vec![(24.0, 154.0, 2.7), (31.0, 154.0, 2.7), (24.0, 162.0, 2.7), (31.0, 162.0, 2.7)],
            bios: Rect::new(120.0, 109.0, 6.0, 5.0),
            headers: vec![Rect::new(156.0, 124.0, 11.0, 18.0), Rect::new(124.0, 1.0, 5.0, 10.0)],
            holes: vec![(6.3, 10.2), (163.0, 10.2), (6.3, 115.0), (163.0, 146.0)],
        };
    }
    let atx = form == Form::Atx;
    let h = if atx { 305.0 } else { 244.0 };
    let mut chokes = row(7, 60.5, 34.0, 0.0, 12.0, 9.0);
    chokes.extend(row(6, 78.0, 30.0, 12.0, 0.0, 9.0));
    let mut caps: Vec<(f64, f64, f64)> = (0..7).map(|i| (73.0, 48.0 + 11.0 * f64::from(i), 2.6)).collect();
    caps.extend((0..7).map(|i| (82.0 + 10.0 * f64::from(i), 43.6, 2.6)));
    let mut b = Board {
        w: 244.0,
        h,
        socket: Rect::new(79.0, 51.0, 56.0, 70.0),
        io: Rect::new(0.0, 17.0, 37.0, 140.0),
        vrm: [Rect::new(40.0, 30.0, 18.0, 96.0), Rect::new(68.0, 8.0, 86.0, 19.0)],
        chokes,
        caps,
        dimm: (0..4).map(|i| Rect::new(161.0 + 9.7 * f64::from(i), 9.0, DIMM_W, 141.0)).collect(),
        atx24: Rect::new(231.0, 58.0, 11.0, 52.0),
        eps: vec![Rect::new(22.0, 1.0, 19.0, 13.0), Rect::new(44.0, 1.0, 19.0, 13.0)],
        x16: vec![x16_at(48.0, 184.0), x16_at(48.0, 245.0)],
        x1: vec![Rect::new(48.0, 224.0, 25.0, X16.1), Rect::new(48.0, 284.0, 25.0, X16.1)],
        m2: vec![m2_at(56.0, 164.0), m2_at(56.0, 206.5), m2_at(56.0, 266.0), m2_at(144.0, 268.5)],
        chipset: Rect::new(166.0, 194.0, 52.0, 56.0),
        sata: (0..3).map(|i| Rect::new(228.0, 194.0 + 19.0 * f64::from(i), 16.0, 16.0)).collect(),
        battery: (152.0, 222.0),
        audio: Rect::new(3.0, 206.0, 38.0, 90.0),
        audio_caps: vec![(26.0, 232.0, 3.1), (35.0, 232.0, 3.1), (26.0, 243.0, 3.1), (35.0, 243.0, 3.1), (26.0, 254.0, 3.1), (35.0, 254.0, 3.1)],
        bios: Rect::new(148.0, 196.0, 8.0, 6.0),
        headers: vec![
            Rect::new(56.0, 296.0, 11.0, 5.0),
            Rect::new(74.0, 296.0, 24.0, 5.0),
            Rect::new(106.0, 296.0, 24.0, 5.0),
            Rect::new(150.0, 296.0, 11.0, 5.0),
            Rect::new(198.0, 295.0, 34.0, 6.0),
            Rect::new(232.0, 126.0, 9.0, 34.0),
            Rect::new(156.0, 1.0, 11.0, 5.0),
            Rect::new(230.0, 40.0, 5.0, 11.0),
        ],
        holes: vec![(6.3, 10.2), (163.8, 3.8), (237.0, 10.2), (6.3, 165.1), (158.5, 165.1), (237.0, 165.1), (6.3, 298.5), (163.8, 287.0), (237.0, 298.5)],
    };
    if !atx {
        b.x16 = vec![x16_at(48.0, 184.0), x16_at(48.0, 227.0)];
        b.x1 = vec![];
        b.m2 = vec![m2_at(56.0, 164.0), m2_at(56.0, 206.0)];
        b.chipset = Rect::new(168.0, 186.0, 46.0, 42.0);
        b.sata = (0..2).map(|i| Rect::new(228.0, 190.0 + 19.0 * f64::from(i), 16.0, 16.0)).collect();
        b.battery = (153.0, 206.0);
        b.audio = Rect::new(3.0, 184.0, 38.0, 56.0);
        b.audio_caps = vec![(26.0, 198.0, 3.1), (35.0, 198.0, 3.1), (26.0, 209.0, 3.1), (35.0, 209.0, 3.1)];
        b.bios = Rect::new(150.0, 184.0, 8.0, 6.0);
        b.headers = vec![Rect::new(56.0, 236.0, 11.0, 5.0), Rect::new(74.0, 236.0, 24.0, 5.0), Rect::new(106.0, 236.0, 24.0, 5.0), Rect::new(192.0, 235.0, 34.0, 6.0), Rect::new(232.0, 126.0, 9.0, 34.0), Rect::new(156.0, 1.0, 11.0, 5.0)];
        b.holes = vec![(6.3, 10.2), (163.8, 3.8), (237.0, 10.2), (6.3, 165.1), (158.5, 171.0), (237.0, 165.1), (6.3, 237.5), (163.8, 237.5), (237.0, 237.5)];
    }
    b
}

/// Hulrommet over hovedkortet: vifter, radiator og vifter i høyden.
const TOP_GAP: f64 = 84.0;
pub const SHROUD_H: f64 = 100.0;
pub const FAN_T: f64 = 25.0;
pub const RAD_T: f64 = 27.0;
pub const WALL: f64 = 4.0;

/// Kabinettet og festepunktene i det.
#[derive(Clone, Debug)]
pub struct Case {
    pub l: f64,
    pub h: f64,
    pub w: f64,
    pub board: Board,
    /// Hovedkortets øvre bakre hjørne og forsiden av kretskortet.
    pub bx: f64,
    pub by: f64,
    pub bz: f64,
    /// Overkanten av rommet strømforsyningen står i.
    pub shroud_y: f64,
}

pub const PCB_T: f64 = 1.6;

pub fn case(form: Form) -> Case {
    let (l, h) = match form {
        Form::Atx => (455.0, 504.0),
        Form::Matx => (440.0, 444.0),
        Form::Itx => (410.0, 386.0),
    };
    let w = 225.0;
    Case { l, h, w, board: board(form), bx: -l / 2.0 + 13.0, by: h / 2.0 - TOP_GAP, bz: -w / 2.0 + 33.0, shroud_y: -h / 2.0 + WALL + SHROUD_H }
}

impl Case {
    /// Et punkt på hovedkortet i kabinettets koordinater, `z` over kortet.
    pub fn at(&self, x: f64, y: f64, z: f64) -> [f64; 3] {
        [self.bx + x, self.by - y, self.bz + z]
    }

    pub fn socket(&self) -> [f64; 3] {
        self.at(self.board.socket.cx(), self.board.socket.cy(), 0.0)
    }

    /// Der platen bak hovedkortet står (forsiden).
    pub fn tray_z(&self) -> f64 {
        self.bz - PCB_T - 6.5
    }

    /// Høyden på bakvifta.
    pub fn rear_fan(&self) -> [f64; 3] {
        [-self.l / 2.0 + WALL + FAN_T / 2.0, self.by - 66.0, 34.0]
    }

    /// Flytt gitteret med radiatoren. La det være klaring til pumpe og PCIe-spor.
    pub fn rear_mount(&self, cfg: &Config) -> [f64; 3] {
        let [x, y, z] = self.rear_fan();
        if cfg.mount == Mount::Rear { [x, y + 22.0, z + 9.0] } else { [x, y, z] }
    }
}

pub const PSU: [f64; 3] = [150.0, 86.0, 150.0];

/// Midten av strømforsyningen.
pub fn psu_center(c: &Case) -> [f64; 3] {
    [-c.l / 2.0 + WALL + PSU[0] / 2.0, -c.h / 2.0 + WALL + 3.0 + PSU[1] / 2.0, 14.0]
}

pub const HDD: [f64; 3] = [147.0, 26.0, 101.0];

/// Plassen til NVMe, 2,5" og 3,5" i hvert format.
pub fn disk_room(form: Form) -> [usize; 3] {
    match form {
        Form::Atx => [4, 6, 6],
        Form::Matx => [2, 6, 6],
        Form::Itx => [1, 4, 2],
    }
}

/// Hyllene i buret: to i høyden, tre når det er flere enn fire disker.
pub fn hdd_rows(n: u8) -> usize {
    if n > 4 { 3 } else { 2 }
}

/// Harddisk nummer `i` av `n` i buret nederst foran: hyllene fylles nedenfra,
/// først rekken mot glasset, så den bak.
pub fn hdd_center(c: &Case, n: u8, i: usize) -> [f64; 3] {
    let rows = hdd_rows(n);
    let (base, pitch) = if rows == 3 { (6.5, 30.6) } else { (10.0, 38.0) };
    let x = c.l / 2.0 - 22.0 - HDD[0] / 2.0;
    let y = -c.h / 2.0 + WALL + base + HDD[1] / 2.0 + (i % rows) as f64 * pitch;
    let z = if i < rows { c.w / 2.0 - 14.0 - HDD[2] / 2.0 } else { c.w / 2.0 - 20.0 - HDD[2] * 1.5 };
    [x, y, z]
}

pub const SSD: [f64; 3] = [70.0, 100.0, 7.0];

/// 2,5"-disk nummer `i`, stående på platen foran hovedkortet.
pub fn ssd_center(c: &Case, i: usize) -> [f64; 3] {
    let x = c.bx + c.board.w + 26.0 + SSD[0] / 2.0;
    let top = c.shroud_y + 10.0 + SSD[1] / 2.0;
    // To i høyden, og så lag på lag utenpå hverandre.
    [x, top + (i % 2) as f64 * 108.0, c.tray_z() + 9.0 + (i / 2) as f64 * 12.0]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rad {
    pub fan: f64,
    pub fans: usize,
    pub len: f64,
    pub wid: f64,
}

pub fn radiator(size: u16) -> Rad {
    match size {
        120 => Rad { fan: 120.0, fans: 1, len: 157.0, wid: 120.0 },
        240 => Rad { fan: 120.0, fans: 2, len: 277.0, wid: 120.0 },
        280 => Rad { fan: 140.0, fans: 2, len: 317.0, wid: 140.0 },
        _ => Rad { fan: 120.0, fans: 3, len: 397.0, wid: 120.0 },
    }
}

/// Radiatorpakken: sentrene langs luftretningen for (push, radiator, pull),
/// og hvor pakken ligger. Lokalt går lengden langs x og luften langs +z.
pub struct RadPlace {
    pub m: Mat4,
    pub push: f64,
    pub pull: f64,
}

pub fn rad_place(c: &Case, cfg: &Config) -> RadPlace {
    let pp = cfg.push_pull;
    let r = radiator(cfg.radiator);
    let gap = (RAD_T + FAN_T) / 2.0;
    // Avstanden fra veggen til radiatorens midte.
    let from_wall = WALL + 0.5;
    if cfg.mount == Mount::Top {
        // Luften går opp og ut: push under, pull over.
        let y = c.h / 2.0 - from_wall - if pp { FAN_T } else { 0.0 } - RAD_T / 2.0;
        // Én vifte sitter midt i taket, så lufta rekker å passere
        // hovedkortet før den svinger opp fra frontinntaket.
        let x = if r.fans == 1 { 0.0 } else { c.l / 2.0 - WALL - 6.0 - r.len / 2.0 };
        let m = Mat4::from_translation(Vec3::new(x as f32, y as f32, 18.0)) * Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2);
        RadPlace { m, push: -gap, pull: gap }
    } else {
        // Begge stående fester blåser bakover. Ved utblås sitter
        // pull-viften mot veggen, ved innsug sitter push-viften der.
        let (x, y, z) = if cfg.mount == Mount::Rear {
            let x = -c.l / 2.0 + from_wall + if pp { FAN_T } else { 0.0 } + RAD_T / 2.0;
            let [_, y, z] = c.rear_mount(cfg);
            (x, y, z)
        } else {
            let x = c.l / 2.0 - from_wall - FAN_T - RAD_T / 2.0;
            (x, (c.shroud_y + 2.0 + c.h / 2.0 - WALL) / 2.0, 14.0)
        };
        // Lokal x blir opp og luften (+z) går bakover i kabinettet.
        let turn = Mat4::from_cols(glam::Vec4::Y, glam::Vec4::NEG_Z, glam::Vec4::NEG_X, glam::Vec4::W);
        let m = Mat4::from_translation(Vec3::new(x as f32, y as f32, z as f32)) * turn;
        RadPlace { m, push: -gap, pull: gap }
    }
}

/// Skjermkortet: lengde, høyde ut fra hovedkortet og tykkelse.
pub fn gpu_size(fans: u8) -> [f64; 3] {
    [if fans >= 3 { 312.0 } else { 242.0 }, 122.0, 50.0]
}

// ---------------------------------------------------------------- Lagene

/// Delene som glir hver for seg når visningen eksploderes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Layer {
    Frame,
    Back,
    Glass,
    Front,
    Top,
    Shroud,
    Board,
    M2Cover,
    Nvme,
    Cpu,
    Ram(u8),
    Cooler,
    Push,
    Rad,
    Pull,
    Gpu,
    Psu,
    Ssd(u8),
    Hdd(u8),
    FanFront,
    FanRear,
    /// Et løft i en åpnet komponent (`inside::Lift`).
    Lift(u8),
}

/// Hvor et lag havner ved 100 %: forskyvning, vipping om x rundt et punkt, og
/// når i glidningen det flytter seg.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Travel {
    pub to: [f64; 3],
    pub tilt: f64,
    pub span: (f64, f64),
}

pub fn travel(layer: Layer, cfg: &Config) -> Travel {
    let t = |x: f64, y: f64, z: f64, a: f64, b: f64| Travel { to: [x, y, z], tilt: 0.0, span: (a, b) };
    // Retningen radiatorpakken går, og hvor langt hver del.
    let rad = |d: f64, a: f64, b: f64| match cfg.mount {
        Mount::Top => t(0.0, d, 0.0, a, b),
        Mount::Rear => t(-d, 0.0, 0.0, a, b),
        Mount::Front => t(d, 0.0, 0.0, a, b),
    };
    let exhaust = cfg.mount != Mount::Front;
    match layer {
        Layer::Frame | Layer::Lift(_) => t(0.0, 0.0, 0.0, 0.0, 1.0),
        Layer::Back => t(0.0, 0.0, -90.0, 0.1, 0.8),
        Layer::Glass => t(0.0, 0.0, 350.0, 0.0, 0.7),
        Layer::Front => t(if cfg.mount == Mount::Front { 235.0 } else { 150.0 }, 0.0, 0.0, 0.0, 0.8),
        Layer::Top => t(0.0, if cfg.aio && cfg.mount == Mount::Top { 222.0 } else { 70.0 }, 0.0, 0.0, 0.8),
        Layer::Shroud => t(0.0, -78.0, 290.0, 0.1, 0.85),
        Layer::Board => t(0.0, 0.0, 26.0, 0.2, 1.0),
        Layer::Nvme => t(0.0, 0.0, 50.0, 0.3, 1.0),
        Layer::M2Cover => t(0.0, 0.0, 78.0, 0.25, 0.95),
        Layer::Cpu => t(0.0, 0.0, 70.0, 0.3, 1.0),
        // Brikkene trekkes rett ut, litt lenger for hver.
        Layer::Ram(i) => t(0.0, 0.0, 76.0 + 13.0 * f64::from(i), 0.2 + 0.05 * f64::from(i), 0.85 + 0.05 * f64::from(i)),
        Layer::Cooler if cfg.aio => t(0.0, 0.0, 158.0, 0.15, 0.95),
        // På små kort står tårnet tett på skjermkortet og løftes litt.
        Layer::Cooler => t(0.0, if cfg.form == Form::Atx { 0.0 } else { 26.0 }, 150.0, 0.15, 0.95),
        Layer::Push => rad(if exhaust { 58.0 } else { 172.0 }, 0.1, 0.9),
        Layer::Rad => rad(if exhaust { 112.0 } else if cfg.push_pull { 115.0 } else { 100.0 }, 0.08, 0.9),
        Layer::Pull => rad(if exhaust { 166.0 } else { 58.0 }, 0.05, 0.9),
        Layer::Gpu => Travel { to: if cfg.form == Form::Atx { [0.0, -34.0, 196.0] } else { [0.0, 2.0, 226.0] }, tilt: -62.0, span: (0.12, 0.95) },
        Layer::Psu => t(-190.0, 0.0, 0.0, 0.15, 0.9),
        Layer::Ssd(i) => t(18.0, 0.0, 66.0 + 46.0 * f64::from(i / 2) + 8.0 * f64::from(i % 2), 0.25, 0.95),
        // Den fremste rekken lengst ut og litt ned, klar av skjermkortet.
        Layer::Hdd(i) => {
            let rows = hdd_rows(cfg.hdd);
            let (row, back) = (i as usize % rows, i as usize >= rows);
            if back { t(0.0, 5.0 * row as f64, 26.0, 0.3, 1.0) } else { t(0.0, 5.0 * row as f64 - 34.0, 92.0, 0.3, 1.0) }
        }
        Layer::FanFront => t(74.0, 0.0, 0.0, 0.05, 0.85),
        Layer::FanRear => t(-74.0, 0.0, 0.0, 0.1, 0.85),
    }
}

pub fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

/// Hvor langt et lag har kommet (0–1) når glideren står på `e` (0–1).
pub fn progress(layer: Layer, cfg: &Config, e: f64) -> f64 {
    let s = travel(layer, cfg).span;
    ease((e - s.0) / (s.1 - s.0))
}

/// Matrisen til et lag når glideren står på `e`.
pub fn layer_matrix(layer: Layer, cfg: &Config, c: &Case, e: f64) -> Mat4 {
    let tr = travel(layer, cfg);
    let k = progress(layer, cfg, e);
    let v = Vec3::new((tr.to[0] * k) as f32, (tr.to[1] * k) as f32, (tr.to[2] * k) as f32);
    let m = Mat4::from_translation(v);
    if tr.tilt == 0.0 || k == 0.0 {
        return m;
    }
    let p = gpu_center(c, cfg);
    let p = Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32);
    m * Mat4::from_translation(p) * Mat4::from_rotation_x((tr.tilt * k).to_radians() as f32) * Mat4::from_translation(-p)
}

/// Midten av skjermkortet i samlet kabinett.
pub fn gpu_center(c: &Case, cfg: &Config) -> [f64; 3] {
    let s = gpu_size(cfg.gpu_fans.max(2));
    let y = c.by - c.board.x16[0].cy();
    [-c.l / 2.0 + 8.0 + s[0] / 2.0, y + 6.0 - s[2] / 2.0, c.bz + 11.0 + s[1] / 2.0]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delene_paa_hovedkortet_ligger_innenfor_og_overlapper_ikke() {
        for form in [Form::Atx, Form::Matx, Form::Itx] {
            let b = board(form);
            let mut all: Vec<(&str, Rect)> = vec![("sokkel", b.socket), ("24", b.atx24), ("brikkesett", b.chipset), ("bios", b.bios), ("vrm1", b.vrm[1])];
            if form != Form::Itx {
                all.push(("vrm0", b.vrm[0]));
            }
            all.push(("io", b.io));
            let c = b.battery;
            all.push(("batteri", Rect::new(c.0 - 10.5, c.1 - 10.5, 21.0, 21.0)));
            for (n, l) in [("dimm", &b.dimm), ("eps", &b.eps), ("x16", &b.x16), ("x1", &b.x1), ("m2", &b.m2), ("sata", &b.sata), ("spole", &b.chokes), ("hode", &b.headers)] {
                all.extend(l.iter().map(|r| (n, *r)));
            }
            for (i, (n, r)) in all.iter().enumerate() {
                assert!(r.x >= -0.01 && r.y >= -0.01 && r.x + r.w <= b.w + 0.01 && r.y + r.h <= b.h + 0.01, "{form:?} {n} utenfor: {r:?}");
                for (m, o) in &all[i + 1..] {
                    assert!(!r.overlaps(o), "{form:?}: {n} {r:?} overlapper {m} {o:?}");
                }
            }
            for (x, y, r) in b.caps.iter().chain(&b.audio_caps) {
                let c = Rect::new(x - r, y - r, 2.0 * r, 2.0 * r);
                assert!(!b.socket.overlaps(&c) && !b.chokes.iter().any(|k| k.overlaps(&c)), "{form:?} kondensator {c:?}");
            }
        }
    }

    #[test]
    fn hovedkortet_faar_plass_mellom_toppen_og_strømrommet() {
        for form in [Form::Atx, Form::Matx, Form::Itx] {
            let c = case(form);
            assert!(c.by - c.board.h > c.shroud_y, "{form:?}: {} mot {}", c.by - c.board.h, c.shroud_y);
            assert!(c.bx + c.board.w < c.l / 2.0 - 100.0);
        }
    }

    #[test]
    fn glidningen_starter_og_slutter_rolig() {
        let cfg = Config::default();
        for l in [Layer::Glass, Layer::Gpu, Layer::Rad, Layer::Ram(3), Layer::Psu] {
            assert_eq!(progress(l, &cfg, 0.0), 0.0);
            assert!((progress(l, &cfg, 1.0) - 1.0).abs() < 1e-9, "{l:?}");
            let mut last = 0.0;
            for i in 0..=100 {
                let p = progress(l, &cfg, f64::from(i) / 100.0);
                assert!(p >= last - 1e-9 && p <= 1.0);
                last = p;
            }
        }
    }
}
