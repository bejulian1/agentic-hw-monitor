//! PC-modellen på PC-visning: en hel stasjonær maskin i 3D (`GtkGLArea` med
//! GLES 3.0) som kan eksploderes, vris og klikkes på, og en flat reserve.
//!
//! - [`layout`] er målene, og hvor delene glir (delt av 3D og 2D).
//! - [`parts`] er navnene og forklaringene.
//! - [`model`], [`textures`], [`renderer`] er geometri, kretskort og tegning;
//!   [`batch`] slår nettene sammen, og [`screen`] viser bildet.
//! - [`flat`] er 2D-visningen.
//! - [`guide`] er byggeveiledningen ([`guide3d`] og [`guide2d`] tegner den),
//!   og [`solo`] viser én del alene.
//! - [`heat`] er fargene for målte temperaturer, [`flow`] luftstrømmen.
//! - [`sub`] og [`inside`] er smådelene inni en komponent som er åpnet.
//! - [`tags`] er etikettene på diskene og smådelene.
//!
//! [`PcView`] er kameraet, glidningen, peking og input. Den tegner bare når
//! noe endrer seg eller viftene går, og stopper helt når siden er skjult.
//! [`PcView::park`] frigjør alt på grafikkortet; kameraet og valgene står.
//! Modellen bygges i en egen tråd; et nytt oppsett byttes inn uten at
//! kameraet flytter seg.

pub mod batch;
pub mod flat;
pub mod guide;
pub mod guide2d;
mod guide3d;
pub mod flow;
pub mod heat;
pub mod inside;
pub mod layout;
pub mod model;
pub mod parts;
pub mod renderer;
pub mod solo;
pub mod screen;
pub mod spin;
pub mod sub;
pub mod tags;
pub mod textures;

use crate::motion::Level;
use batch::Batch;
use glam::{Mat4, Vec3};
use gtk::prelude::*;
use gtk::{gdk, glib};
pub use heat::Heat;
pub use spin::{Fan, Fans, Wheels};
use layout::{Case, Form, Layer};
pub use layout::disk_room;
pub use parts::Comp;
pub use sub::{Sub, Target};
use model::{MatDef, Pass};
use renderer::{Draw, Frame, Lights, MeshRef, Renderer};
use rigg_core::pcview::PcView as Setup;
use rigg_core::{fmt, tr, trf};
use std::cell::{Cell, RefCell};
use std::f32::consts::PI;
use std::rc::Rc;

const DEG: f32 = PI / 180.0;
const FOV: f32 = 24.0 * DEG;
const PITCH: (f32, f32) = (-50.0, 88.0);
const ZOOM: (f32, f32) = (0.5, 9.0);

pub type ViewDef = (&'static str, fn() -> &'static str, f32, f32);

/// Kameravinklene: id, navn, yaw og pitch (grader).
pub const VIEWS: [ViewDef; 5] = [
    ("skraatt", || tr!("Skrått"), 33.0, 15.0),
    ("side", || tr!("Side"), 0.0, 3.0),
    ("forfra", || tr!("Forfra"), 82.0, 8.0),
    ("ovenfra", || tr!("Ovenfra"), 16.0, 66.0),
    ("bakfra", || tr!("Bakfra"), -62.0, 14.0),
];

pub type LayerDef = (&'static str, fn() -> &'static str, f64, Hide);

/// Hurtigvalgene for lagene: id, navn, eksplodering og det som skjules.
pub const LAYERS: [LayerDef; 4] = [
    ("samlet", || tr!("Samlet"), 0.0, Hide::None),
    ("apent", || tr!("Åpent"), 0.0, Hide::Glass),
    ("eksplodert", || tr!("Eksplodert"), 1.0, Hide::None),
    ("hovedkort", || tr!("Bare hovedkort"), 0.0, Hide::Rest),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Hide {
    #[default]
    None,
    /// Sideglasset er tatt av.
    Glass,
    /// Bare hovedkortet med det som står i det.
    Rest,
}

impl Hide {
    pub fn hides(self, c: Comp) -> bool {
        match self {
            Hide::None => false,
            Hide::Glass => c == Comp::Glass,
            Hide::Rest => !c.on_board(),
        }
    }
}

// ---------------------------------------------------------------- oppsettet

/// Navnene som står på delene: lest av maskinen, bortsett fra
/// strømforsyningen, som er brukerens.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Labels {
    pub board: String,
    pub board_vendor: String,
    pub cpu: String,
    pub gpu: String,
    pub chipset: String,
    pub psu: String,
    pub psu_w: u16,
    /// NVMe-, SSD- og harddiskene i den rekkefølgen de står i modellen.
    pub disks: [Vec<DiskLabel>; 3],
}

/// Det som står på en disk.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiskLabel {
    pub model: String,
    pub size: String,
}

/// Det som er funnet av maskinvare og bestemmer «auto».
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// Navnet på skjermkortet, når det finnes.
    pub gpu: Option<String>,
    pub gpu_fans: Option<u32>,
    /// Interne NVMe-, SSD- og harddisker.
    pub disks: Option<[usize; 3]>,
}

/// Radiatoren erstatter kabinettviftene på festet den bruker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mount {
    Top,
    Front,
    Rear,
}

/// Oppsettet slik det bygges: alle «auto» er avgjort og alt får plass.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub form: Form,
    pub ram: u8,
    pub aio: bool,
    pub push_pull: bool,
    pub radiator: u16,
    pub mount: Mount,
    /// 0 uten skjermkort, ellers 2 eller 3 vifter.
    pub gpu_fans: u8,
    pub shroud: bool,
    pub nvme: u8,
    pub ssd: u8,
    pub hdd: u8,
    pub color: String,
    pub green: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config::resolve(&Setup::default(), &Found { gpu: Some(String::new()), gpu_fans: Some(3), disks: None })
    }
}

impl Config {
    pub fn resolve(s: &Setup, f: &Found) -> Config {
        let form = match s.form.as_str() {
            "matx" => Form::Matx,
            "itx" => Form::Itx,
            _ => Form::Atx,
        };
        let gpu_fans = match s.gpu.as_str() {
            "none" => 0,
            "2" => 2,
            "3" => 3,
            // NVML teller viftestyringer, ikke vifter; tre eller flere er sikkert.
            _ if f.gpu.is_some() => if f.gpu_fans.unwrap_or(2) >= 3 { 3 } else { 2 },
            _ => 0,
        };
        let auto = s.disks != "manual";
        let want = if auto { f.disks.unwrap_or([0; 3]) } else { [s.nvme, s.ssd, s.hdd].map(usize::from) };
        let cap = disk_room(form);
        let n = |i: usize| want[i].min(cap[i]) as u8;
        Config {
            form,
            ram: s.ram_fit(),
            aio: s.aio(),
            push_pull: s.cooler == "aio-push-pull",
            radiator: s.radiator_fit(),
            mount: match s.placement.as_str() {
                "rear" if s.aio() => Mount::Rear,
                "front" if s.aio() => Mount::Front,
                _ => Mount::Top,
            },
            gpu_fans,
            shroud: s.shroud,
            nvme: n(0),
            ssd: n(1),
            hdd: n(2),
            color: s.color.clone(),
            green: s.pcb == "green",
        }
    }

    /// Delene som finnes i oppsettet, i listens rekkefølge.
    pub fn comps(&self) -> Vec<Comp> {
        let bd = layout::board(self.form);
        parts::COMPS
            .into_iter()
            .filter(|c| match c {
                Comp::Gpu => self.gpu_fans > 0,
                Comp::Nvme => self.nvme > 0,
                Comp::Ssd => self.ssd > 0,
                Comp::Hdd => self.hdd > 0,
                Comp::Pump | Comp::Hoses | Comp::Radiator | Comp::Push => self.aio,
                Comp::Pull => self.aio && self.push_pull,
                Comp::AirCooler => !self.aio,
                Comp::Shroud => self.shroud,
                Comp::Sata => !bd.sata.is_empty(),
                _ => true,
            })
            .collect()
    }
}

impl Config {
    /// Hvor mange like deler det er av en type (disker og minnebrikker).
    pub fn units(&self, c: Comp) -> u8 {
        match c {
            Comp::Ram => model::ram_slots(self).len() as u8,
            Comp::Nvme => self.nvme,
            Comp::Ssd => self.ssd,
            Comp::Hdd => self.hdd,
            _ => 1,
        }
    }

    #[cfg(test)]
    /// Alt som kan velges i modellen, hver disk og minnebrikke for seg.
    pub fn targets(&self) -> Vec<Target> {
        self.comps().into_iter().flat_map(|c| (0..self.units(c)).map(move |u| Target::new(c, u))).collect()
    }
}

/// De interne diskene i `get_system`, fordelt på NVMe, SSD og harddisk.
/// Flyttbare disker (USB) står ikke i kabinettet. `None` når disklisten ikke
/// er lest ennå.
pub fn internal_disks(system: &serde_json::Value) -> Option<[Vec<&serde_json::Value>; 3]> {
    let mut out: [Vec<&serde_json::Value>; 3] = Default::default();
    for d in system["disks"]["disks"].as_array()?.iter().filter(|d| internal(d)) {
        out[disk_slot(d)].push(d);
    }
    Some(out)
}

pub fn count_disks(system: &serde_json::Value) -> Option<[usize; 3]> {
    internal_disks(system).map(|l| l.map(|v| v.len()))
}

/// Merkene på diskene: modellnavnet og størrelsen maskinen oppgir.
pub fn disk_labels(system: &serde_json::Value) -> [Vec<DiskLabel>; 3] {
    internal_disks(system).unwrap_or_default().map(|l| {
        l.into_iter()
            .map(|d| DiskLabel {
                model: tags::short_model(d["model"].as_str().unwrap_or_default()),
                size: d["size"].as_f64().map(|b| rigg_core::disk::disk_bytes(b).replace('\u{202f}', " ")).unwrap_or_default(),
            })
            .collect()
    })
}

/// Disktypen til en del (rekkefølgen i [`internal_disks`]).
pub fn disk_kind(c: Comp) -> Option<usize> {
    [Comp::Nvme, Comp::Ssd, Comp::Hdd].iter().position(|x| *x == c)
}

/// Disken sitter i kabinettet (ikke USB eller flyttbar).
pub fn internal(d: &serde_json::Value) -> bool {
    d["removable"] != true && !d["bus"].as_str().is_some_and(|b| b.eq_ignore_ascii_case("usb"))
}

/// 0 NVMe, 1 SSD, 2 harddisk.
pub fn disk_slot(d: &serde_json::Value) -> usize {
    match d["kind"].as_str() {
        Some("NVMe") => 0,
        Some("HDD") => 2,
        _ => 1,
    }
}

