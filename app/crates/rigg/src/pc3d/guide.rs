//! Byggeveiledningen: rekkefølgen PC-en settes sammen i, og hvor hver del
//! kommer fra. Ren logikk, delt av 3D ([`super::guide3d`]), 2D
//! ([`super::guide2d`]) og siden.
//!
//! Hver bit i modellen hører til ett trinn, gitt av delen og laget den sitter
//! i. Rekkefølgen er den samme for alle maskiner; trinn uten deler i oppsettet
//! faller ut. Demontering er de samme trinnene baklengs.
//!
//! De første trinnene skjer utenfor kabinettet. Da står hovedkortet et stykke
//! ut fra plassen sin ([`PARK`]), kabinettet kommer til, og kortet settes inn
//! med delene på.

use super::layout::{self, Layer};
use super::{Comp, Config, Mount, model};
use rigg_core::tr;

/// Trinnene i byggerekkefølgen. Rekkefølgen her er rekkefølgen de vises i.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Id {
    Board,
    Cpu,
    Nvme,
    Covers,
    Ram,
    Case,
    /// Hovedkortet settes inn, med alt som står i det.
    Mount,
    Psu,
    Hdd,
    Ssd,
    Fans,
    Radiator,
    Pump,
    Air,
    Gpu,
    Cables,
    Shroud,
    Back,
    Panels,
    Glass,
}

const ALL: [Id; 20] = [
    Id::Board,
    Id::Cpu,
    Id::Nvme,
    Id::Covers,
    Id::Ram,
    Id::Case,
    Id::Mount,
    Id::Psu,
    Id::Hdd,
    Id::Ssd,
    Id::Fans,
    Id::Radiator,
    Id::Pump,
    Id::Air,
    Id::Gpu,
    Id::Cables,
    Id::Shroud,
    Id::Back,
    Id::Panels,
    Id::Glass,
];

/// Et trinn: delene som tilføres og antallet av hver, hoveddelen først.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub id: Id,
    pub parts: Vec<(Comp, usize)>,
}

/// Hvor langt ut fra kabinettet hovedkortet står mens det klargjøres (mm).
pub const PARK: f64 = 250.0;

/// Trinnene for et oppsett, i byggerekkefølge.
pub fn plan(cfg: &Config) -> Vec<Step> {
    let board = layout::board(cfg.form);
    let rad = layout::radiator(cfg.radiator);
    let front = if front_fans(cfg) { model::front_fans(&layout::case(cfg.form), cfg.form).len() } else { 0 };
    ALL.into_iter()
        .filter_map(|id| {
            let parts = match id {
                Id::Board | Id::Mount => vec![(Comp::Board, 1)],
                Id::Cpu => vec![(Comp::Cpu, 1)],
                Id::Nvme => vec![(Comp::Nvme, cfg.nvme.into())],
                Id::Covers => vec![(Comp::M2, board.m2.len())],
                Id::Ram => vec![(Comp::Ram, cfg.units(Comp::Ram).into())],
                Id::Case | Id::Back => vec![(Comp::Case, 1)],
                Id::Psu => vec![(Comp::Psu, 1)],
                Id::Hdd => vec![(Comp::Hdd, cfg.hdd.into())],
                Id::Ssd => vec![(Comp::Ssd, cfg.ssd.into())],
                Id::Fans => vec![(Comp::Fans, usize::from(cfg.mount != Mount::Rear) + front)],
                Id::Radiator if cfg.aio => vec![(Comp::Radiator, 1), (Comp::Push, rad.fans), (Comp::Pull, if cfg.push_pull { rad.fans } else { 0 })],
                Id::Pump if cfg.aio => vec![(Comp::Pump, 1), (Comp::Hoses, 2)],
                Id::Air if !cfg.aio => vec![(Comp::AirCooler, 1)],
                Id::Gpu => vec![(Comp::Gpu, usize::from(cfg.gpu_fans > 0))],
                // Pluggene som settes i: 24-pins, EPS og skjermkortets.
                Id::Cables => vec![(Comp::Cables, 1 + board.eps.len() + usize::from(cfg.gpu_fans > 0))],
                Id::Shroud => vec![(Comp::Shroud, usize::from(cfg.shroud))],
                Id::Panels => vec![(Comp::Top, 1), (Comp::Front, 1)],
                Id::Glass => vec![(Comp::Glass, 1)],
                Id::Radiator | Id::Pump | Id::Air => vec![],
            };
            let parts: Vec<_> = parts.into_iter().filter(|p| p.1 > 0).collect();
            (!parts.is_empty()).then_some(Step { id, parts })
        })
        .collect()
}

