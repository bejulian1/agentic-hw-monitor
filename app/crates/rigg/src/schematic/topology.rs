//! Blokkene og bussene i skjemaet, plasseringen, utsnittet og treff med musa.
//!
//! Alt står i skjemaets egne enheter (1 enhet = 1 px ved 100 %). Strømmen
//! kommer inn fra venstre, prosessoren står øverst i midten, skjermkortet
//! under og brikkesettet nederst på hovedkortet. NVMe-disker, nettverk og lyd
//! står til høyre på kortet, SATA- og USB-disker i rader under det. Linjene
//! er lagt slik at busser i samme lag ikke krysser hverandre.

use super::model::{Link, Machine};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Layer {
    All,
    Power,
    Data,
    Thermal,
}

pub const LAYERS: [(Layer, &str); 4] = [(Layer::All, "alt"), (Layer::Power, "strom"), (Layer::Data, "data"), (Layer::Thermal, "termisk")];

impl Layer {
    pub fn from_id(id: &str) -> Layer {
        LAYERS.iter().find(|l| l.1 == id).map(|l| l.0).unwrap_or(Layer::All)
    }

    pub fn id(self) -> &'static str {
        LAYERS.iter().find(|l| l.0 == self).map(|l| l.1).unwrap_or("alt")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlockId {
    Wall,
    Psu,
    Vrm,
    Cpu,
    Ram,
    Gpu,
    Board,
    Chipset,
    Disk(usize),
    Net,
    Audio,
    CpuCooler,
    GpuFans,
    Intake,
    Exhaust,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BusId {
    Mains,
    Eps,
    Vcore,
    PcieAux,
    Atx,
    SataPower,
    Memory,
    Pcie,
    /// M.2 rett på prosessoren (disknummeret).
    Nvme(usize),
    ChipLink,
    /// SATA, USB eller annet fra brikkesettet (disknummeret).
    Disk(usize),
    Net,
    Audio,
    AirIn,
    AirOut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BusKind {
    Power,
    Memory,
    Pcie,
    Io,
    AirIn,
    AirOut,
}

/// Det som er valgt eller under musa.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hit {
    Block(BlockId),
    Bus(BusId),
}

pub type Pt = (f32, f32);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.0
    }
    pub fn contains(&self, p: Pt) -> bool {
        p.0 >= self.x && p.0 <= self.right() && p.1 >= self.y && p.1 <= self.bottom()
    }
    pub fn overlaps(&self, o: &Rect) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
    fn union(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Rect { x, y, w: self.right().max(o.right()) - x, h: self.bottom().max(o.bottom()) - y }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub id: BlockId,
    pub r: Rect,
}

/// Hvor teksten til en buss står.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    /// Midt på linja, med bakgrunn.
    On(f32, f32),
    /// Fra x og mot høyre, midtstilt på y.
    Start(f32, f32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bus {
    pub id: BusId,
    pub kind: BusKind,
    /// Linjene. Første punkt er kilden, siste er målet.
    pub paths: Vec<Vec<Pt>>,
    /// Pil i begge ender (data går begge veier).
    pub both: bool,
    pub ends: Vec<BlockId>,
    pub label: Option<Anchor>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Diagram {
    pub blocks: Vec<Block>,
    pub buses: Vec<Bus>,
    /// Hovedkortets omriss.
    pub board: Rect,
    /// Det som skal få plass i vinduet.
    pub bounds: Rect,
}

const WALL: Rect = Rect::new(40.0, 60.0, 180.0, 58.0);
const PSU: Rect = Rect::new(40.0, 152.0, 180.0, 298.0);
const VRM: Rect = Rect::new(340.0, 68.0, 124.0, 80.0);
const CPU: Rect = Rect::new(540.0, 60.0, 220.0, 98.0);
const RAM: Rect = Rect::new(880.0, 60.0, 220.0, 98.0);
const GPU: Rect = Rect::new(540.0, 250.0, 220.0, 98.0);
const COOLER: Rect = Rect::new(560.0, 164.0, 180.0, 32.0);
const FANS: Rect = Rect::new(560.0, 212.0, 180.0, 32.0);
const INTAKE: Rect = Rect::new(1172.0, 151.0, 136.0, 58.0);
const EXHAUST: Rect = Rect::new(40.0, 15.0, 180.0, 58.0);
const FRAME_X: f32 = 306.0;
const FRAME_Y: f32 = 12.0;
const FRAME_R: f32 = 1148.0;
/// Overskriften til hovedkortet (den kan klikkes).
const BOARD_HEAD: Rect = Rect::new(FRAME_X, FRAME_Y, 480.0, 24.0);
const RIGHT_X: f32 = 880.0;
const RIGHT_W: f32 = 220.0;
const DISK_H: f32 = 58.0;
const PER_ROW: usize = 4;
const DISK_W: f32 = 200.0;
const DISK_GAP: f32 = 14.0;
/// Avstanden mellom radene med disker (plass til data- og strømskinnen).
const ROW_STEP: f32 = 112.0;

/// Vises blokken i laget?
pub fn block_in(id: BlockId, l: Layer) -> bool {
    use BlockId::*;
    match id {
        Wall => matches!(l, Layer::All | Layer::Power),
        Psu | Vrm => l != Layer::Data,
        CpuCooler | GpuFans | Intake | Exhaust => l == Layer::Thermal,
        _ => true,
    }
}

pub fn bus_in(k: BusKind, l: Layer) -> bool {
    match k {
        BusKind::Power => matches!(l, Layer::All | Layer::Power),
        BusKind::AirIn | BusKind::AirOut => l == Layer::Thermal,
        _ => matches!(l, Layer::All | Layer::Data),
    }
}

/// Bygger skjemaet for maskinen og laget.
pub fn build(m: &Machine, layer: Layer) -> Diagram {
    use BlockId as B;
    let mut blocks = vec![
        Block { id: B::Wall, r: WALL },
        Block { id: B::Psu, r: PSU },
        Block { id: B::Vrm, r: VRM },
        Block { id: B::Cpu, r: CPU },
        Block { id: B::Ram, r: RAM },
        Block { id: B::Gpu, r: GPU },
        Block { id: B::Board, r: BOARD_HEAD },
        Block { id: B::CpuCooler, r: COOLER },
        Block { id: B::GpuFans, r: FANS },
        Block { id: B::Intake, r: INTAKE },
        Block { id: B::Exhaust, r: EXHAUST },
    ];
    let nvme: Vec<usize> = (0..m.disks.len()).filter(|i| m.disks[*i].link == Link::Nvme).collect();
    let rest: Vec<usize> = (0..m.disks.len()).filter(|i| m.disks[*i].link != Link::Nvme).collect();

    // ---- Høyre side av hovedkortet ----
    let mut y = 200.0;
    let mut m2: Vec<(usize, Rect)> = Vec::new();
    for i in nvme {
        m2.push((i, Rect::new(RIGHT_X, y, RIGHT_W, DISK_H)));
        y += DISK_H + 10.0;
    }
    let nvme_end = y - 10.0;
    let chip = Rect::new(540.0, f32::max(392.0, nvme_end - 30.0), 220.0, 74.0);
    let net = Rect::new(RIGHT_X, f32::max(chip.y - 52.0, nvme_end + 20.0), RIGHT_W, DISK_H);
    let audio = Rect::new(RIGHT_X, net.bottom() + 10.0, RIGHT_W, 42.0);
    let has_audio = !m.audio.is_empty();
    let right_end = if has_audio { audio.bottom() } else { net.bottom() };
    let atx_y = f32::max(chip.bottom() + 20.0, right_end + 12.0);
    let board = Rect::new(FRAME_X, FRAME_Y, FRAME_R - FRAME_X, atx_y + 18.0 - FRAME_Y);
    blocks.push(Block { id: B::Chipset, r: chip });
    blocks.push(Block { id: B::Net, r: net });
    if has_audio {
        blocks.push(Block { id: B::Audio, r: audio });
    }
    blocks.extend(m2.iter().map(|(i, r)| Block { id: B::Disk(*i), r: *r }));

    // ---- Diskene under hovedkortet ----
    let row_y = |row: usize| board.bottom() + 40.0 + row as f32 * ROW_STEP;
    let under: Vec<(usize, usize, Rect)> = rest
        .iter()
        .enumerate()
        .map(|(n, i)| {
            let (row, col) = (n / PER_ROW, n % PER_ROW);
            (*i, row, Rect::new(FRAME_X + col as f32 * (DISK_W + DISK_GAP), row_y(row), DISK_W, DISK_H))
        })
        .collect();
    blocks.extend(under.iter().map(|(i, _, r)| Block { id: B::Disk(*i), r: *r }));

    // ---- Strøm ----
    let mut buses = Vec::new();
    let mut bus = |id, kind, paths: Vec<Vec<Pt>>, both, ends: Vec<B>, label| buses.push(Bus { id, kind, paths, both, ends, label });
    use Anchor::{On, Start};
    use BusKind as K;
    bus(BusId::Mains, K::Power, vec![vec![(130.0, WALL.bottom()), (130.0, PSU.y)]], false, vec![B::Wall, B::Psu], Some(Start(138.0, 135.0)));
    let eps_y = VRM.cy();
    bus(
        BusId::Eps,
        K::Power,
        vec![vec![(PSU.right(), 214.0), (286.0, 214.0), (286.0, eps_y), (VRM.x, eps_y)]],
        false,
        vec![B::Psu, B::Vrm],
        Some(Start(PSU.right() + 6.0, 205.0)),
    );
    bus(BusId::Vcore, K::Power, vec![vec![(VRM.right(), eps_y), (CPU.x, eps_y)]], false, vec![B::Vrm, B::Cpu], Some(Start(VRM.right() + 8.0, eps_y - 9.0)));
    bus(BusId::PcieAux, K::Power, vec![vec![(PSU.right(), GPU.cy()), (GPU.x, GPU.cy())]], false, vec![B::Psu, B::Gpu], Some(Start(FRAME_X + 10.0, GPU.cy() - 9.0)));
    let trunk = 1124.0;
    let mut atx = vec![
        vec![(PSU.right(), 172.0), (262.0, 172.0), (262.0, 44.0), (trunk, 44.0), (trunk, atx_y), (700.0, atx_y), (700.0, chip.bottom())],
        vec![(RAM.cx(), 44.0), (RAM.cx(), RAM.y)],
    ];
    atx.extend(m2.iter().map(|(_, r)| vec![(trunk, r.cy()), (r.right(), r.cy())]));
    let mut ends = vec![B::Psu, B::Board, B::Ram, B::Chipset];
    ends.extend(m2.iter().map(|(i, _)| B::Disk(*i)));
    bus(BusId::Atx, K::Power, atx, false, ends, Some(On(CPU.cx(), 44.0)));
    let sata: Vec<&(usize, usize, Rect)> = under.iter().filter(|(i, ..)| m.disks[*i].link == Link::Sata).collect();
    if !sata.is_empty() {
        let mut paths = Vec::new();
        for row in 0..=sata.iter().map(|s| s.1).max().unwrap_or(0) {
            let in_row: Vec<&Rect> = sata.iter().filter(|s| s.1 == row).map(|s| &s.2).collect();
            for r in in_row {
                let rail = r.bottom() + 18.0;
                paths.push(vec![(130.0, PSU.bottom()), (130.0, rail), (r.cx(), rail), (r.cx(), r.bottom())]);
            }
        }
        let label_y = sata[0].2.bottom() + 18.0;
        let mut ends = vec![B::Psu];
        ends.extend(sata.iter().map(|s| B::Disk(s.0)));
        bus(BusId::SataPower, K::Power, paths, false, ends, Some(On(222.0, label_y)));
    }

    // ---- Data ----
    bus(
        BusId::Memory,
        K::Memory,
        vec![vec![(CPU.right(), 90.0), (RAM.x, 90.0)], vec![(CPU.right(), 106.0), (RAM.x, 106.0)]],
        true,
        vec![B::Cpu, B::Ram],
        Some(On((CPU.right() + RAM.x) / 2.0, 74.0)),
    );
    bus(BusId::Pcie, K::Pcie, vec![vec![(GPU.cx(), CPU.bottom()), (GPU.cx(), GPU.y)]], true, vec![B::Cpu, B::Gpu], Some(On(GPU.cx(), (CPU.bottom() + GPU.y) / 2.0)));
    for (n, (i, r)) in m2.iter().enumerate() {
        bus(
            BusId::Nvme(*i),
            K::Pcie,
            vec![vec![(CPU.right(), 130.0), (822.0, 130.0), (822.0, r.cy()), (r.x, r.cy())]],
            true,
            vec![B::Cpu, B::Disk(*i)],
            (n == 0).then_some(Start(828.0, 178.0)),
        );
    }
    bus(
        BusId::ChipLink,
        K::Pcie,
        vec![vec![(CPU.right(), 146.0), (796.0, 146.0), (796.0, chip.y + 20.0), (chip.right(), chip.y + 20.0)]],
        true,
        vec![B::Cpu, B::Chipset],
        Some(On(796.0, chip.y - 22.0)),
    );
    for (id, block, r, on) in [(BusId::Net, B::Net, net, true), (BusId::Audio, B::Audio, audio, has_audio)] {
        if on {
            let y0 = chip.y + 52.0;
            bus(id, K::Io, vec![vec![(chip.right(), y0), (852.0, y0), (852.0, r.cy()), (r.x, r.cy())]], true, vec![B::Chipset, block], None);
        }
    }
    for (i, row, r) in &under {
        let is_usb = m.disks[*i].link != Link::Sata;
        // USB har sin egen skinne over SATA-skinnen, så de ikke blandes.
        let (x0, level) = if is_usb { (640.0, 24.0) } else { (600.0, 14.0) };
        let rail = |row: usize| row_y(row) - level;
        let mut p = vec![(x0, chip.bottom()), (x0, rail(0))];
        if *row > 0 {
            let side = if is_usb { FRAME_R + 12.0 } else { FRAME_X - 16.0 };
            p.extend([(side, rail(0)), (side, rail(*row))]);
        }
        p.extend([(r.cx(), rail(*row)), (r.cx(), r.y)]);
        bus(BusId::Disk(*i), K::Io, vec![p], true, vec![B::Chipset, B::Disk(*i)], None);
    }

    // ---- Luft ----
    let air_y = COOLER.cy();
    bus(
        BusId::AirIn,
        K::AirIn,
        vec![vec![(INTAKE.x, air_y), (COOLER.right(), air_y)], vec![(790.0, air_y), (790.0, FANS.cy()), (FANS.right(), FANS.cy())]],
        false,
        vec![B::Intake, B::CpuCooler, B::GpuFans],
        None,
    );
    bus(
        BusId::AirOut,
        K::AirOut,
        vec![vec![(COOLER.x, air_y), (502.0, air_y), (502.0, EXHAUST.cy()), (EXHAUST.right(), EXHAUST.cy())], vec![(FANS.x, FANS.cy()), (502.0, FANS.cy()), (502.0, air_y)]],
        false,
        vec![B::CpuCooler, B::GpuFans, B::Exhaust],
        None,
    );

    blocks.retain(|b| block_in(b.id, layer));
    buses.retain(|b: &Bus| bus_in(b.kind, layer));
    let mut bounds = board;
    for b in &blocks {
        bounds = bounds.union(&b.r);
    }
    for (x, y) in buses.iter().flat_map(|b| b.paths.iter().flatten()) {
        bounds = bounds.union(&Rect::new(*x, *y, 0.0, 0.0));
    }
    Diagram { blocks, buses, board, bounds }
}

/// Avstanden fra et punkt til en linje av rette stykker.
pub fn distance(p: Pt, path: &[Pt]) -> f32 {
    path.windows(2)
        .map(|s| {
            let ((x0, y0), (x1, y1)) = (s[0], s[1]);
            let (dx, dy) = (x1 - x0, y1 - y0);
            let len = dx * dx + dy * dy;
            let f = if len > 0.0 { (((p.0 - x0) * dx + (p.1 - y0) * dy) / len).clamp(0.0, 1.0) } else { 0.0 };
            ((p.0 - x0 - dx * f).powi(2) + (p.1 - y0 - dy * f).powi(2)).sqrt()
        })
        .fold(f32::INFINITY, f32::min)
}

impl Diagram {
    pub fn block(&self, id: BlockId) -> Option<&Block> {
        self.blocks.iter().find(|b| b.id == id)
    }

    /// Det som ligger under punktet: blokker først, så nærmeste buss innenfor `tol`.
    pub fn hit(&self, p: Pt, tol: f32) -> Option<Hit> {
        if let Some(b) = self.blocks.iter().find(|b| b.r.contains(p)) {
            return Some(Hit::Block(b.id));
        }
        self.buses
            .iter()
            .map(|b| (b.id, b.paths.iter().map(|l| distance(p, l)).fold(f32::INFINITY, f32::min)))
            .filter(|(_, d)| *d <= tol)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| Hit::Bus(id))
    }

    pub fn has(&self, h: Hit) -> bool {
        match h {
            Hit::Block(id) => self.block(id).is_some(),
            Hit::Bus(id) => self.buses.iter().any(|b| b.id == id),
        }
    }

    /// Er delen den som er valgt, eller koblet til den?
    pub fn related(&self, focus: Hit, part: Hit) -> bool {
        if focus == part {
            return true;
        }
        let ends = |id: BusId| self.buses.iter().find(|b| b.id == id).map(|b| b.ends.as_slice()).unwrap_or_default();
        match (focus, part) {
            (Hit::Block(b), Hit::Bus(l)) | (Hit::Bus(l), Hit::Block(b)) => ends(l).contains(&b),
            (Hit::Block(a), Hit::Block(b)) => self.buses.iter().any(|l| l.ends.contains(&a) && l.ends.contains(&b)),
            _ => false,
        }
    }

    /// Nærmeste blokk i en retning (piltastene). Uten valg: prosessoren.
    pub fn neighbour(&self, from: Option<BlockId>, dx: f32, dy: f32) -> Option<BlockId> {
        let Some(a) = from.and_then(|f| self.block(f)) else { return self.block(BlockId::Cpu).map(|b| b.id) };
        self.blocks
            .iter()
            .filter(|b| b.id != a.id)
            .filter_map(|b| {
                let (vx, vy) = (b.r.cx() - a.r.cx(), b.r.cy() - a.r.cy());
                let along = vx * dx + vy * dy;
                let across = (vx * dy).abs() + (vy * dx).abs();
                (along > 4.0).then_some((b.id, along + across * 2.0))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|b| b.0)
    }
}

// ---------------------------------------------------------------- Utsnittet

/// Utsnittet: skjerm = skjema × `zoom` + (`ox`, `oy`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub zoom: f32,
    pub ox: f32,
    pub oy: f32,
}

pub const ZOOM_MIN: f32 = 0.3;
pub const ZOOM_MAX: f32 = 4.0;

impl View {
    /// Hele `b` midt i flata (`w` × `h`) med `pad` px luft.
    pub fn fit(b: &Rect, w: f32, h: f32, pad: f32) -> View {
        let z = ((w - 2.0 * pad) / b.w).min((h - 2.0 * pad) / b.h).clamp(ZOOM_MIN, 1.5);
        View { zoom: z, ox: (w - b.w * z) / 2.0 - b.x * z, oy: (h - b.h * z) / 2.0 - b.y * z }
    }

    pub fn world(&self, p: Pt) -> Pt {
        ((p.0 - self.ox) / self.zoom, (p.1 - self.oy) / self.zoom)
    }

    pub fn screen(&self, p: Pt) -> Pt {
        (p.0 * self.zoom + self.ox, p.1 * self.zoom + self.oy)
    }

    /// Zoomer rundt et punkt på skjermen: det under musa blir stående.
    pub fn zoomed(&self, at: Pt, factor: f32) -> View {
        let w = self.world(at);
        let zoom = (self.zoom * factor).clamp(ZOOM_MIN, ZOOM_MAX);
        View { zoom, ox: at.0 - w.0 * zoom, oy: at.1 - w.1 * zoom }
    }

    /// Flytter utsnittet, men lar alltid litt av skjemaet være synlig.
    pub fn panned(&self, dx: f32, dy: f32, b: &Rect, w: f32, h: f32) -> View {
        let keep = 80.0;
        let clamp = |v: f32, lo: f32, hi: f32| if lo <= hi { v.clamp(lo, hi) } else { v };
        View {
            zoom: self.zoom,
            ox: clamp(self.ox + dx, keep - b.right() * self.zoom, w - keep - b.x * self.zoom),
            oy: clamp(self.oy + dy, keep - b.bottom() * self.zoom, h - keep - b.y * self.zoom),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schematic::model::DiskDev;
    use rigg_core::power::DiskKind;

    fn machine(links: &[Link]) -> Machine {
        Machine {
            audio: vec!["HD Audio".into()],
            disks: links
                .iter()
                .enumerate()
                .map(|(i, l)| DiskDev { id: format!("d{i}"), name: format!("sd{i}"), model: "M".into(), kind: DiskKind::Ssd, link: *l, speed: None, size: None })
                .collect(),
            ..Default::default()
        }
    }

    fn typical() -> Machine {
        machine(&[Link::Nvme, Link::Sata, Link::Sata, Link::Sata, Link::Usb])
    }

    fn many() -> Machine {
        machine(&[Link::Nvme, Link::Nvme, Link::Nvme, Link::Sata, Link::Sata, Link::Sata, Link::Sata, Link::Sata, Link::Sata, Link::Usb, Link::Other])
    }

    #[test]
    fn blokkene_overlapper_aldri() {
        for m in [Machine::default(), typical(), many()] {
            for (l, _) in LAYERS {
                let d = build(&m, l);
                for (i, a) in d.blocks.iter().enumerate() {
                    for b in &d.blocks[i + 1..] {
                        assert!(!a.r.overlaps(&b.r), "{:?} og {:?} overlapper i {l:?}", a.id, b.id);
                    }
                }
            }
        }
    }

    #[test]
    fn hver_disk_har_sin_blokk_og_rett_buss() {
        let m = typical();
        let d = build(&m, Layer::Data);
        assert_eq!(d.blocks.iter().filter(|b| matches!(b.id, BlockId::Disk(_))).count(), 5);
        let nvme = d.buses.iter().find(|b| b.id == BusId::Nvme(0)).unwrap();
        assert_eq!(nvme.ends, vec![BlockId::Cpu, BlockId::Disk(0)]);
        for i in 1..5 {
            assert_eq!(d.buses.iter().find(|b| b.id == BusId::Disk(i)).unwrap().ends, vec![BlockId::Chipset, BlockId::Disk(i)]);
        }
        // USB-disken får strøm over USB, ikke fra SATA-kabelen.
        let p = build(&m, Layer::Power);
        let sata = p.buses.iter().find(|b| b.id == BusId::SataPower).unwrap();
        assert!(!sata.ends.contains(&BlockId::Disk(4)) && sata.ends.contains(&BlockId::Disk(3)));
        // Uten SATA-disker finnes ikke kabelen, og uten lydkort ikke lydblokken.
        let empty = build(&Machine::default(), Layer::All);
        assert!(empty.buses.iter().all(|b| b.id != BusId::SataPower && b.id != BusId::Audio));
        assert!(empty.block(BlockId::Audio).is_none());
    }

    #[test]
    fn lagene_viser_bare_sitt() {
        let m = typical();
        assert!(build(&m, Layer::Power).buses.iter().all(|b| b.kind == BusKind::Power));
        assert!(build(&m, Layer::Data).buses.iter().all(|b| matches!(b.kind, BusKind::Memory | BusKind::Pcie | BusKind::Io)));
        assert!(build(&m, Layer::Data).block(BlockId::Psu).is_none());
        let t = build(&m, Layer::Thermal);
        assert_eq!(t.buses.len(), 2);
        assert!(t.block(BlockId::GpuFans).is_some() && t.block(BlockId::Wall).is_none());
        assert!(build(&m, Layer::All).block(BlockId::Intake).is_none());
        for (l, id) in LAYERS {
            assert_eq!(Layer::from_id(id), l);
            assert_eq!(l.id(), id);
        }
    }

    /// Endene på en buss står på kanten av blokkene den går mellom.
    #[test]
    fn bussene_ender_på_blokkene() {
        for m in [typical(), many()] {
            for (l, _) in LAYERS {
                let d = build(&m, l);
                for b in &d.buses {
                    for e in &b.ends {
                        let r = d.block(*e).unwrap_or_else(|| panic!("{:?} mangler {e:?} i {l:?}", b.id)).r;
                        if *e == BlockId::Board {
                            continue;
                        }
                        let touch = b.paths.iter().flat_map(|p| [p[0], p[p.len() - 1]]).any(|p| {
                            let on_x = (p.0 - r.x).abs() < 0.5 || (p.0 - r.right()).abs() < 0.5;
                            let on_y = (p.1 - r.y).abs() < 0.5 || (p.1 - r.bottom()).abs() < 0.5;
                            r.contains(p) && (on_x || on_y)
                        });
                        assert!(touch, "{:?} når ikke {e:?} i {l:?}", b.id);
                    }
                    // Bare vannrette og loddrette stykker.
                    for s in b.paths.iter().flat_map(|p| p.windows(2)) {
                        assert!(s[0].0 == s[1].0 || s[0].1 == s[1].1, "{:?} har et skrått stykke", b.id);
                    }
                }
            }
        }
    }

    /// Ingen buss går tvers gjennom en blokk den ikke er koblet til.
    #[test]
    fn bussene_går_utenom_blokkene() {
        for m in [typical(), many()] {
            for (l, _) in LAYERS {
                let d = build(&m, l);
                for b in &d.buses {
                    for k in d.blocks.iter() {
                        let r = Rect::new(k.r.x + 1.0, k.r.y + 1.0, k.r.w - 2.0, k.r.h - 2.0);
                        for s in b.paths.iter().flat_map(|p| p.windows(2)) {
                            let seg = Rect::new(s[0].0.min(s[1].0) - 0.1, s[0].1.min(s[1].1) - 0.1, (s[0].0 - s[1].0).abs() + 0.2, (s[0].1 - s[1].1).abs() + 0.2);
                            assert!(!seg.overlaps(&r), "{:?} går gjennom {:?} i {l:?}", b.id, k.id);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn treff_på_blokk_og_buss() {
        let d = build(&typical(), Layer::All);
        assert_eq!(d.hit((CPU.cx(), CPU.cy()), 6.0), Some(Hit::Block(BlockId::Cpu)));
        assert_eq!(d.hit((GPU.cx() + 4.0, 200.0), 6.0), Some(Hit::Bus(BusId::Pcie)));
        assert_eq!(d.hit((GPU.cx() + 14.0, 200.0), 6.0), None);
        assert_eq!(d.hit((400.0, GPU.cy() + 2.0), 6.0), Some(Hit::Bus(BusId::PcieAux)));
        assert_eq!(d.hit((-500.0, -500.0), 6.0), None);
        assert!(d.related(Hit::Block(BlockId::Cpu), Hit::Bus(BusId::Pcie)));
        assert!(d.related(Hit::Bus(BusId::Pcie), Hit::Block(BlockId::Gpu)));
        assert!(d.related(Hit::Block(BlockId::Cpu), Hit::Block(BlockId::Ram)));
        assert!(!d.related(Hit::Block(BlockId::Ram), Hit::Bus(BusId::Pcie)));
        assert!(!build(&typical(), Layer::Thermal).has(Hit::Bus(BusId::Pcie)));
    }

    #[test]
    fn utsnittet_zoomer_rundt_musa() {
        let d = build(&typical(), Layer::All);
        let v = View::fit(&d.bounds, 1200.0, 650.0, 16.0);
        let (a, b) = (v.screen((d.bounds.x, d.bounds.y)), v.screen((d.bounds.right(), d.bounds.bottom())));
        assert!(a.0 >= 15.9 && a.1 >= 15.9 && b.0 <= 1184.1 && b.1 <= 634.1);
        let at = (300.0, 200.0);
        let before = v.world(at);
        let z = v.zoomed(at, 1.7);
        let after = z.world(at);
        assert!((before.0 - after.0).abs() < 0.01 && (before.1 - after.1).abs() < 0.01);
        assert_eq!(v.zoomed(at, 1000.0).zoom, ZOOM_MAX);
        assert_eq!(v.zoomed(at, 0.0001).zoom, ZOOM_MIN);
        // Skjemaet kan ikke dras helt ut av syne.
        let p = v.panned(1e6, -1e6, &d.bounds, 1200.0, 650.0);
        assert!(p.screen((d.bounds.x, 0.0)).0 <= 1120.1);
        assert!(p.screen((0.0, d.bounds.bottom())).1 >= 79.9);
    }

    #[test]
    fn piltastene_går_til_naboen() {
        let d = build(&typical(), Layer::All);
        assert_eq!(d.neighbour(None, 1.0, 0.0), Some(BlockId::Cpu));
        assert_eq!(d.neighbour(Some(BlockId::Cpu), 1.0, 0.0), Some(BlockId::Ram));
        assert_eq!(d.neighbour(Some(BlockId::Cpu), 0.0, 1.0), Some(BlockId::Gpu));
        assert_eq!(d.neighbour(Some(BlockId::Gpu), 0.0, 1.0), Some(BlockId::Chipset));
        assert_eq!(d.neighbour(Some(BlockId::Cpu), -1.0, 0.0), Some(BlockId::Vrm));
    }
}