// ---------------------------------------------------------------- hjelpere

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
fn smooth_to(cur: f32, target: f32, dt: f32, tau: f32) -> f32 {
    cur + (target - cur) * (1.0 - (-dt / tau).exp())
}
fn wrap(a: f32) -> f32 {
    (a + 180.0).rem_euclid(360.0) - 180.0
}
pub fn srgb_lin(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Cam {
    yaw: f32,
    pitch: f32,
    zoom: f32,
    dist: f32,
    target: Vec3,
}

/// Det siden husker mens appen er åpen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Saved {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub explode: f64,
    pub hide: Hide,
}

impl Default for Saved {
    fn default() -> Self {
        Saved { yaw: VIEWS[0].2, pitch: VIEWS[0].3, zoom: 1.0, explode: 0.0, hide: Hide::None }
    }
}

struct PieceMeta {
    target: Target,
    /// Delen temperaturen hører til (`heat::sensor`).
    sensor: Target,
    layer: Layer,
    at: Mat4,
    spin: f32,
    /// Hvilken vifte det er (`spin::slot`), når biten går rundt.
    wheel: Option<usize>,
    pass: Pass,
    cast: bool,
    lo: Vec3,
    hi: Vec3,
    /// Skiven en vifte går i: radius og utstrekning langs aksen.
    disc: Option<[f32; 3]>,
}

/// Modellen uten nett: det kameraet og tegningen trenger.
struct Scene {
    cfg: Config,
    case: Case,
    pieces: Vec<PieceMeta>,
}

fn metas(m: &model::Model) -> Vec<PieceMeta> {
    let mut gpu = 0;
    m.pieces
        .iter()
        .map(|p| {
            let wheel = (p.spin != 0.0).then(|| {
                let i = spin::slot(p.comp, Some(p.layer), gpu);
                gpu += usize::from(p.comp == Comp::Gpu);
                i
            });
            let (lo, hi) = m.piece_bounds(p);
            let disc = (p.spin != 0.0).then(|| {
                let d = &m.meshes[p.mesh];
                [d.pos.as_chunks::<3>().0.iter().map(|v| v[0].hypot(v[1])).fold(0.0, f32::max), d.min[2], d.max[2]]
            });
            PieceMeta { target: Target::new(p.comp, p.unit), sensor: Target::new(p.comp, p.unit), layer: p.layer, at: p.at, spin: p.spin, wheel, pass: p.pass, cast: p.cast, lo, hi, disc }
        })
        .collect()
}

/// Alle bitene i en modell, klare for grafikkortet.
fn batch_of(m: &model::Model, base: usize) -> Batch {
    let pieces: Vec<(usize, bool)> = m.pieces.iter().map(|p| (p.mesh, p.pass != Pass::Solid)).collect();
    Batch::new(&m.meshes, &pieces, base)
}

/// Slangene og kablene ved `e`: komponentene, og nettene til grafikkortet.
#[cfg(test)]
fn ropes_of(s: &Scene, e: f64) -> (Vec<Comp>, Batch) {
    let (comps, data): (Vec<_>, Vec<_>) = model::ropes(&s.case, &s.cfg, e).into_iter().unzip();
    let pieces: Vec<(usize, bool)> = (0..data.len()).map(|i| (i, false)).collect();
    (comps, Batch::new(&data, &pieces, batch::ROPES))
}

/// Hjørnene i rammen rundt en bit.
fn box_corners(p: &PieceMeta, m: Mat4) -> impl Iterator<Item = Vec3> {
    let (lo, hi) = (p.lo, p.hi);
    (0..8).map(move |i| m.transform_point3(Vec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z })))
}

impl Scene {
    fn new(cfg: &Config, m: &model::Model) -> Scene {
        Scene { cfg: cfg.clone(), case: m.case.clone(), pieces: metas(m) }
    }

    /// Hjørnene til alle bitene som er med, når glideren står på `e`.
    #[cfg(test)]
    fn corners(&self, e: f64, want: impl Fn(Target) -> bool) -> Vec<Vec3> {
        self.pieces.iter().filter(|p| want(p.target)).flat_map(|p| box_corners(p, layout::layer_matrix(p.layer, &self.cfg, &self.case, e))).collect()
    }
}

/// Komponenten som er åpnet. Bitene står i komponentens egne mål; [`Inner::pose`]
/// setter dem inn i scenen.
struct Inner {
    plan: inside::Inside,
    pieces: Vec<PieceMeta>,
    home: (Layer, Mat4),
}

impl Inner {
    fn new(cfg: &Config, plan: inside::Inside, m: &model::Model) -> Inner {
        let mut pieces = metas(m);
        let mut drives = 0;
        for (q, p) in pieces.iter_mut().zip(&m.pieces) {
            q.target.sub = p.sub;
            q.sensor = heat::sensor(q.target, drives);
            drives += usize::from(p.sub == Some(Sub::BrdNvme));
        }
        let home = inside::home(plan.target, cfg);
        Inner { plan, pieces, home }
    }

    /// Der komponenten står: på plassen sin i maskinen ved `t` = 0, og liggende
    /// flatt med kretskortet ned ved 1.
    fn pose(&self, s: &Scene, explode: f64, t: f32) -> Mat4 {
        let m = layout::layer_matrix(self.home.0, &s.cfg, &s.case, explode) * self.home.1;
        let (_, rot, pos) = m.to_scale_rotation_translation();
        let flat = glam::Quat::from_rotation_x(-PI / 2.0);
        Mat4::from_rotation_translation(rot.slerp(flat, t), pos)
    }

    fn lift(&self, p: &PieceMeta, e: f64) -> Mat4 {
        self.lift_of(p).map_or(Mat4::IDENTITY, |l| l.matrix(e))
    }

    fn lift_of(&self, p: &PieceMeta) -> Option<&inside::Lift> {
        match p.layer {
            Layer::Lift(i) => self.plan.lifts.get(i as usize),
            _ => None,
        }
    }

    fn corners(&self, pose: Mat4, e: f64, want: impl Fn(&PieceMeta) -> bool) -> Vec<Vec3> {
        self.pieces.iter().filter(|p| want(p)).flat_map(|p| box_corners(p, pose * self.lift(p, e))).collect()
    }
}

/// Et bilde, og delene som kan plukkes i det.
type Drawn = (Frame, Vec<Target>);

/// Det som tegnes: maskinen, og komponenten som eventuelt er åpnet.
#[derive(Clone, Copy)]
struct World<'a> {
    s: &'a Scene,
    inner: Option<&'a Inner>,
}