/// Viftene foran står der bare når radiatoren ikke gjør det.
fn front_fans(cfg: &Config) -> bool {
    cfg.mount != Mount::Front
}

/// Trinnet en bit i modellen kommer på plass i.
pub fn id_of(c: Comp, layer: Layer, cfg: &Config) -> Id {
    match c {
        Comp::Cables => return Id::Cables,
        Comp::Hoses => return Id::Pump,
        _ => {}
    }
    match layer {
        Layer::Board | Layer::Lift(_) => Id::Board,
        Layer::Cpu => Id::Cpu,
        Layer::Nvme => Id::Nvme,
        Layer::M2Cover => Id::Covers,
        Layer::Ram(_) => Id::Ram,
        Layer::Frame => Id::Case,
        Layer::Psu => Id::Psu,
        Layer::Hdd(_) => Id::Hdd,
        Layer::Ssd(_) => Id::Ssd,
        Layer::FanFront | Layer::FanRear => Id::Fans,
        Layer::Push | Layer::Rad | Layer::Pull => Id::Radiator,
        Layer::Cooler if cfg.aio => Id::Pump,
        Layer::Cooler => Id::Air,
        Layer::Gpu => Id::Gpu,
        Layer::Shroud => Id::Shroud,
        Layer::Back => Id::Back,
        Layer::Front | Layer::Top => Id::Panels,
        Layer::Glass => Id::Glass,
    }
}

impl Id {
    /// Settes sammen på hovedkortet før det står i kabinettet.
    pub fn bench(self) -> bool {
        self < Id::Case
    }

    /// Hører biten til trinnet, enten den tilføres eller flyttes?
    pub fn takes(self, piece: Id) -> bool {
        piece == self || (self == Id::Mount && piece.bench())
    }

    /// Den faste ID-en (skjermbilder og tester).
    pub fn key(self) -> &'static str {
        match self {
            Id::Board => "board",
            Id::Cpu => "cpu",
            Id::Nvme => "nvme",
            Id::Covers => "covers",
            Id::Ram => "ram",
            Id::Case => "case",
            Id::Mount => "mount",
            Id::Psu => "psu",
            Id::Hdd => "hdd",
            Id::Ssd => "ssd",
            Id::Fans => "fans",
            Id::Radiator => "radiator",
            Id::Pump => "pump",
            Id::Air => "air",
            Id::Gpu => "gpu",
            Id::Cables => "cables",
            Id::Shroud => "shroud",
            Id::Back => "back",
            Id::Panels => "panels",
            Id::Glass => "glass",
        }
    }

    pub fn from_key(k: &str) -> Option<Id> {
        ALL.into_iter().find(|i| i.key() == k)
    }
}