thread_local! {
    /// Skjermbildene tas også på en travel maskin; da skal ikke siden gå til 2D.
    static KEEP: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn debug_keep_3d() {
    KEEP.with(|k| k.set(true));
}

thread_local! {
    /// Bilder tegnet siden start, til målingen av prosessorbruk per bilde.
    static DRAWN: Cell<u64> = const { Cell::new(0) };
}

fn debug_count() {
    DRAWN.with(|n| n.set(n.get() + 1));
    crate::maal::count("3d-pc");
}

pub(crate) fn debug_drawn() -> u64 {
    DRAWN.with(Cell::get)
}

/// Flest like deler med egen synlighet.
const UNITS: usize = 6;

/// Kameraet, glidningen og viftene (uten GL).
struct View {
    cam: Cam,
    goal: Cam,
    vel: f32,
    explode: f64,
    explode_goal: f64,
    hide: Hide,
    /// Synligheten til sideglasset og til alt utenom hovedkortet (0–1).
    vis: [f32; 2],
    /// Synligheten til hver del mens en annen er i nærbilde (0–1).
    clear: [[f32; UNITS]; parts::COMPS.len()],
    hover: Option<Target>,
    selected: Option<Target>,
    focus: Option<Target>,
    /// Komponenten som er åpnet, og hvor langt overgangen har kommet (0–1).
    open: Option<Target>,
    into: f32,
    inner_e: f64,
    inner_goal: f64,
    /// Kameravinkelen den åpnes i.
    inner_view: (f32, f32),
    /// Synligheten til hvert løft i den.
    lids: Vec<f32>,
    /// Kameraet og nærbildet i maskinen mens en komponent er åpen.
    stash: Option<(Cam, Option<Target>)>,
    /// Trinnet i byggeveiledningen, og om vinkelen er valgt av brukeren.
    guide: Option<guide::Play>,
    guide_own: bool,
    solo: solo::Solo,
    /// Rammene rundt slangene og kablene slik de går nå.
    rope_box: Vec<(Comp, Vec3, Vec3)>,
    /// Laget hver pil i trinnet følger.
    cues: Vec<Layer>,
    wheels: Wheels,
    led: [f32; 3],
    accent: [f32; 3],
    bg: [f32; 3],
    /// Deler med målt temperatur farges, og luften tegnes som linjer.
    thermal: bool,
    airflow: bool,
    /// Hvor langt de to er tonet inn (0–1).
    heat_in: f32,
    flow_in: f32,
    /// Hvor langt pilene har gått (mm).
    phase: f32,
    heat: Heat,
    motion: Level,
    dirty: bool,
    /// Noe er flyttet siden siste bilde, men det var for tidlig å tegne.
    pending: bool,
    ropes_dirty: bool,
    /// Strømningslinjene må lages på nytt før de vises igjen.
    flow_dirty: bool,
    fit_soon: bool,
    jump: bool,
    drag: bool,
    aspect: f32,
    last_now: f64,
    last_draw: f64,
    slow: bool,
    slow_ema: f64,
    slow_n: u32,
    adapt_after: f64,
}

impl View {
    fn new() -> View {
        let cam = Cam { yaw: VIEWS[0].2, pitch: VIEWS[0].3, zoom: 1.0, dist: 1500.0, target: Vec3::ZERO };
        View {
            cam,
            goal: cam,
            vel: 0.0,
            explode: 0.0,
            explode_goal: 0.0,
            hide: Hide::None,
            vis: [1.0; 2],
            clear: [[1.0; UNITS]; parts::COMPS.len()],
            hover: None,
            selected: None,
            focus: None,
            open: None,
            into: 0.0,
            inner_e: 0.0,
            inner_goal: 1.0,
            inner_view: (VIEWS[0].2, VIEWS[0].3),
            lids: Vec::new(),
            stash: None,
            guide: None,
            guide_own: false,
            solo: solo::Solo::default(),
            rope_box: Vec::new(),
            cues: Vec::new(),
            wheels: Wheels::default(),
            led: [0.0; 3],
            accent: [0.09, 0.33, 0.93],
            bg: [0.086, 0.094, 0.106],
            thermal: false,
            airflow: false,
            heat_in: 0.0,
            flow_in: 0.0,
            phase: 0.0,
            heat: Heat::default(),
            motion: Level::Full,
            dirty: true,
            pending: false,
            ropes_dirty: true,
            flow_dirty: true,
            fit_soon: true,
            jump: true,
            drag: false,
            aspect: 1.6,
            last_now: 0.0,
            last_draw: 0.0,
            slow: false,
            slow_ema: 0.0,
            slow_n: 0,
            adapt_after: f64::INFINITY,
        }
    }

    fn eff_motion(&self) -> Level {
        if self.motion == Level::Full && self.slow { Level::Reduced } else { self.motion }
    }

    fn vis_goal(&self) -> [f32; 2] {
        match self.hide {
            Hide::None => [1.0, 1.0],
            Hide::Glass => [0.0, 1.0],
            Hide::Rest => [0.0, 0.0],
        }
    }

    /// Det som står i veien for delen i nærbildet, løses opp.
    fn clear_goal(&self, c: Comp, unit: usize, hdd: u8) -> f32 {
        let Some(f) = self.focus.filter(|f| f.sub.is_none()) else { return 1.0 };
        let mine = usize::from(f.unit);
        let front = c == f.comp
            && match c {
                // Diskene står i flere lag; det ytterste skjuler de bak.
                Comp::Hdd => unit < layout::hdd_rows(hdd) && mine >= layout::hdd_rows(hdd),
                Comp::Ssd => unit / 2 > mine / 2,
                _ => false,
            };
        if front || parts::covers(c, f.comp) { 0.0 } else { 1.0 }
    }

    /// Løftene som dekker for smådelen i nærbildet, løses opp.
    fn lid_goal(&self, k: &Inner, i: usize) -> f32 {
        let Some(f) = self.focus.and_then(|f| f.sub) else { return 1.0 };
        let mine = k.plan.parts.iter().any(|p| p.sub == f && p.lift as usize == i);
        if k.plan.lifts[i].lid && !mine { 0.0 } else { 1.0 }
    }

    fn vis_of(&self, t: Target) -> f32 {
        let c = t.comp;
        self.clear[c.index()][usize::from(t.unit).min(UNITS - 1)] * if c.on_board() {
            1.0
        } else if c == Comp::Glass {
            self.vis[0].min(self.vis[1])
        } else {
            self.vis[1]
        }
    }

    /// Hvor tydelig luftstrømmen er: den følger kabinettet, og er borte når
    /// bare hovedkortet eller innsiden av en komponent vises.
    fn flow_vis(&self) -> f32 {
        if self.guide.is_some() || self.solo.on.is_some() { return 0.0; }
        smoothstep(0.0, 1.0, self.flow_in) * self.vis[1] * (1.0 - smoothstep(0.0, 1.0, self.into))
    }

    fn set_layers(&mut self, thermal: bool, airflow: bool) {
        if (self.thermal, self.airflow) == (thermal, airflow) {
            return;
        }
        // Linjene går utenfor kabinettet, så utsnittet må gi dem plass.
        self.fit_soon |= self.airflow != airflow;
        (self.thermal, self.airflow) = (thermal, airflow);
        self.dirty = true;
    }

    fn touch(&mut self) {
        self.dirty = true;
        if self.motion != Level::Full {
            self.cam = self.goal;
        }
    }

    /// Glideren: den for hele maskinen, eller den for komponenten som er åpnet.
    fn set_explode(&mut self, e: f64, follow: bool) {
        let jump = follow || self.motion != Level::Full;
        if self.open.is_some() {
            self.inner_goal = e.clamp(0.0, 1.0);
            if jump {
                self.inner_e = self.inner_goal;
            }
        } else {
            self.explode_goal = e.clamp(0.0, 1.0);
            if jump {
                self.explode = self.explode_goal;
            }
            self.ropes_dirty = true;
        }
        self.fit_soon = true;
        self.dirty = true;
    }

    /// Innsiden er klar: kameraet går dit, og resten av maskinen løses opp.
    fn enter(&mut self, k: &Inner) {
        let full = self.motion == Level::Full;
        self.lids = vec![1.0; k.plan.lifts.len()];
        self.inner_view = k.plan.view;
        if self.stash.is_none() {
            self.stash = Some((self.goal, self.focus));
        }
        self.goal.yaw = self.cam.yaw + wrap(k.plan.view.0 - self.cam.yaw);
        self.goal.pitch = k.plan.view.1;
        self.goal.zoom = 1.0;
        self.focus = None;
        self.hover = None;
        self.vel = 0.0;
        self.inner_e = if full { 0.0 } else { self.inner_goal };
        if !full {
            self.into = 1.0;
            self.jump = true;
        }
        self.fit_soon = true;
        self.touch();
    }

    /// Tilbake til hele maskinen.
    fn leave(&mut self) {
        self.open = None;
        self.inner_goal = 0.0;
        self.hover = None;
        if let Some((cam, focus)) = self.stash.take() {
            self.goal = cam;
            self.goal.yaw = self.cam.yaw + wrap(cam.yaw - self.cam.yaw);
            self.focus = focus;
        }
        if self.motion != Level::Full {
            self.into = 0.0;
            self.inner_e = 0.0;
        }
        self.vel = 0.0;
        self.fit_soon = true;
        self.touch();
    }

    fn set_hide(&mut self, h: Hide) {
        self.hide = h;
        if self.motion != Level::Full {
            self.vis = self.vis_goal();
        }
        if self.focus.is_some_and(|t| h.hides(t.comp)) {
            self.focus = None;
        }
        self.fit_soon = true;
        self.dirty = true;
    }

    fn set_view(&mut self, name: &str) {
        let Some((yaw, pitch)) = self.angles(name) else { return };
        self.guide_own = self.guide.is_some();
        self.goal.yaw = self.cam.yaw + wrap(yaw - self.cam.yaw);
        self.goal.pitch = pitch;
        self.goal.zoom = 1.0;
        self.focus = None;
        self.vel = 0.0;
        self.fit_soon = true;
        self.touch();
    }

    /// Vinklene bak et navn. «Skrått» er den vinkelen komponenten er laget for
    /// å ses fra, når en er åpnet.
    fn angles(&self, name: &str) -> Option<(f32, f32)> {
        if self.open.is_some() && name == VIEWS[0].0 {
            return Some(self.inner_view);
        }
        VIEWS.iter().find(|v| v.0 == name).map(|v| (v.2, v.3))
    }

    fn rotate_by(&mut self, dy: f32, dp: f32) {
        self.goal.yaw += dy * self.turn_dir();
        self.goal.pitch = self.tilt(self.goal.pitch + dp);
        self.guide_own |= self.guide.is_some() && self.solo.on.is_none();
        self.vel = 0.0;
        self.touch();
    }

    fn zoom_by(&mut self, f: f32) {
        let (lo, hi) = self.zoom_limits();
        self.goal.zoom = (self.goal.zoom * f).clamp(lo, hi);
        self.touch();
    }

    /// Kameraets akser for en vinkel: mot kameraet, høyre og opp.
    fn axes(yaw: f32, pitch: f32) -> (Vec3, Vec3, Vec3) {
        let (y, p) = (yaw * DEG, pitch * DEG);
        let fwd = Vec3::new(p.cos() * y.sin(), p.sin(), p.cos() * y.cos());
        let right = Vec3::new(y.cos(), 0.0, -y.sin());
        (fwd, right, fwd.cross(right))
    }

    /// Avstand og siktepunkt som får delene til å fylle visningen: alle
    /// hjørnene projiseres, og siktepunktet flyttes til de står midt i.
    fn frame_points(&self, pts: &[Vec3], margin: f32) -> (f32, Vec3) {
        if pts.is_empty() {
            return (1500.0, Vec3::ZERO);
        }
        let (fwd, right, up) = View::axes(self.goal.yaw, self.goal.pitch);
        let ty = (FOV / 2.0).tan() * margin;
        let tx = ty * self.aspect;
        let (mut lo, mut hi) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        for p in pts {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        let mut target = (lo + hi) / 2.0;
        let mut dist = 0.0f32;
        for _ in 0..4 {
            dist = 0.0;
            for p in pts {
                let d = *p - target;
                let z = d.dot(fwd);
                dist = dist.max(d.dot(right).abs() / tx + z).max(d.dot(up).abs() / ty + z);
            }
            let (mut a, mut b) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
            for p in pts {
                let d = *p - target;
                let w = (dist - d.dot(fwd)).max(1.0);
                for (k, v) in [d.dot(right) / w, d.dot(up) / w].into_iter().enumerate() {
                    a[k] = a[k].min(v);
                    b[k] = b[k].max(v);
                }
            }
            target += right * ((a[0] + b[0]) / 2.0 * dist) + up * ((a[1] + b[1]) / 2.0 * dist);
        }
        (dist, target)
    }

    fn fit(&mut self, w: World) {
        let e = self.explode_goal;
        let inner = w.inner.filter(|_| self.open.is_some());
        let (dist, target) = if let Some(near) = self.solo_fit(w) {
            near
        } else if let Some(k) = inner {
            let pose = self.pose(w.s, k, e, 1.0);
            let (whole, mid) = self.frame_points(&k.corners(pose, self.inner_goal, |_| true), 0.88);
            match self.focus.and_then(|f| f.sub) {
                Some(f) => {
                    let (d, t) = self.frame_points(&k.corners(pose, self.inner_goal, |p| p.target.sub == Some(f)), 0.5);
                    (d.max(whole * 0.2), t)
                }
                None => (whole, mid),
            }
        } else {
            match self.focus {
                Some(f) => {
                    let (d, t) = self.frame_points(&self.points_of(w, f), 0.62);
                    // Små deler skal ikke fylle hele bildet.
                    (d.max(150.0), t)
                }
                None => match self.guide_points(w.s) {
                    Some(pts) => self.frame_points(&pts, 0.86),
                    None => {
                        let mut pts = self.corners(w.s, e, None, |t, _| !self.hide.hides(t.comp));
                        if self.airflow && self.hide != Hide::Rest {
                            pts.extend(flow::lines(&w.s.case, &w.s.cfg, e).iter().flatten().map(|p| p.p));
                        }
                        self.frame_points(&pts, 0.9)
                    }
                },
            }
        };
        self.goal.dist = dist;
        self.goal.target = target;
        if std::mem::take(&mut self.jump) || self.motion != Level::Full {
            self.cam.dist = dist;
            self.cam.target = target;
            // Kameraet er alt framme, så ingenting annet ber om et nytt bilde.
            self.dirty = true;
        }
    }

    /// Zoomer til en del. Deler på forsiden vises aldri bakfra.
    fn focus_on(&mut self, c: Option<Target>) {
        self.focus = c;
        self.goal.zoom = 1.0;
        if c.is_some_and(|t| t.sub.is_none() && !matches!(t.comp, Comp::Io | Comp::Front | Comp::Case | Comp::Fans)) && self.goal.yaw.to_radians().cos() < 0.35 {
            self.goal.yaw = self.cam.yaw + wrap(24.0 - self.cam.yaw);
            self.goal.pitch = 18.0;
        }
        self.vel = 0.0;
        self.fit_soon = true;
        self.touch();
    }

    /// Ett steg i løkka. Gir (mer å gjøre, tegn nå).
    fn advance(&mut self, now: f64, w: World) -> (bool, bool) {
        let interval = if self.last_now > 0.0 { (now - self.last_now) * 1000.0 } else { 16.0 };
        let dt = (interval / 1000.0).min(0.1) as f32;
        let dt_real = (interval / 1000.0).min(0.5) as f32;
        self.last_now = now;
        let m = self.eff_motion();
        let full = m == Level::Full;
        let mut busy = false;
        let mut moving = self.guide_tick(f64::from(dt_real), full);
        if (self.explode - self.explode_goal).abs() > 5e-4 {
            self.explode = if full {
                // Jevn fart med myk landing: hele veien tar omtrent ett sekund.
                let d = self.explode_goal - self.explode;
                let step = f64::from(dt_real) * 1.05;
                let eased = d.abs() * (1.0 - (-f64::from(dt_real) / 0.14).exp());
                self.explode + d.signum() * step.min(eased).max(f64::from(dt_real) * 0.05).min(d.abs())
            } else {
                self.explode_goal
            };
            self.ropes_dirty = true;
            moving = true;
        } else if self.explode != self.explode_goal {
            self.explode = self.explode_goal;
            self.ropes_dirty = true;
            moving = true;
        }
        let vg = self.vis_goal();
        for (v, g) in self.vis.iter_mut().zip(vg) {
            if *v != g {
                *v = if full { (*v + (g - *v).signum() * dt_real / 0.4).clamp(0.0, 1.0) } else { g };
                moving = true;
            }
        }
        let fade = |v: &mut f32, g: f32, time: f32| {
            let on = *v != g;
            if on {
                *v = if full { (*v + (g - *v).signum() * dt_real / time).clamp(0.0, 1.0) } else { g };
            }
            on
        };
        let on = |b: bool| if b { 1.0 } else { 0.0 };
        moving |= fade(&mut self.heat_in, on(self.thermal), 0.4);
        moving |= fade(&mut self.flow_in, on(self.airflow), 0.4);
        for c in parts::COMPS {
            for u in 0..UNITS {
                let g = self.clear_goal(c, u, w.s.cfg.hdd);
                moving |= fade(&mut self.clear[c.index()][u], g, 0.35);
            }
        }
        moving |= fade(&mut self.solo.k, if self.solo.on.is_some() { 1.0 } else { 0.0 }, 0.35);
        if let Some(k) = w.inner {
            for i in 0..self.lids.len().min(k.plan.lifts.len()) {
                let g = self.lid_goal(k, i);
                moving |= fade(&mut self.lids[i], g, 0.35);
            }
            moving |= fade(&mut self.into, if self.open.is_some() { 1.0 } else { 0.0 }, 0.6);
            if self.inner_e != self.inner_goal {
                let d = self.inner_goal - self.inner_e;
                // Dekslene løftes først når komponenten har lagt seg til rette.
                if full && d.abs() > 5e-4 {
                    if self.into > 0.55 || d < 0.0 {
                        let step = f64::from(dt_real) * 0.95;
                        let eased = d.abs() * (1.0 - (-f64::from(dt_real) / 0.16).exp());
                        self.inner_e += d.signum() * step.min(eased).max(f64::from(dt_real) * 0.05).min(d.abs());
                    }
                } else {
                    self.inner_e = self.inner_goal;
                }
                moving = true;
            }
        }
        if std::mem::take(&mut self.fit_soon) {
            self.fit(w);
        }
        if self.vel != 0.0 && full && !self.drag {
            self.goal.yaw += self.vel * dt;
            self.cam.yaw = self.goal.yaw;
            self.vel *= (-dt / 0.28).exp();
            if self.vel.abs() < 2.0 {
                self.vel = 0.0;
            }
            busy = true;
        }
        let (c, g) = (self.cam, self.goal);
        let cam_moving = (c.yaw - g.yaw).abs() > 0.01 || (c.pitch - g.pitch).abs() > 0.01 || (c.zoom - g.zoom).abs() > 1e-3 || (c.dist - g.dist).abs() > 0.2 || (c.target - g.target).length() > 0.1;
        if cam_moving {
            if full && !self.drag {
                self.cam.yaw = smooth_to(c.yaw, g.yaw, dt_real, 0.13);
                self.cam.pitch = smooth_to(c.pitch, g.pitch, dt_real, 0.13);
                self.cam.zoom = smooth_to(c.zoom, g.zoom, dt_real, 0.1);
                self.cam.dist = smooth_to(c.dist, g.dist, dt_real, 0.2);
                self.cam.target = c.target.lerp(g.target, 1.0 - (-dt_real / 0.2).exp());
            } else {
                self.cam = g;
            }
            busy = true;
        }
        busy |= moving;
        // Når bare viftene går, holder rundt 30 bilder/s. La kamera,
        // byggesteg og luftstrøm beholde vanlig oppdateringsfrekvens.
        let fans_only = !busy && !self.drag && self.flow_vis() == 0.0;
        let shown = self.wheels_shown(w);
        busy |= self.wheels.step(dt, full, &shown);
        if full && self.flow_vis() > 0.0 {
            self.phase = (self.phase + flow::SPEED * dt).rem_euclid(flow::SPACING);
            busy = true;
        }
        let due = (now - self.last_draw) * 1000.0 >= if fans_only { 32.0 } else { 14.0 };
        // Uten bevegelse skjer alt i ett steg. Er det for tidlig å tegne, må
        // endringen stå igjen til neste steg, ellers blir den aldri vist.
        let change = busy || self.pending;
        let draw = self.dirty || (change && due);
        self.pending = change && !draw;
        if draw {
            self.last_draw = now;
        }
        self.watch_speed(now, interval, busy && !self.drag && !moving && !cam_moving);
        if !(busy || self.dirty || self.pending) {
            self.last_now = 0.0;
        }
        (busy || self.pending, draw)
    }

    /// Øyet i scenen.
    fn eye(&self) -> Vec3 {
        let c = self.cam;
        c.target + View::axes(c.yaw, c.pitch).0 * (c.dist / c.zoom)
    }

    /// Viften ses fra der kameraet står. På skjermkortet og strømforsyningen
    /// ligger den bak kassen sin, sett fra alle andre sider enn sin egen.
    fn faces(&self, s: &Scene, p: &PieceMeta) -> bool {
        if !matches!(p.target.comp, Comp::Gpu | Comp::Psu) {
            return true;
        }
        let m = self.place(s, p.target.comp, p.layer, self.explode) * p.at;
        m.transform_vector3(Vec3::NEG_Z).dot(self.eye() - m.transform_point3(Vec3::ZERO)) > 0.0
    }

    /// Viftene som er med i bildet nå.
    fn wheels_shown(&self, w: World) -> [bool; spin::SLOTS] {
        let mut out = [false; spin::SLOTS];
        if self.into < 1.0 {
            for p in &w.s.pieces {
                if let Some(i) = p.wheel {
                    out[i] |= self.solo_vis(p.target, self.vis_of(p.target) * self.there(w.s, p.target.comp, p.layer)) > 0.02 && self.faces(w.s, p);
                }
            }
        }
        for p in w.inner.iter().filter(|_| self.into > 0.0).flat_map(|k| &k.pieces) {
            if let Some(i) = p.wheel {
                out[i] |= self.solo_vis(p.target, 1.0) > 0.02;
            }
        }
        out
    }

    /// Vern mot treg grafikk: etter tolv trege bilder på rad stoppes de
    /// løpende animasjonene, og siden går til 2D.
    fn watch_speed(&mut self, now: f64, interval: f64, steady: bool) {
        if self.slow || !steady || now < self.adapt_after || KEEP.with(Cell::get) {
            self.slow_n = 0;
            self.slow_ema = 0.0;
            return;
        }
        self.slow_ema = if self.slow_ema > 0.0 { self.slow_ema + (interval - self.slow_ema) * 0.25 } else { interval };
        self.slow_n = if self.slow_ema >= 90.0 { self.slow_n + 1 } else { 0 };
        if self.slow_n >= 12 {
            self.slow = true;
        }
    }

    fn frame(&self, wo: World, ropes: &[Comp], w: i32, h: i32, scale: f32) -> Drawn {
        let s = wo.s;
        let aspect = w as f32 / h.max(1) as f32;
        let c = self.cam;
        let dist = c.dist / c.zoom;
        let (fwd, right, _) = View::axes(c.yaw, c.pitch);
        let eye = c.target + fwd * dist;
        let up = fwd.cross(right);
        let view = Mat4::look_at_rh(eye, c.target, up);
        let e = self.explode;
        // Kulen rundt alt som synes, til skyggekartet og nær- og fjernplanet.
        let (mut lo, mut hi) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        // Den åpnede komponenten tar over plassen til delen den er.
        let into = smoothstep(0.0, 1.0, self.into);
        let gone = |t: Target| wo.inner.is_some_and(|k| k.plan.target.replaces(t.comp, t.unit));
        let vis_of = |t: Target, l: Layer| self.solo_vis(t, if gone(t) { 0.0 } else { self.vis_of(t) * self.there(s, t.comp, l) * (1.0 - into) });
        let pose = wo.inner.map(|k| self.pose(s, k, e, into));
        let alone = smoothstep(0.0, 1.0, self.solo.k);
        let mut pts = self.corners(s, e, None, |t, l| (t.comp != Comp::Glass || self.solo.on.is_some()) && vis_of(t, l) > 0.02);
        if let (Some(k), Some(m)) = (wo.inner, pose) {
            pts.extend(k.corners(m, self.inner_e, |p| self.solo_vis(p.target, 1.0) > 0.02));
        }
        for (c, lo, hi) in &self.rope_box {
            if alone > 0.0 && vis_of((*c).into(), Layer::Frame) > 0.02 {
                pts.extend([*lo, *hi]);
            }
        }
        for p in pts {
            lo = lo.min(p);
            hi = hi.max(p);
        }
        let center = (lo + hi) / 2.0;
        let radius = ((hi - lo).length() / 2.0).max(if wo.inner.is_some() { 24.0 } else { 80.0 } * (1.0 - alone) + 3.0 * alone) * 1.01;
        let reach = eye.distance(center);
        let (near, far) = ((reach - radius * 1.5).max(dist * 0.04).max(4.0 - 3.7 * alone), reach + radius * 2.5);
        let view_proj = Mat4::perspective_rh_gl(FOV, aspect, near, far) * view;
        let rot = |v: Vec3| -> [f32; 3] {
            let v = v.normalize();
            let (sn, cs) = (c.yaw * DEG).sin_cos();
            let level = Vec3::new(v.x * cs + v.z * sn, v.y, -v.x * sn + v.z * cs);
            // Er en del alene, følger lyset kameraet, så undersiden også er lys.
            let (fwd, right, up) = View::axes(c.yaw, c.pitch);
            level.lerp(right * v.x + up * v.y + fwd * v.z, alone).normalize_or(fwd).to_array()
        };
        let lights = Lights {
            key: rot(Vec3::new(-0.42, 0.62, 0.86)),
            key_col: [2.15, 2.1, 2.02],
            fill: rot(Vec3::new(0.85, 0.12, 0.6)),
            fill_col: [0.62, 0.65, 0.72],
            rim: rot(Vec3::new(0.25, 0.6, -0.8)),
            rim_col: [0.85, 0.9, 1.0],
            sky: [0.16, 0.168, 0.19],
            ground: [0.05, 0.052, 0.058],
        };
        let mut draws = Vec::with_capacity(s.pieces.len() + 2);
        // Er noe av det valgte med i trinnet, er det bare den biten som
        // markeres: bakplaten, ikke hele kabinettet.
        let of_step = |t: Target, l: Layer| self.guide.is_some_and(|g| t.sub.is_none() && g.takes(t.comp, l, &s.cfg));
        let narrow = self.selected.is_some_and(|t| s.pieces.iter().any(|p| p.target == t && of_step(t, p.layer)));
        let mut picks: Vec<Target> = Vec::new();
        let warm = |t: Target| match self.heat.of(t).filter(|_| self.heat_in > 0.0) {
            Some(v) => {
                let [r, g, b] = heat::color(v).map(srgb_lin);
                [r, g, b, 1.0]
            }
            None => [0.0; 4],
        };
        let mut push = |mesh: MeshRef, (still, model, disc): (Mat4, Mat4, Option<[f32; 3]>), (t, sensor): (Target, Target), layer: Layer, vis: f32, (pass, cast): (Pass, bool), center: Vec3| {
            if vis < 0.02 {
                return;
            }
            // Ruten blekner når den er tatt av, så den ikke ligger som et slør
            // over resten.
            let fade = if pass == Pass::Glass { vis * (1.0 - 0.6 * e as f32) } else { vis };
            let (mut sel, mut hov) = (self.selected == Some(t), self.hover == Some(t));
            let now = of_step(t, layer);
            sel &= now || !narrow;
            if alone > 0.5 {
                // Delen vises i sine egne farger.
                (sel, hov) = (false, false);
            }
            // Glassruten slipper pekeren gjennom; rammen rundt kan velges. Det
            // som er på vei bort, kan ikke velges.
            let pick = if pass == Pass::Glass || vis < 0.5 || t.sub.is_none() != self.open.is_none() {
                0
            } else {
                match picks.iter().position(|p| *p == t) {
                    Some(i) => i as u32 + 1,
                    None => {
                        picks.push(t);
                        picks.len() as u32
                    }
                }
            };
            draws.push(Draw {
                mesh,
                model,
                still,
                disc,
                heat: warm(sensor),
                pass: match pass {
                    Pass::Solid => 0,
                    Pass::Filter => 1,
                    Pass::Glass => 2,
                },
                fade,
                highlight: if sel && (self.focus == Some(t) || self.guide.is_some()) { 0.12 } else if sel { 0.36 } else if hov { 0.3 } else { 0.0 },
                depth: center.distance(eye),
                pick,
                cast: cast && vis > 0.5,
                selected: sel && pass != Pass::Filter,
                hovered: (hov || (now && alone <= 0.5)) && !sel && pass != Pass::Filter,
            });
        };
        let turn = |p: &PieceMeta, m: Mat4| {
            let still = m * p.at;
            (still, p.wheel.map_or(still, |i| still * Mat4::from_rotation_z(self.wheels.angle[i] * p.spin.signum())), p.disc)
        };
        if into < 1.0 {
            for (i, p) in s.pieces.iter().enumerate() {
                let lm = self.place(s, p.target.comp, p.layer, e);
                push(MeshRef::Piece(i), turn(p, lm), (p.target, p.sensor), p.layer, vis_of(p.target, p.layer), (p.pass, p.cast), lm.transform_point3((p.lo + p.hi) / 2.0));
            }
            for (i, comp) in ropes.iter().enumerate() {
                push(MeshRef::Rope(i), (Mat4::IDENTITY, Mat4::IDENTITY, None), ((*comp).into(), (*comp).into()), Layer::Frame, vis_of((*comp).into(), Layer::Frame), (Pass::Solid, true), Vec3::ZERO);
            }
        }
        if let (Some(k), Some(pose)) = (wo.inner, pose) {
            for (i, p) in k.pieces.iter().enumerate() {
                let m = pose * k.lift(p, self.inner_e);
                let vis = match p.layer {
                    Layer::Lift(l) => self.lids.get(l as usize).copied().unwrap_or(1.0),
                    _ => 1.0,
                };
                push(MeshRef::Inner(i), turn(p, m), (p.target, p.sensor), p.layer, self.solo_vis(p.target, vis), (p.pass, p.cast), m.transform_point3((p.lo + p.hi) / 2.0));
            }
        }
        self.push_cues(s, ropes.len(), (1.0 - into) * (1.0 - alone), &mut draws);
        // Aksentlyset ville farget deler som ikke er målt.
        let led = self.led.map(|v| v * (1.0 - self.heat_in));
        let leds = if into < 0.5 && led.iter().any(|v| *v > 0.004) { self.led_points(s) } else { Vec::new() };
        let floor_y = lo.y - 0.5;
        let floor_alpha = smoothstep(2.0, 60.0, eye.y - floor_y) * if self.vis[1] > 0.5 { 1.0 } else { 0.7 } * (1.0 - 2.0 * into).abs() * (1.0 - alone);
        let f = Frame {
            draws,
            view_proj,
            cam: eye.to_array(),
            lights,
            accent: self.accent,
            led,
            leds,
            floor: ([center.x, floor_y, center.z], floor_alpha, radius * 2.3),
            // En svart del alene trenger en bakgrunn å stå mot.
            bg: self.bg.map(|c| c + 0.05 * alone),
            center: center.to_array(),
            radius,
            scale,
            heat: smoothstep(0.0, 1.0, self.heat_in),
            flow: self.flow_vis(),
            phase: self.phase,
        };
        (f, picks)
    }

    /// Punktene aksentlyset skinner fra: pumpen, minnet, skjermkortet og viftene.
    fn led_points(&self, s: &Scene) -> Vec<[f32; 4]> {
        let (c, cfg) = (&s.case, &s.cfg);
        let mut out = Vec::new();
        let mut add = |layer: Layer, p: [f64; 3], r: f32| {
            let comp = if layer == Layer::Cooler { Comp::Pump } else { Comp::Case };
            if self.there(s, comp, layer) < 0.5 {
                return;
            }
            let m = self.place(s, comp, layer, self.explode);
            let w = m.transform_point3(Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32));
            out.push([w.x, w.y, w.z, r]);
        };
        for (i, slot) in model::ram_slots(cfg).into_iter().enumerate() {
            if i % 2 == 0 {
                let d = c.board.dimm[slot];
                add(Layer::Ram(i as u8), c.at(d.cx(), d.cy(), 46.0), 62.0);
            }
        }
        if self.vis[1] > 0.5 {
            let sk = c.socket();
            if cfg.aio {
                add(Layer::Cooler, [sk[0], sk[1], sk[2] + 54.0], 70.0);
            }
            if cfg.gpu_fans > 0 {
                let g = layout::gpu_center(c, cfg);
                add(Layer::Gpu, [g[0] - 40.0, g[1] - 20.0, g[2] + 66.0], 80.0);
                add(Layer::Gpu, [g[0] + 70.0, g[1] - 20.0, g[2] + 66.0], 80.0);
            }
            if cfg.mount != Mount::Rear {
                let r = c.rear_fan();
                add(Layer::FanRear, [r[0] + 22.0, r[1], r[2]], 80.0);
            }
        }
        out.truncate(renderer::MAX_LEDS);
        out
    }

    fn current_view(&self) -> Option<&'static str> {
        VIEWS.iter().map(|v| v.0).find(|v| self.angles(v).is_some_and(|(y, p)| wrap(self.goal.yaw - y).abs() < 0.5 && (self.goal.pitch - p).abs() < 0.5))
    }
}

/// Hurtigvalget som svarer til tilstanden.
pub fn current_layer(explode: f64, hide: Hide) -> Option<&'static str> {
    LAYERS.iter().find(|l| l.3 == hide && (l.2 - explode).abs() < 0.005).map(|l| l.0)
}

// ================================================================ GLArea

struct Built {
    scene: Option<Scene>,
    batch: Batch,
    images: Vec<textures::Image>,
    mats: Vec<MatDef>,
}

pub struct PcView {
    pub area: gtk::GLArea,
    /// Det siden setter inn: flaten, eller stillbildet mens den er sluppet.
    pub dock: screen::Dock,
    /// Innsiden bygges på nytt etter en hvile. Til da vises stillbildet.
    inner_missing: Cell<bool>,
    view: RefCell<View>,
    scene: RefCell<Option<Scene>>,
    /// Ferdig bygd, venter på opplasting i neste bilde.
    built: RefCell<Option<Built>>,
    inner: RefCell<Option<Inner>>,
    /// Nettene til innsiden, på vei til grafikkortet. Tomt: frigjør.
    inner_built: RefCell<Option<Batch>>,
    inner_no: Cell<u32>,
    want: RefCell<(Config, Labels)>,
    gpu: RefCell<Option<Renderer>>,
    ropes: RefCell<Vec<Comp>>,
    lcd: RefCell<Option<String>>,
    lcd_dirty: Cell<bool>,
    lcd_accent: Cell<[f32; 3]>,
    /// Det siste bildet, og hva numrene i det betyr (plukking).
    last: RefCell<Option<Drawn>>,
    size: Cell<(i32, i32)>,
    tiles: RefCell<screen::Tiles>,
    failed: Cell<bool>,
    running: Cell<bool>,
    building: Cell<bool>,
    generation: Cell<u32>,
    started: std::time::Instant,
    /// Bildet må tegnes på nytt før det vises.
    stale: Cell<bool>,
    pending_pick: Cell<Option<(f32, f32)>>,
    pick_idle: Cell<bool>,
    pub on_hover: crate::widgets::Slot<dyn Fn(Option<Target>, f32, f32)>,
    /// Klikk: delen (eller tomt) og om det var et dobbeltklikk.
    pub on_pick: crate::widgets::Slot<dyn Fn(Option<Target>, bool)>,
    pub on_change: crate::widgets::Slot<dyn Fn()>,
    pub on_wake: crate::widgets::Slot<dyn Fn()>,
    pub on_fail: crate::widgets::Slot<dyn Fn(String)>,
    pub on_ready: crate::widgets::Slot<dyn Fn()>,
    drag_last: Cell<(f64, f64)>,
    drag_moved: Cell<bool>,
    drag_vel: Cell<(f32, f64)>,
    last_click: Cell<(f64, Option<Target>)>,
}