/// Der et lag starter i trinnet sitt, regnet fra plassen det skal på (mm).
pub fn from(layer: Layer, cfg: &Config) -> [f64; 3] {
    match layer {
        Layer::Cpu => [0.0, 0.0, 78.0],
        // Kontaktkanten går inn i sporet først.
        Layer::Nvme => [34.0, 0.0, 42.0],
        Layer::M2Cover => [0.0, 0.0, 62.0],
        Layer::Ram(_) => [0.0, 0.0, 92.0],
        Layer::Frame => [0.0, 0.0, -230.0],
        Layer::Psu => [-190.0, 0.0, 0.0],
        Layer::Hdd(_) => [0.0, 0.0, 215.0],
        Layer::Ssd(_) => [0.0, 0.0, 170.0],
        Layer::FanRear => [0.0, 0.0, 170.0],
        Layer::FanFront => [120.0, 0.0, 0.0],
        // Den ytterste går lengst, så pakken lukkes utenfra.
        Layer::Push if cfg.mount == Mount::Rear => [-120.0, 0.0, 0.0],
        Layer::Rad if cfg.mount == Mount::Rear => [-172.0, 0.0, 0.0],
        Layer::Pull if cfg.mount == Mount::Rear => [-224.0, 0.0, 0.0],
        Layer::Push => if cfg.mount == Mount::Top { [0.0, 120.0, 0.0] } else { [240.0, 0.0, 0.0] },
        Layer::Rad => if cfg.mount == Mount::Top { [0.0, 172.0, 0.0] } else { [186.0, 0.0, 0.0] },
        Layer::Pull => if cfg.mount == Mount::Top { [0.0, 224.0, 0.0] } else { [132.0, 0.0, 0.0] },
        Layer::Cooler => [0.0, 0.0, 180.0],
        Layer::Gpu => [0.0, 0.0, 200.0],
        Layer::Shroud => [0.0, 0.0, 240.0],
        Layer::Back => [0.0, 0.0, -130.0],
        Layer::Front => [140.0, 0.0, 0.0],
        Layer::Top => [0.0, 100.0, 0.0],
        Layer::Glass => [0.0, 0.0, 210.0],
        Layer::Board | Layer::Lift(_) => [0.0; 3],
    }
}

/// Når i trinnet et lag beveger seg (0–1). Like deler går én om gangen, de
/// innerste først.
fn span(layer: Layer, cfg: &Config) -> (f64, f64) {
    let one = |i: usize, n: usize| {
        let wait = if n > 1 { 0.5 * i as f64 / (n - 1) as f64 } else { 0.0 };
        (wait, wait + if n > 1 { 0.5 } else { 1.0 })
    };
    match layer {
        Layer::Ram(i) => one(i.into(), cfg.units(Comp::Ram).into()),
        Layer::Ssd(i) => one(i.into(), cfg.ssd.into()),
        Layer::Hdd(i) => {
            let (i, n, rows) = (usize::from(i), usize::from(cfg.hdd), layout::hdd_rows(cfg.hdd));
            let back = n.saturating_sub(rows);
            one(if i >= rows { i - rows } else { i + back }, n)
        }
        _ => (0.0, 1.0),
    }
}

/// Når i trinnet et lag er framme.
pub fn ends(layer: Layer, cfg: &Config) -> f64 {
    span(layer, cfg).1
}

/// Hvor langt et lag har kommet når trinnet står på `t` (0 ute, 1 på plass).
pub fn progress(layer: Layer, cfg: &Config, t: f64) -> f64 {
    let s = span(layer, cfg);
    layout::ease((t - s.0) / (s.1 - s.0))
}

/// Forskyvningen til en bit når trinnet `id` står på `t`. `None` når den ikke
/// er tilført ennå.
pub fn shift(id: Id, t: f64, c: Comp, layer: Layer, cfg: &Config) -> Option<[f64; 3]> {
    let mine = id_of(c, layer, cfg);
    if mine > id {
        return None;
    }
    let mut v = [0.0; 3];
    if mine.bench() {
        v[2] = if id < Id::Mount { PARK } else if id == Id::Mount { PARK * (1.0 - layout::ease(t)) } else { 0.0 };
    }
    if mine == id && !matches!(c, Comp::Cables | Comp::Hoses) {
        let k = 1.0 - progress(layer, cfg, t);
        for (v, d) in v.iter_mut().zip(from(layer, cfg)) {
            *v += d * k;
        }
    }
    Some(v)
}

/// Lagene som går samme vei i et trinn. Hver gruppe får sin egen pil.
pub fn groups(id: Id, cfg: &Config) -> Vec<Vec<Layer>> {
    let n = |c: Comp| cfg.units(c);
    match id {
        // Kabinettet kommer til bakfra; en pil der ville stått bak alt.
        Id::Board | Id::Case | Id::Cables => vec![],
        Id::Cpu => vec![vec![Layer::Cpu]],
        Id::Nvme => vec![vec![Layer::Nvme]],
        Id::Covers => vec![vec![Layer::M2Cover]],
        Id::Ram => vec![(0..n(Comp::Ram)).map(Layer::Ram).collect()],
        Id::Mount => vec![vec![Layer::Board]],
        Id::Psu => vec![vec![Layer::Psu]],
        Id::Hdd => vec![(0..cfg.hdd).map(Layer::Hdd).collect()],
        Id::Ssd => vec![(0..cfg.ssd).map(Layer::Ssd).collect()],
        Id::Fans if cfg.mount == Mount::Rear => vec![vec![Layer::FanFront]],
        Id::Fans if front_fans(cfg) => vec![vec![Layer::FanRear], vec![Layer::FanFront]],
        Id::Fans => vec![vec![Layer::FanRear]],
        Id::Radiator if cfg.push_pull => vec![vec![Layer::Push, Layer::Rad, Layer::Pull]],
        Id::Radiator => vec![vec![Layer::Push, Layer::Rad]],
        Id::Pump | Id::Air => vec![vec![Layer::Cooler]],
        Id::Gpu => vec![vec![Layer::Gpu]],
        Id::Shroud => vec![vec![Layer::Shroud]],
        Id::Back => vec![vec![Layer::Back]],
        Id::Panels => vec![vec![Layer::Top], vec![Layer::Front]],
        Id::Glass => vec![vec![Layer::Glass]],
    }
}

/// Vinkelen trinnet vises i til du vrir selv (yaw og pitch i grader).
pub fn view(id: Id) -> (f32, f32) {
    match id {
        // Bakplaten sitter på den andre siden.
        Id::Back => (152.0, 14.0),
        _ if id.bench() => (30.0, 24.0),
        Id::Psu => (-28.0, 14.0),
        Id::Panels => (40.0, 24.0),
        _ => (33.0, 15.0),
    }
}

/// Et trinn som spilles av: hvor langt delene har kommet, og hvilken vei.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Play {
    pub id: Id,
    /// Demontering: delene går ut i stedet for inn.
    pub apart: bool,
    /// 0 ute, 1 på plass.
    pub t: f64,
    pub goal: f64,
    /// Sekunder til bevegelsen starter.
    pub wait: f64,
    /// Hvor langt delene i trinnet er tonet inn (0–1).
    pub seen: f64,
}

/// Hvor lenge delen står stille før den flytter seg, og hvor lenge den går.
const HOLD: f64 = 0.45;
const GO: f64 = 1.25;

impl Play {
    /// Starter trinnet. Uten bevegelse står delene utenfor plassen sin, så
    /// pilene viser hvor de skal.
    pub fn new(id: Id, apart: bool, full: bool) -> Play {
        if id == Id::Board {
            return Play { id, apart, t: 1.0, goal: 1.0, wait: 0.0, seen: if full && !apart { 0.0 } else { 1.0 } };
        }
        if !full {
            return Play { id, apart, t: 0.0, goal: 0.0, wait: 0.0, seen: 1.0 };
        }
        let (t, goal) = if apart { (1.0, 0.0) } else { (0.0, 1.0) };
        Play { id, apart, t, goal, wait: HOLD, seen: if apart { 1.0 } else { 0.0 } }
    }

    /// Setter delene der glideren står.
    pub fn put(&mut self, t: f64) {
        self.t = t.clamp(0.0, 1.0);
        self.goal = self.t;
        self.wait = 0.0;
        self.seen = 1.0;
    }

    /// Ett steg. `true` når noe er flyttet.
    pub fn tick(&mut self, dt: f64, full: bool) -> bool {
        let before = *self;
        if !full {
            self.t = self.goal;
            self.seen = 1.0;
            return *self != before;
        }
        self.seen = (self.seen + dt / 0.25).min(1.0);
        if self.wait > 0.0 {
            self.wait = (self.wait - dt).max(0.0);
        } else if self.t != self.goal {
            let d = self.goal - self.t;
            self.t = if d.abs() <= dt / GO { self.goal } else { self.t + d.signum() * dt / GO };
        }
        *self != before
    }

    /// Hvor tydelig pilene og linjene er. De viser veien inn, og blekner når
    /// delen er på plass.
    pub fn hint(&self) -> f64 {
        if self.apart { self.seen } else { self.seen * (1.0 - layout::ease((self.t - 0.84) / 0.16)) }
    }