impl PcView {
    pub fn new(cfg: Config, labels: Labels) -> Rc<PcView> {
        let me: Rc<RefCell<std::rc::Weak<PcView>>> = Rc::default();
        let w = me.clone();
        let area: gtk::GLArea = screen::Screen::new(move |snap| w.borrow().upgrade().is_some_and(|v| v.present(snap))).upcast();
        area.set_allowed_apis(gdk::GLAPI::GLES);
        area.set_required_version(3, 0);
        area.set_has_depth_buffer(false);
        area.set_has_stencil_buffer(false);
        area.set_auto_render(false);
        area.set_hexpand(true);
        area.set_vexpand(true);
        area.set_focusable(true);
        area.set_focus_on_click(true);
        area.add_css_class("pc-view");
        area.set_accessible_role(gtk::AccessibleRole::Application);
        area.update_property(&[
            gtk::accessible::Property::Label(tr!("PC-en i 3D")),
            gtk::accessible::Property::RoleDescription(tr!("3D-visning")),
        ]);
        let dock = screen::Dock::new(&area, true);
        let v = Rc::new(PcView {
            area,
            dock,
            inner_missing: Cell::new(false),
            view: RefCell::new(View::new()),
            scene: RefCell::new(None),
            built: RefCell::new(None),
            inner: RefCell::new(None),
            inner_built: RefCell::new(None),
            inner_no: Cell::new(0),
            want: RefCell::new((cfg, labels)),
            gpu: RefCell::new(None),
            ropes: RefCell::new(Vec::new()),
            lcd: RefCell::new(None),
            lcd_dirty: Cell::new(true),
            lcd_accent: Cell::new([0.5; 3]),
            last: RefCell::new(None),
            size: Cell::new((1, 1)),
            tiles: RefCell::default(),
            failed: Cell::new(false),
            running: Cell::new(false),
            building: Cell::new(false),
            generation: Cell::new(0),
            started: std::time::Instant::now(),
            stale: Cell::new(true),
            pending_pick: Cell::new(None),
            pick_idle: Cell::new(false),
            on_hover: RefCell::new(None),
            on_pick: RefCell::new(None),
            on_change: RefCell::new(None),
            on_wake: RefCell::new(None),
            on_fail: RefCell::new(None),
            on_ready: RefCell::new(None),
            drag_last: Cell::new((0.0, 0.0)),
            drag_moved: Cell::new(false),
            drag_vel: Cell::new((0.0, 0.0)),
            last_click: Cell::new((-1.0, None)),
        });
        *me.borrow_mut() = Rc::downgrade(&v);
        v.wire();
        v.start_build();
        v
    }