    /// Biten hører til trinnet som vises.
    pub fn takes(&self, c: Comp, layer: Layer, cfg: &Config) -> bool {
        self.id.takes(id_of(c, layer, cfg))
    }

    pub fn shift(&self, c: Comp, layer: Layer, cfg: &Config) -> Option<[f64; 3]> {
        shift(self.id, self.t, c, layer, cfg)
    }

    /// Der en bit står, også når den ikke er tilført ennå: da er det plassen
    /// den skal på, som er ute på benken til hovedkortet er satt inn.
    pub fn stand(&self, c: Comp, layer: Layer, cfg: &Config) -> [f64; 3] {
        let ahead = if id_of(c, layer, cfg).bench() && self.id < Id::Mount { PARK } else { 0.0 };
        self.shift(c, layer, cfg).unwrap_or([0.0, 0.0, ahead])
    }
}

// ---------------------------------------------------------------- tekstene

/// Navnet på trinnet.
pub fn title(id: Id) -> &'static str {
    match id {
        Id::Board => Comp::Board.name(),
        Id::Cpu => Comp::Cpu.name(),
        Id::Nvme => Comp::Nvme.name(),
        Id::Covers => tr!("M.2-deksler"),
        Id::Ram => Comp::Ram.name(),
        Id::Case => Comp::Case.name(),
        Id::Mount => tr!("Hovedkortet i kabinettet"),
        Id::Psu => Comp::Psu.name(),
        Id::Hdd => Comp::Hdd.name(),
        Id::Ssd => Comp::Ssd.name(),
        Id::Fans => Comp::Fans.name(),
        Id::Radiator => tr!("Radiator og vifter"),
        Id::Pump => tr!("Pumpe og slanger"),
        Id::Air => Comp::AirCooler.name(),
        Id::Gpu => Comp::Gpu.name(),
        Id::Cables => Comp::Cables.name(),
        Id::Shroud => Comp::Shroud.name(),
        Id::Back => tr!("Bakplate"),
        Id::Panels => tr!("Topp og front"),
        Id::Glass => Comp::Glass.name(),
    }
}

/// Navnet på en del slik den heter i trinnet.
pub fn part_name(id: Id, c: Comp) -> &'static str {
    match id {
        Id::Covers | Id::Back => title(id),
        Id::Mount => tr!("Hovedkortet med delene på"),
        _ => c.name(),
    }
}

/// Hvor delen skal.
pub fn place(id: Id, cfg: &Config) -> &'static str {
    match id {
        Id::Board => tr!("Flatt på et rent og fast underlag"),
        Id::Cpu => tr!("Sokkelen på hovedkortet"),
        Id::Nvme => tr!("M.2-sporet på hovedkortet"),
        Id::Covers => tr!("Over M.2-sporene"),
        Id::Ram => tr!("Minnesporene ved siden av sokkelen"),
        Id::Case => tr!("Åpent, uten sideglass, front og topp"),
        Id::Mount => tr!("På avstandsskruene i kabinettet"),
        Id::Psu => tr!("Nederst bak"),
        Id::Hdd => tr!("Diskburet nederst foran"),
        Id::Ssd => tr!("På platen ved siden av hovedkortet"),
        Id::Fans if cfg.mount == Mount::Rear => tr!("Foran i kabinettet"),
        Id::Fans if front_fans(cfg) => tr!("Bak og foran"),
        Id::Fans => tr!("Bak"),
        Id::Radiator if cfg.mount == Mount::Top => tr!("I toppen av kabinettet"),
        Id::Radiator if cfg.mount == Mount::Rear => tr!("Bak"),
        Id::Radiator => tr!("Foran i kabinettet"),
        Id::Pump | Id::Air => tr!("Oppå prosessoren"),
        Id::Gpu => tr!("Det øverste PCIe-sporet"),
        Id::Cables if cfg.gpu_fans > 0 => tr!("Hovedkortet og skjermkortet"),
        Id::Cables => tr!("Hovedkortet"),
        Id::Shroud => tr!("Over strømforsyningen og diskburet"),
        Id::Back => tr!("Bak hovedkortplaten"),
        Id::Panels => tr!("Oppå og foran"),
        Id::Glass => tr!("Siden mot hovedkortet"),
    }
}