    /// Ingen ser visningen: frigjør alt på grafikkortet. Det siste bildet står.
    pub fn park(&self) {
        if self.dock.parked() {
            return;
        }
        self.set_running(false);
        let still = self.tiles.borrow().still(self.area.scale_factor() as f32);
        self.dock.park(still);
        self.built.borrow_mut().take();
        self.inner_built.borrow_mut().take();
        glib::idle_add_local_once(crate::widgets::trim_memory);
    }

    /// Bygger og laster opp på nytt etter [`PcView::park`]. Alt står som før.
    pub fn wake_up(self: &Rc<Self>) {
        if !self.dock.parked() {
            return;
        }
        self.dock.wake();
        self.inner_missing.set(self.opened().is_some());
        // Et bygg som pågår, blir brukt.
        if !self.building.get() {
            self.start_build();
        }
        self.wake();
    }

    /// Nytt oppsett eller nye navn: bygg modellen på nytt i bakgrunnen.
    pub fn set_setup(self: &Rc<Self>, cfg: Config, labels: Labels) {
        let next = (cfg, labels);
        if *self.want.borrow() == next {
            return;
        }
        *self.want.borrow_mut() = next;
        // Stillbildet viser det gamle oppsettet.
        self.dock.drop_still();
        self.start_build();
    }

    fn start_build(self: &Rc<Self>) {
        let gen_no = self.generation.get().wrapping_add(1);
        self.generation.set(gen_no);
        // Ett bygg om gangen; det siste oppsettet bygges når det pågående er ferdig.
        // Er visningen sluppet, venter det til den skal vises igjen.
        if self.building.get() || self.dock.parked() {
            return;
        }
        self.building.set(true);
        let (cfg, labels) = self.want.borrow().clone();
        textures::prepare_text(&labels);
        let w = Rc::downgrade(self);
        let t0 = std::time::Instant::now();
        let handle = gtk::gio::spawn_blocking(move || {
            std::thread::scope(|s| {
                let images = s.spawn(|| textures::all(&cfg, &layout::case(cfg.form).board, &labels));
                let model = model::build(&cfg);
                let (scene, batch, mats) = (Some(Scene::new(&cfg, &model)), batch_of(&model, 0), model::palette(&cfg));
                drop(model);
                Built { scene, batch, images: images.join().unwrap_or_else(|e| std::panic::resume_unwind(e)), mats }
            })
        });
        glib::spawn_future_local(async move {
            let res = handle.await;
            let Some(v) = w.upgrade() else { return };
            v.building.set(false);
            crate::maal::took("bygg", t0);
            let Ok(mut built) = res else {
                v.fail(tr!("Modellen kunne ikke bygges").into());
                return;
            };
            *v.scene.borrow_mut() = built.scene.take();
            if v.dock.parked() {
                return;
            }
            *v.built.borrow_mut() = Some(built);
            {
                let mut s = v.view.borrow_mut();
                s.solo_fitted(true);
                s.fit_soon = true;
                s.ropes_dirty = true;
                s.dirty = true;
            }
            if v.generation.get() != gen_no {
                v.start_build();
            }
            // Det som er åpnet, følger det nye oppsettet.
            if v.opened().is_some() {
                v.build_inner(false);
            }
            v.repaint();
            v.change();
        });
    }

    /// Åpner en komponent, eller går tilbake til hele maskinen (`None`).
    /// Innsiden bygges først nå, og slippes når den er lukket.
    pub fn open(self: &Rc<Self>, t: Option<Target>, e: f64) {
        if self.opened() == t {
            return;
        }
        match t {
            Some(t) => {
                self.with(|v| {
                    v.open = Some(t.outer());
                    v.inner_goal = e.clamp(0.0, 1.0);
                });
                self.build_inner(true);
            }
            None => {
                self.inner_missing.set(false);
                self.inner_no.set(self.inner_no.get().wrapping_add(1));
                self.with(View::leave);
                self.change();
            }
        }
    }

    pub fn opened(&self) -> Option<Target> {
        self.view.borrow().open
    }

    fn build_inner(self: &Rc<Self>, enter: bool) {
        let Some(t) = self.opened().filter(|_| !self.dock.parked()) else { return };
        let no = self.inner_no.get().wrapping_add(1);
        self.inner_no.set(no);
        let (cfg, labels) = self.want.borrow().clone();
        textures::prepare_text(&labels);
        let w = Rc::downgrade(self);
        let handle = gtk::gio::spawn_blocking(move || {
            let plan = inside::plan(t, &cfg, &labels);
            let m = inside::shape::build(&plan, &cfg);
            (Inner::new(&cfg, plan, &m), batch_of(&m, batch::INNER))
        });
        glib::spawn_future_local(async move {
            let res = handle.await;
            let Some(v) = w.upgrade() else { return };
            // Noe annet er åpnet eller lukket i mellomtiden.
            if v.inner_no.get() != no {
                return;
            }
            v.inner_missing.set(false);
            let Ok((inner, batch)) = res else { return };
            // Er en annen komponent åpen fra før, byttes den uten omvei.
            let first = enter || v.view.borrow().stash.is_none();
            v.with(|s| {
                if first {
                    s.enter(&inner);
                }
                s.fit_soon = true;
                s.dirty = true;
            });
            *v.inner.borrow_mut() = Some(inner);
            if v.dock.parked() {
                return;
            }
            *v.inner_built.borrow_mut() = Some(batch);
            v.repaint();
            v.change();
        });
    }

    fn wire(self: &Rc<Self>) {
        let w = Rc::downgrade(self);
        self.area.connect_realize(move |a| {
            let Some(v) = w.upgrade() else { return };
            a.make_current();
            if let Some(e) = a.error() {
                v.fail(trf!("GL kunne ikke startes: {feil}", feil = e));
            }
        });
        let w = Rc::downgrade(self);
        self.area.connect_unrealize(move |a| {
            let Some(v) = w.upgrade() else { return };
            a.make_current();
            let gpu = v.gpu.borrow_mut().take();
            if a.error().is_none()
                && let Some(r) = gpu
            {
                r.destroy();
            }
            v.last.borrow_mut().take();
            v.tiles.borrow_mut().clear();
            v.stale.set(true);
            v.lcd_dirty.set(true);
        });
        let w = Rc::downgrade(self);
        self.area.connect_render(move |_, _| {
            if let Some(v) = w.upgrade() {
                v.render();
            }
            glib::Propagation::Stop
        });
        // Et nytt mål gir nye, tomme buffere, også når ingenting beveger seg.
        let w = Rc::downgrade(self);
        self.area.connect_resize(move |_, _, _| {
            if let Some(v) = w.upgrade() {
                v.with(|s| s.dirty = true);
                v.wake();
            }
        });
        self.bind_input();
    }

    fn fail(&self, msg: String) {
        if self.failed.replace(true) {
            return;
        }
        eprintln!("PC-visning: {msg}");
        if let Some(f) = self.on_fail.borrow().as_ref() {
            f(msg);
        }
    }

    pub fn ready(&self) -> bool {
        self.last.borrow().is_some() && self.built.borrow().is_none() && !self.building.get() && self.inner_built.borrow().is_none() && (self.opened().is_none() || self.inner.borrow().is_some())
    }