/// Veien delen går på plass.
pub fn way(id: Id, cfg: &Config) -> &'static str {
    match id {
        Id::Board | Id::Case => tr!("Står klart"),
        Id::Cpu | Id::Covers | Id::Ram | Id::Pump | Id::Air => tr!("Rett ned mot hovedkortet"),
        Id::Nvme => tr!("Inn i sporet, så ned mot kortet"),
        Id::Mount | Id::Hdd | Id::Ssd | Id::Gpu | Id::Shroud | Id::Glass => tr!("Inn fra glassiden"),
        Id::Psu => tr!("Inn bakfra"),
        Id::Fans if cfg.mount == Mount::Rear => tr!("Inn forfra"),
        Id::Fans if front_fans(cfg) => tr!("Fra glassiden bak, forfra foran"),
        Id::Fans => tr!("Inn fra glassiden"),
        Id::Radiator if cfg.mount == Mount::Top => tr!("Ned ovenfra"),
        Id::Radiator if cfg.mount == Mount::Rear => tr!("Inn bakfra"),
        Id::Radiator => tr!("Inn forfra"),
        Id::Cables => tr!("Gjennom platen og inn i kontaktene"),
        Id::Back => tr!("Fra baksiden"),
        Id::Panels => tr!("Ovenfra og forfra"),
    }
}

/// Veien ut når maskinen tas fra hverandre.
pub fn way_out(id: Id, cfg: &Config) -> &'static str {
    match id {
        Id::Board => tr!("Står igjen"),
        Id::Case => tr!("Settes til side"),
        Id::Cpu | Id::Covers | Id::Ram | Id::Pump | Id::Air => tr!("Rett ut fra hovedkortet"),
        Id::Nvme => tr!("Opp fra kortet, så ut av sporet"),
        Id::Mount | Id::Hdd | Id::Ssd | Id::Gpu | Id::Shroud | Id::Glass => tr!("Ut mot glassiden"),
        Id::Psu => tr!("Ut bakover"),
        Id::Fans if cfg.mount == Mount::Rear => tr!("Ut forover"),
        Id::Fans if front_fans(cfg) => tr!("Mot glassiden bak, forover foran"),
        Id::Fans => tr!("Ut mot glassiden"),
        Id::Radiator if cfg.mount == Mount::Top => tr!("Rett opp"),
        Id::Radiator if cfg.mount == Mount::Rear => tr!("Ut bakover"),
        Id::Radiator => tr!("Ut forover"),
        Id::Cables => tr!("Ut av kontaktene og gjennom platen"),
        Id::Back => tr!("Ut mot baksiden"),
        Id::Panels => tr!("Opp og forover"),
    }
}

/// Hva du ser etter når delen settes på plass.
pub fn how(id: Id, cfg: &Config) -> &'static str {
    match id {
        Id::Board => tr!("Prosessoren, minnet og M.2-diskene er enklest å sette i før hovedkortet står i kabinettet."),
        Id::Cpu => tr!("Merket i hjørnet på prosessoren skal stå mot merket på sokkelen. Den legges rett ned, uten trykk."),
        Id::Nvme => tr!("Kontaktkanten går inn i sporet først. Så legges disken ned og festes i enden."),
        Id::Covers if cfg.nvme > 0 => tr!("Dekslene leder varmen bort fra diskene. Beskyttelsesfilmen på varmeputen må av først."),
        Id::Covers => tr!("Dekslene dekker M.2-sporene, som står tomme her."),
        Id::Ram => tr!("Hakket i kanten passer bare én vei. Brikken trykkes rett ned til låsen klikker."),
        Id::Case => tr!("Kabinettet står åpent, så delene kan settes inn fra siden, toppen og fronten."),
        Id::Mount => tr!("Portene skal stå i åpningen bak, og skruehullene rett over avstandsskruene."),
        Id::Psu => tr!("Strømforsyningen settes inn som en hel enhet og skrus fast bak. Den skal aldri åpnes."),
        Id::Hdd => tr!("Hver disk skyves inn i sin egen hylle i buret."),
        Id::Ssd => tr!("Diskene festes på platen. Er det flere, står de lag på lag."),
        Id::Fans if front_fans(cfg) => tr!("Pilen på vifterammen viser luftretningen: inn foran og ut bak."),
        Id::Fans => tr!("Pilen på vifterammen viser luftretningen. Viften bak blåser luften ut."),
        Id::Radiator if cfg.mount == Mount::Rear && cfg.push_pull => tr!("Begge viftene blåser bakover. Den innerste skyver luften gjennom radiatoren, og den ytterste trekker den ut av kabinettet."),
        Id::Radiator if cfg.mount == Mount::Rear => tr!("Viften blåser luften gjennom radiatoren og ut bak."),
        Id::Radiator if cfg.push_pull => tr!("Radiatoren ligger mellom to vifterader. Den ene skyver luften inn i ribbene, den andre trekker den ut."),
        Id::Radiator => tr!("Viftene skrus fast på radiatoren og skyver luften gjennom ribbene."),
        Id::Pump => tr!("Kjøleplaten ligger mot prosessoren med kjølepasta mellom. Slangene henger fast i radiatoren hele tiden, men tegnes først her."),
        Id::Air => tr!("Kjøleren ligger mot prosessoren med kjølepasta mellom. Viften skyver luften mot bakviften."),
        Id::Gpu => tr!("Kantkontakten trykkes inn i sporet til låsen klikker. Braketten skrus fast bak."),
        Id::Cables if cfg.gpu_fans > 0 => tr!("24-pins og EPS går til hovedkortet, og PCIe-kabelen til skjermkortet. Pluggene passer bare én vei."),
        Id::Cables => tr!("24-pins og EPS går til hovedkortet. Pluggene passer bare én vei."),
        Id::Shroud => tr!("Dekselet skjuler strømforsyningen og kablene. I mange kabinetter er det en fast del av rammen."),
        Id::Back => tr!("Platen lukker rommet der kablene går."),
        Id::Panels => tr!("Toppfilteret legges oppå, og frontpanelet klikkes på foran. Luften går gjennom begge."),
        Id::Glass => tr!("Glasset festes i hjørnene. Da er PC-en ferdig satt sammen."),
    }
}

/// Hva du ser etter når delen tas ut igjen.
pub fn off(id: Id) -> &'static str {
    match id {
        Id::Board => tr!("Hovedkortet ligger igjen alene. Alle delene er tatt av."),
        Id::Cpu => tr!("Låsen på sokkelen åpnes, og prosessoren løftes rett opp."),
        Id::Nvme => tr!("Festet i enden løsnes. Disken løftes litt og trekkes ut av sporet."),
        Id::Covers => tr!("Dekslene løftes rett av, så M.2-sporene blir synlige."),
        Id::Ram => tr!("Låsen i enden av sporet åpnes, og brikken trekkes rett ut."),
        Id::Case => tr!("Det tomme kabinettet settes til side."),
        Id::Mount => tr!("Skruene tas ut, og hovedkortet løftes ut med delene på."),
        Id::Psu => tr!("Skruene bak løsnes, og hele enheten skyves ut. Den skal aldri åpnes."),
        Id::Hdd => tr!("Diskene trekkes ut av buret, én om gangen."),
        Id::Ssd => tr!("Diskene løsnes fra platen, den ytterste først."),
        Id::Fans => tr!("Viftene skrus løs og tas ut."),
        Id::Radiator => tr!("Radiatoren tas ut sammen med viftene."),
        Id::Pump => tr!("Pumpen løsnes og løftes rett av. Slangene henger fast i radiatoren."),
        Id::Air => tr!("Kjøleren løsnes og løftes rett av."),
        Id::Gpu => tr!("Skruen i braketten og låsen på sporet løsnes før kortet trekkes rett ut."),
        Id::Cables => tr!("Klemmen på hver plugg trykkes inn før pluggen trekkes rett ut."),
        Id::Shroud => tr!("Dekselet tas av, så strømforsyningen og diskene synes."),
        Id::Back => tr!("Platen tas av, så kablene bak hovedkortet synes."),
        Id::Panels => tr!("Toppfilteret løftes av, og frontpanelet trekkes rett ut."),
        Id::Glass => tr!("Glasset tas av først. Da er alt inni synlig."),
    }
}