    /// Laster opp en ny modell når den er bygd. `false` når det ikke er noe å tegne.
    fn sync_gpu(self: &Rc<Self>) -> Result<bool, String> {
        let t0 = std::time::Instant::now();
        let first = self.gpu.borrow().is_none();
        if first {
            if self.built.borrow().is_none() {
                // Konteksten er laget på nytt; nettene ble sluppet etter forrige opplasting.
                if !self.building.get() {
                    self.start_build();
                }
                return Ok(false);
            }
            *self.gpu.borrow_mut() = Some(Renderer::new(crate::lys3d::renderer::context())?);
        }
        let mut gpu = self.gpu.borrow_mut();
        let Some(r) = gpu.as_mut() else { return Ok(false) };
        if let Some(b) = self.built.borrow_mut().take() {
            r.set_model(&b.batch, &b.mats)?;
            for i in &b.images {
                r.set_texture(i)?;
            }
            glib::idle_add_local_once(crate::widgets::trim_memory);
            crate::maal::took("opplasting", t0);
        }
        if let Some(b) = self.inner_built.borrow_mut().take() {
            r.set_inner(&b)?;
        }
        if self.lcd_dirty.replace(false)
            && let Some(img) = textures::lcd(self.lcd.borrow().as_deref(), self.lcd_accent.get())
        {
            r.set_texture(&img)?;
        }
        let mut v = self.view.borrow_mut();
        if std::mem::take(&mut v.ropes_dirty)
            && let Some(s) = self.scene.borrow().as_ref()
        {
            let list = model::ropes_at(&s.case, &s.cfg, |c, l| v.rope_place(s, c, l));
            let (comps, mut data): (Vec<_>, Vec<_>) = list.into_iter().unzip();
            v.set_ropes(s, &comps, &mut data);
            let pieces: Vec<_> = (0..data.len()).map(|i| (i, false)).collect();
            r.set_ropes(&Batch::new(&data, &pieces, batch::ROPES))?;
            *self.ropes.borrow_mut() = comps;
            v.flow_dirty = true;
        }
        if v.flow_in > 0.0
            && v.flow_dirty
            && let Some(s) = self.scene.borrow().as_ref()
        {
            let (verts, idx) = flow::ribbons(&flow::lines(&s.case, &s.cfg, v.explode));
            r.set_flow(&verts, &idx);
            v.flow_dirty = false;
        }
        Ok(true)
    }

    /// Bildet slik det skal se ut nå, i piksler, og om det er det første.
    /// Konteksten er gjeldende.
    fn next(self: &Rc<Self>) -> Option<(Drawn, (i32, i32), bool)> {
        if self.failed.get() {
            return None;
        }
        let a = &self.area;
        if a.error().is_some() {
            self.fail(tr!("GL-feil i GLArea").into());
            return None;
        }
        let scale = a.scale_factor();
        let (w, h) = self.pixels();
        self.size.set((w, h));
        if self.scene.borrow().is_none() || self.inner_missing.get() {
            return None;
        }
        let fresh = self.last.borrow().is_none();
        match self.sync_gpu() {
            Ok(true) => {}
            Ok(false) => return None,
            Err(e) => {
                self.fail(trf!("3D-modellen kunne ikke startes: {feil}", feil = e));
                return None;
            }
        }
        let scene = self.scene.borrow();
        let s = scene.as_ref()?;
        let inner = self.inner.borrow();
        let world = World { s, inner: inner.as_ref() };
        let mut v = self.view.borrow_mut();
        if v.adapt_after.is_infinite() {
            v.adapt_after = self.now() + 3.0;
        }
        let aspect = w as f32 / h as f32;
        if (v.aspect - aspect).abs() > 1e-3 || fresh {
            v.aspect = aspect;
            v.jump = true;
            v.solo_fitted(true);
            v.fit(world);
        }
        let f = v.frame(world, &self.ropes.borrow(), w, h, scale as f32);
        v.dirty = false;
        Some((f, (w, h), fresh))
    }

    fn shown(self: &Rc<Self>, frame: Drawn, fresh: bool) {
        *self.last.borrow_mut() = Some(frame);
        if self.dock.has_still() {
            let w = Rc::downgrade(self);
            glib::idle_add_local_once(move || {
                if let Some(v) = w.upgrade().filter(|v| !v.dock.parked()) {
                    v.dock.drop_still();
                }
            });
        }
        if fresh && let Some(f) = self.on_ready.borrow().as_ref() {
            f();
        }
    }

    /// Tegner i bufferen GTK har bundet (render-signalet).
    fn render(self: &Rc<Self>) {
        let Some((frame, (w, h), fresh)) = self.next() else { return };
        if let Some(r) = self.gpu.borrow_mut().as_mut() {
            r.render(&frame.0, w, h);
            debug_count();
        }
        self.shown(frame, fresh);
    }

    /// Størrelsen på flaten i piksler.
    fn pixels(&self) -> (i32, i32) {
        let (a, s) = (&self.area, self.area.scale_factor());
        ((a.width() * s).max(1), (a.height() * s).max(1))
    }

    /// Med brutt skala ville skjøtene mellom rutene synes. Da er alt én rute.
    fn whole(&self) -> bool {
        let scale = f64::from(self.area.scale_factor());
        self.area.native().and_then(|n| n.surface()).is_some_and(|s| (s.scale() - scale).abs() > 1e-6)
    }

    /// Et nytt bilde i neste øyeblikksbilde av vinduet.
    fn repaint(&self) {
        self.stale.set(true);
        self.area.queue_render();
    }

    /// Tegner fra løkka. Står kameraet, hentes bildet uten å vente på
    /// grafikkortet ([`PcView::poll`]). Ellers vises det nå, så det følger hånden.
    fn draw(self: &Rc<Self>) {
        if !crate::widgets::cairo_renderer() || self.stale.get() || self.last.borrow().is_none() || !self.tiles.borrow().shows(self.pixels(), self.whole()) {
            return self.repaint();
        }
        self.area.make_current();
        let Some((frame, size, _)) = self.next() else { return };
        let whole = self.whole();
        let done = {
            let (mut gpu, last, mut tiles) = (self.gpu.borrow_mut(), self.last.borrow(), self.tiles.borrow_mut());
            let (Some(r), Some(old)) = (gpu.as_mut(), last.as_ref()) else { return };
            if frame.0.view_proj == old.0.view_proj {
                tiles.start(r, &frame.0, Some(&old.0), size, whole)
            } else {
                tiles.update(r, &frame.0, Some(&old.0), size, whole).map(|n| (n > 0, n > 0))
            }
        };
        match done {
            Ok((new, now)) => {
                if new {
                    debug_count();
                }
                if now {
                    self.area.queue_draw();
                }
                self.shown(frame, false);
            }
            Err(e) => {
                eprintln!("PC-visning: {e}");
                *self.last.borrow_mut() = None;
                self.repaint();
            }
        }
    }

    /// Viser bildet fra forrige steg når det er framme. Siden kaller den i hvert
    /// steg, også når det er for tidlig å tegne et nytt.
    pub fn poll(&self) {
        if !self.tiles.borrow().waiting() {
            return;
        }
        self.area.make_current();
        let mut gpu = self.gpu.borrow_mut();
        let Some(r) = gpu.as_mut() else { return };
        if self.tiles.borrow_mut().finish(r, false).is_some_and(|n| n > 0) {
            self.area.queue_draw();
        }
    }

    /// Leverer bildet selv når vinduet tegnes med cairo (`screen`). `false`
    /// når det ikke er noe å vise ennå.
    fn present(self: &Rc<Self>, snap: &gtk::Snapshot) -> bool {
        // Løkka har tegnet det som er nytt.
        if !self.stale.get() && self.last.borrow().is_some() && self.tiles.borrow().shows(self.pixels(), self.whole()) {
            self.tiles.borrow().show(snap, self.area.scale_factor() as f32);
            return true;
        }
        self.area.make_current();
        let Some((frame, size, fresh)) = self.next() else { return false };
        let scale = self.area.scale_factor();
        let whole = self.whole();
        self.stale.set(false);
        let done = {
            let mut gpu = self.gpu.borrow_mut();
            let Some(r) = gpu.as_mut() else { return false };
            let last = self.last.borrow();
            self.tiles.borrow_mut().update(r, &frame.0, last.as_ref().map(|l| &l.0), size, whole)
        };
        match done {
            Ok(n) => {
                if n > 0 {
                    debug_count();
                }
                self.tiles.borrow().show(snap, scale as f32);
                self.shown(frame, fresh);
                true
            }
            Err(e) => {
                self.fail(trf!("3D-modellen kunne ikke startes: {feil}", feil = e));
                false
            }
        }
    }

    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// Ett steg i løkka (fra sidens tick). `true` så lenge det er mer å gjøre.
    pub fn advance(self: &Rc<Self>) -> bool {
        if !self.running.get() || self.failed.get() {
            return false;
        }
        let scene = self.scene.borrow();
        let Some(s) = scene.as_ref() else { return true };
        let (busy, draw, dirty) = {
            let inner = self.inner.borrow();
            let mut v = self.view.borrow_mut();
            let (busy, draw) = v.advance(self.now(), World { s, inner: inner.as_ref() });
            (busy, draw, v.dirty)
        };
        // Lukket og framme: innsiden trengs ikke lenger.
        let closed = {
            let v = self.view.borrow();
            v.open.is_none() && v.into <= 0.0 && v.inner_e <= 0.0
        };
        if closed && self.inner.borrow_mut().take().is_some() {
            *self.inner_built.borrow_mut() = Some(Batch::default());
            self.repaint();
        }
        drop(scene);
        if draw {
            self.draw();
        }
        self.poll();
        busy || dirty || self.tiles.borrow().waiting()
    }

    pub fn set_running(&self, on: bool) {
        self.running.set(on);
        if on {
            self.wake();
        } else {
            self.view.borrow_mut().last_now = 0.0;
        }
    }

    fn wake(&self) {
        if let Some(f) = self.on_wake.borrow().as_ref() {
            f();
        }
    }

    fn change(&self) {
        self.wake();
        if let Some(f) = self.on_change.borrow().as_ref() {
            f();
        }
    }

    fn with(&self, f: impl FnOnce(&mut View)) {
        f(&mut self.view.borrow_mut());
    }

    // ---- Styring fra siden ----

    /// Termisk visning og luftstrøm.
    pub fn set_layers(&self, thermal: bool, airflow: bool) {
        let same = {
            let v = self.view.borrow();
            (v.thermal, v.airflow) == (thermal, airflow)
        };
        if !same {
            self.with(|v| v.set_layers(thermal, airflow));
            self.wake();
        }
    }

    /// De siste målte temperaturene, i hele grader.
    pub fn set_heat(&self, h: &Heat) {
        if self.view.borrow().heat == *h {
            return;
        }
        self.with(|v| {
            v.heat.clone_from(h);
            v.dirty |= v.thermal || v.heat_in > 0.0;
        });
        self.wake();
    }

    pub fn set_motion(&self, m: Level) {
        if self.view.borrow().motion == m {
            return;
        }
        self.with(|v| {
            v.motion = m;
            v.dirty = true;
        });
        self.wake();
    }

    pub fn slow(&self) -> bool {
        self.view.borrow().slow
    }

    pub fn set_colors(&self, bg: gdk::RGBA, accent: gdk::RGBA) {
        let (bg, accent) = ([bg.red(), bg.green(), bg.blue()], [accent.red(), accent.green(), accent.blue()].map(srgb_lin));
        let same = {
            let v = self.view.borrow();
            v.bg == bg && v.accent == accent
        };
        if same {
            return;
        }
        self.with(|v| {
            v.bg = bg;
            v.accent = accent;
            v.dirty = true;
        });
        // Et stillbilde i det gamle temaet passer ikke lenger.
        self.dock.drop_still();
        self.wake();
    }

    /// Aksentlyset (sRGB 0–1), svart når det er av.
    pub fn set_light(&self, c: [f32; 3]) {
        let lin = c.map(srgb_lin);
        let changed = self.view.borrow().led != lin;
        if changed {
            self.with(|v| {
                v.led = lin;
                v.dirty = true;
            });
            let on = c.iter().any(|v| *v > 0.02);
            self.lcd_accent.set(if on { c } else { [0.55, 0.57, 0.6] });
            self.lcd_dirty.set(true);
            self.wake();
        }
    }

    /// Teksten på pumpeskjermen: målt prosessortemperatur, eller ingenting.
    pub fn set_lcd(&self, t: Option<String>) {
        if *self.lcd.borrow() != t {
            *self.lcd.borrow_mut() = t;
            self.lcd_dirty.set(true);
            self.with(|v| v.dirty = true);
            self.wake();
        }
    }

    /// Målt eller anslått fart. Bildet vekkes bare når en vifte skal starte.
    pub fn show_fans(&self, f: &Fans) {
        let start = {
            let mut v = self.view.borrow_mut();
            v.wheels.fans != *f && v.wheels.set(f) && v.eff_motion() == Level::Full
        };
        if start {
            self.wake();
        }
    }

    pub fn set_explode(&self, e: f64, follow: bool) {
        self.with(|v| v.set_explode(e, follow));
        self.change();
    }

    pub fn set_hide(&self, h: Hide) {
        self.with(|v| v.set_hide(h));
        self.change();
    }

    pub fn set_view(&self, name: &str) {
        self.with(|v| v.set_view(name));
        self.change();
    }

    pub fn reset_view(&self) {
        self.set_view(VIEWS[0].0);
    }

    pub fn rotate_by(&self, dy: f32, dp: f32) {
        self.with(|v| v.rotate_by(dy, dp));
        self.change();
    }

    pub fn zoom_by(&self, f: f32) {
        self.with(|v| v.zoom_by(f));
        self.change();
    }

    pub fn select(&self, c: Option<Target>) {
        self.with(|v| {
            if v.selected != c {
                v.selected = c;
                v.dirty = true;
            }
        });
        self.wake();
    }

    /// Delen som pekes på i listen ved siden av.
    pub fn set_hover(&self, c: Option<Target>) {
        self.with(|v| {
            if v.hover != c {
                v.hover = c;
                v.dirty = true;
            }
        });
        self.wake();
    }

    pub fn focus_on(&self, c: Option<Target>) {
        self.with(|v| v.focus_on(c));
        self.change();
    }

    pub fn focused(&self) -> Option<Target> {
        self.view.borrow().focus
    }

    pub fn current_view(&self) -> Option<&'static str> {
        self.view.borrow().current_view()
    }

    pub fn saved(&self) -> Saved {
        let v = self.view.borrow();
        let g = v.stash.or(v.solo.stash).map_or(v.goal, |s| s.0);
        Saved { yaw: wrap(g.yaw), pitch: g.pitch, zoom: g.zoom, explode: v.explode_goal, hide: v.hide }
    }

    /// Kameraet og valgene som tekst, og om grafikkortet er sluppet.
    pub(crate) fn debug_state(&self) -> (String, bool) {
        let v = self.view.borrow();
        let g = v.goal;
        let text = format!("{:.1} {:.1} {:.3} {:.0} {:.0?} skilt {:.2} {:?} valgt {:?} naer {:?} aapnet {:?} {:.2} varme {} luft {}", g.yaw, g.pitch, g.zoom, g.dist, g.target, v.explode_goal, v.hide, v.selected, v.focus, v.open, v.inner_goal, v.thermal, v.airflow);
        (text, self.dock.parked() && self.gpu.borrow().is_none() && self.built.borrow().is_none() && !self.area.is_realized())
    }

    /// Setter kamera og lag direkte, uten animasjon.
    pub fn restore(&self, s: Saved) {
        self.with(|v| {
            v.goal.yaw = s.yaw;
            v.goal.pitch = s.pitch.clamp(PITCH.0, PITCH.1);
            v.goal.zoom = s.zoom.clamp(ZOOM.0, ZOOM.1);
            v.cam = v.goal;
            v.explode_goal = s.explode.clamp(0.0, 1.0);
            v.explode = v.explode_goal;
            v.hide = s.hide;
            v.vis = v.vis_goal();
            v.fit_soon = true;
            v.jump = true;
            v.ropes_dirty = true;
            v.dirty = true;
        });
        self.change();
    }

    /// Beskrivelsen for skjermlesere.
    pub fn describe(&self) -> String {
        let v = self.view.borrow();
        let angle = match v.current_view() {
            Some(id) => VIEWS.iter().find(|x| x.0 == id).map_or("", |x| (x.1)()),
            None => tr!("Fri vinkel"),
        };
        let e = if v.open.is_some() { v.inner_goal } else { v.explode_goal };
        trf!("PC-en i 3D. Vinkel: {vinkel}. Delene er skilt {prosent}.", vinkel = angle, prosent = fmt::pct(Some(e * 100.0), 0))
    }

    // ---- Input ----

    fn bind_input(self: &Rc<Self>) {
        let a = &self.area;
        let drag = gtk::GestureDrag::new();
        let w = Rc::downgrade(self);
        drag.connect_drag_begin(move |_, _, _| {
            let Some(v) = w.upgrade() else { return };
            v.area.grab_focus();
            v.drag_last.set((0.0, 0.0));
            v.drag_moved.set(false);
            v.drag_vel.set((0.0, v.now()));
            v.with(|s| s.vel = 0.0);
        });
        let w = Rc::downgrade(self);
        drag.connect_drag_update(move |_, dx, dy| {
            let Some(v) = w.upgrade() else { return };
            if !v.drag_moved.get() {
                if dx.hypot(dy) < 4.0 {
                    return;
                }
                v.drag_moved.set(true);
                v.with(|s| {
                    s.drag = true;
                    s.hover = None;
                });
                v.area.add_css_class("dragging");
                if let Some(f) = v.on_hover.borrow().as_ref() {
                    f(None, 0.0, 0.0);
                }
            }
            let (lx, ly) = v.drag_last.get();
            let (ddx, ddy) = ((dx - lx) as f32, (dy - ly) as f32);
            v.drag_last.set((dx, dy));
            let k = 0.32;
            let now = v.now();
            let (pv, pt) = v.drag_vel.get();
            let ms = ((now - pt) * 1000.0).max(1.0) as f32;
            v.drag_vel.set((pv + ((-ddx * k * 1000.0 / ms) - pv) * 0.5, now));
            v.with(|s| {
                s.cam.yaw -= ddx * k * s.turn_dir();
                s.goal.yaw = s.cam.yaw;
                s.cam.pitch = s.tilt(s.cam.pitch + ddy * k * 0.8);
                s.guide_own |= s.guide.is_some() && s.solo.on.is_none();
                s.goal.pitch = s.cam.pitch;
                s.dirty = true;
            });
            v.change();
        });
        let w = Rc::downgrade(self);
        drag.connect_drag_end(move |g, _, _| {
            let Some(v) = w.upgrade() else { return };
            v.area.remove_css_class("dragging");
            let moved = v.drag_moved.get();
            let (vel, t) = v.drag_vel.get();
            let recent = (v.now() - t) * 1000.0 < 80.0;
            v.with(|s| {
                s.drag = false;
                if moved && recent && s.motion == Level::Full {
                    s.vel = vel.clamp(-400.0, 400.0) * s.turn_dir();
                }
            });
            if !moved && let Some((x, y)) = g.start_point() {
                v.click(x as f32, y as f32);
            }
            v.wake();
        });
        a.add_controller(drag);
        let motion = gtk::EventControllerMotion::new();
        let w = Rc::downgrade(self);
        motion.connect_motion(move |_, x, y| {
            let Some(v) = w.upgrade() else { return };
            if v.view.borrow().drag {
                return;
            }
            v.pending_pick.set(Some((x as f32, y as f32)));
            if !v.pick_idle.replace(true) {
                let w2 = Rc::downgrade(&v);
                glib::idle_add_local_once(move || {
                    if let Some(v) = w2.upgrade() {
                        v.pick_idle.set(false);
                        v.do_hover();
                    }
                });
            }
        });
        let w = Rc::downgrade(self);
        motion.connect_leave(move |_| {
            let Some(v) = w.upgrade() else { return };
            v.pending_pick.set(None);
            v.set_hover(None);
            if let Some(f) = v.on_hover.borrow().as_ref() {
                f(None, 0.0, 0.0);
            }
        });
        a.add_controller(motion);
        let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        let w = Rc::downgrade(self);
        scroll.connect_scroll(move |_, _, dy| {
            let Some(v) = w.upgrade() else { return glib::Propagation::Proceed };
            v.zoom_by((-dy as f32 * 0.16).exp());
            glib::Propagation::Stop
        });
        a.add_controller(scroll);
    }

    /// Delen under et punkt i GLArea-ens koordinater (logiske piksler).
    pub fn pick_at(&self, x: f32, y: f32) -> Option<Target> {
        let last = self.last.borrow();
        let (f, picks) = last.as_ref()?;
        let gpu = self.gpu.borrow();
        let r = gpu.as_ref()?;
        self.area.make_current();
        if self.area.error().is_some() {
            return None;
        }
        let (w, h) = self.size.get();
        let s = self.area.scale_factor() as f32;
        let id = r.pick(f, (x * s).round() as i32, (y * s).round() as i32, w, h);
        picks.get((id as usize).checked_sub(1)?).copied()
    }

    fn do_hover(&self) {
        let Some((x, y)) = self.pending_pick.take() else { return };
        let c = self.pick_at(x, y);
        self.set_hover(c);
        if let Some(f) = self.on_hover.borrow().as_ref() {
            f(c, x, y);
        }
    }

    fn click(&self, x: f32, y: f32) {
        let c = self.pick_at(x, y);
        let (t, before) = self.last_click.get();
        let now = self.now();
        let double = now - t < 0.4 && before == c;
        self.last_click.set((if double { -1.0 } else { now }, c));
        if let Some(f) = self.on_pick.borrow().as_ref() {
            f(c, double);
        }
    }
}

#[cfg(test)]
#[path = "tests/bench.rs"]
pub(crate) mod bench;
#[cfg(test)]
mod tests;
