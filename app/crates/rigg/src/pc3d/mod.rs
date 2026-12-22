//! PC-modellen på PC-visning: en hel stasjonær maskin i 3D (`GtkGLArea` med
//! GLES 3.0) som kan eksploderes, vris og klikkes på, og en flat reserve.
//!
//! - [`layout`] er målene, og hvor delene glir (delt av 3D og 2D).
//! - [`parts`] er navnene og forklaringene.
//! - [`model`], [`textures`], [`renderer`] er geometri, kretskort og tegning.
//! - [`flat`] er 2D-visningen.
//!
//! [`PcView`] er kameraet, glidningen, peking og input. Den tegner bare når
//! noe endrer seg eller viftene går, og stopper helt når siden er skjult.
//! Modellen bygges i en egen tråd; et nytt oppsett byttes inn uten at
//! kameraet flytter seg.

pub mod flat;
pub mod layout;
pub mod model;
pub mod parts;
pub mod renderer;
pub mod textures;

use crate::motion::Level;
use glam::{Mat3, Mat4, Vec3};
use gtk::prelude::*;
use gtk::{gdk, glib};
use layout::{Case, Form, Layer};
pub use parts::Comp;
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

/// Oppsettet slik det bygges: alle «auto» er avgjort og alt får plass.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub form: Form,
    pub ram: u8,
    pub aio: bool,
    pub push_pull: bool,
    pub radiator: u16,
    /// Radiatoren i toppen (ellers i fronten).
    pub top: bool,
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
            top: s.placement != "front",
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

/// Plassen til NVMe, 2,5" og 3,5" i hvert format.
pub fn disk_room(form: Form) -> [usize; 3] {
    let m2 = layout::board(form).m2.len();
    match form {
        Form::Itx => [m2, 1, 2],
        _ => [m2, 3, 4],
    }
}

/// Teller de interne diskene i `get_system`. Flyttbare disker (USB) står ikke
/// i kabinettet. `None` når disklisten ikke er lest ennå.
pub fn count_disks(system: &serde_json::Value) -> Option<[usize; 3]> {
    let list = system["disks"]["disks"].as_array()?;
    let mut n = [0; 3];
    for d in list.iter().filter(|d| internal(d)) {
        n[disk_slot(d)] += 1;
    }
    Some(n)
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
    comp: Comp,
    layer: Layer,
    at: Mat4,
    spin: f32,
    pass: Pass,
    cast: bool,
    lo: Vec3,
    hi: Vec3,
}

/// Modellen uten nett: det kameraet og tegningen trenger.
struct Scene {
    cfg: Config,
    case: Case,
    pieces: Vec<PieceMeta>,
}

impl Scene {
    fn new(cfg: &Config, m: &model::Model) -> Scene {
        let pieces = m
            .pieces
            .iter()
            .map(|p| {
                let (lo, hi) = m.piece_bounds(p);
                PieceMeta { comp: p.comp, layer: p.layer, at: p.at, spin: p.spin, pass: p.pass, cast: p.cast, lo, hi }
            })
            .collect();
        Scene { cfg: cfg.clone(), case: m.case.clone(), pieces }
    }

    /// Hjørnene til alle bitene som er med, når glideren står på `e`.
    fn corners(&self, e: f64, want: impl Fn(Comp) -> bool) -> Vec<Vec3> {
        let mut out = Vec::new();
        for p in self.pieces.iter().filter(|p| want(p.comp)) {
            let m = layout::layer_matrix(p.layer, &self.cfg, &self.case, e);
            for i in 0..8 {
                let c = Vec3::new(if i & 1 == 0 { p.lo.x } else { p.hi.x }, if i & 2 == 0 { p.lo.y } else { p.hi.y }, if i & 4 == 0 { p.lo.z } else { p.hi.z });
                out.push(m.transform_point3(c));
            }
        }
        out
    }
}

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
    clear: [f32; parts::COMPS.len()],
    hover: Option<Comp>,
    selected: Option<Comp>,
    focus: Option<Comp>,
    fan_angle: f32,
    gpu_angle: f32,
    /// Målt viftefart på skjermkortet (prosent).
    gpu_pct: f32,
    gpu_rate: f32,
    rate: f32,
    led: [f32; 3],
    accent: [f32; 3],
    bg: [f32; 3],
    motion: Level,
    dirty: bool,
    shadow_dirty: bool,
    /// Noe er flyttet siden siste bilde, men det var for tidlig å tegne.
    pending: bool,
    ropes_dirty: bool,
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
            clear: [1.0; parts::COMPS.len()],
            hover: None,
            selected: None,
            focus: None,
            fan_angle: 0.4,
            gpu_angle: 1.1,
            gpu_pct: 0.0,
            gpu_rate: 0.0,
            rate: 0.0,
            led: [0.0; 3],
            accent: [0.09, 0.33, 0.93],
            bg: [0.086, 0.094, 0.106],
            motion: Level::Full,
            dirty: true,
            shadow_dirty: true,
            pending: false,
            ropes_dirty: true,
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
    fn clear_goal(&self, c: Comp) -> f32 {
        if self.focus.is_some_and(|f| parts::covers(c, f)) { 0.0 } else { 1.0 }
    }

    fn vis_of(&self, c: Comp) -> f32 {
        self.clear[c.index()] * if c.on_board() {
            1.0
        } else if c == Comp::Glass {
            self.vis[0].min(self.vis[1])
        } else {
            self.vis[1]
        }
    }

    fn touch(&mut self) {
        self.dirty = true;
        if self.motion != Level::Full {
            self.cam = self.goal;
            self.clear = std::array::from_fn(|i| self.clear_goal(parts::COMPS[i]));
            self.shadow_dirty = true;
        }
    }

    fn set_explode(&mut self, e: f64, follow: bool) {
        self.explode_goal = e.clamp(0.0, 1.0);
        if follow || self.motion != Level::Full {
            self.explode = self.explode_goal;
        }
        self.ropes_dirty = true;
        self.shadow_dirty = true;
        self.fit_soon = true;
        self.dirty = true;
    }

    fn set_hide(&mut self, h: Hide) {
        self.hide = h;
        if self.motion != Level::Full {
            self.vis = self.vis_goal();
        }
        if self.focus.is_some_and(|c| h.hides(c)) {
            self.focus = None;
        }
        self.shadow_dirty = true;
        self.fit_soon = true;
        self.dirty = true;
    }

    fn set_view(&mut self, name: &str) {
        let Some(v) = VIEWS.iter().find(|v| v.0 == name) else { return };
        self.goal.yaw = self.cam.yaw + wrap(v.2 - self.cam.yaw);
        self.goal.pitch = v.3;
        self.goal.zoom = 1.0;
        self.focus = None;
        self.vel = 0.0;
        self.fit_soon = true;
        self.touch();
    }

    fn rotate_by(&mut self, dy: f32, dp: f32) {
        self.goal.yaw += dy;
        self.goal.pitch = (self.goal.pitch + dp).clamp(PITCH.0, PITCH.1);
        self.vel = 0.0;
        self.touch();
    }

    fn zoom_by(&mut self, f: f32) {
        self.goal.zoom = (self.goal.zoom * f).clamp(ZOOM.0, ZOOM.1);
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

    fn fit(&mut self, s: &Scene) {
        let e = self.explode_goal;
        let (dist, target) = match self.focus {
            Some(f) => {
                let pts = s.corners(e, |c| c == f);
                let (d, t) = self.frame_points(&pts, 0.62);
                // Små deler skal ikke fylle hele bildet.
                (d.max(150.0), t)
            }
            None => self.frame_points(&s.corners(e, |c| !self.hide.hides(c)), 0.9),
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
    fn focus_on(&mut self, c: Option<Comp>) {
        self.focus = c;
        self.goal.zoom = 1.0;
        if c.is_some() && self.goal.yaw.to_radians().cos() < 0.35 && !matches!(c, Some(Comp::Io | Comp::Front | Comp::Case | Comp::Fans)) {
            self.goal.yaw = self.cam.yaw + wrap(24.0 - self.cam.yaw);
            self.goal.pitch = 18.0;
        }
        self.vel = 0.0;
        self.fit_soon = true;
        self.touch();
    }

    /// Ett steg i løkka. Gir (mer å gjøre, tegn nå).
    fn advance(&mut self, now: f64, s: &Scene) -> (bool, bool) {
        let interval = if self.last_now > 0.0 { (now - self.last_now) * 1000.0 } else { 16.0 };
        let dt = (interval / 1000.0).min(0.1) as f32;
        let dt_real = (interval / 1000.0).min(0.5) as f32;
        self.last_now = now;
        let m = self.eff_motion();
        let full = m == Level::Full;
        let mut busy = false;
        let mut moving = false;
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
        for (i, c) in parts::COMPS.into_iter().enumerate() {
            let g = self.clear_goal(c);
            let v = &mut self.clear[i];
            if *v != g {
                *v = if full { (*v + (g - *v).signum() * dt_real / 0.35).clamp(0.0, 1.0) } else { g };
                moving = true;
            }
        }
        if std::mem::take(&mut self.fit_soon) {
            self.fit(s);
        }
        if self.vel != 0.0 && full && !self.drag {
            self.goal.yaw += self.vel * dt;
            self.cam.yaw = self.goal.yaw;
            self.vel *= (-dt / 0.28).exp();
            if self.vel.abs() < 2.0 {
                self.vel = 0.0;
            }
            self.shadow_dirty = true;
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
            if self.cam.yaw != c.yaw {
                self.shadow_dirty = true;
            }
            busy = true;
        }
        if moving {
            busy = true;
            self.shadow_dirty = true;
        }
        // Viftene: kabinettet rolig, skjermkortet etter målt fart.
        let shown = self.vis[1] > 0.02;
        let glide = |cur: f32, target: f32| if full { smooth_to(cur, target, dt, 0.7) } else { 0.0 };
        self.rate = glide(self.rate, 0.9);
        self.gpu_rate = glide(self.gpu_rate, if self.gpu_pct > 0.0 { 0.25 + self.gpu_pct / 100.0 * 1.5 } else { 0.0 });
        if self.gpu_rate < 0.01 {
            self.gpu_rate = 0.0;
        }
        if full && shown {
            self.fan_angle = (self.fan_angle + self.rate * 2.0 * PI * dt).rem_euclid(200.0 * PI);
            self.gpu_angle = (self.gpu_angle + self.gpu_rate * 2.0 * PI * dt).rem_euclid(200.0 * PI);
            busy = true;
        }
        let due = (now - self.last_draw) * 1000.0 >= 14.0;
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

    /// Vern mot treg grafikk: etter tolv trege bilder på rad stoppes de
    /// løpende animasjonene, og siden går til 2D.
    fn watch_speed(&mut self, now: f64, interval: f64, steady: bool) {
        if self.slow || !steady || now < self.adapt_after {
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

    fn frame(&self, s: &Scene, ropes: &[Comp], w: i32, h: i32, scale: f32) -> Frame {
        let aspect = w as f32 / h.max(1) as f32;
        let c = self.cam;
        let dist = c.dist / c.zoom;
        let (fwd, ..) = View::axes(c.yaw, c.pitch);
        let eye = c.target + fwd * dist;
        let up = if c.pitch.abs() > 89.0 { Vec3::Z } else { Vec3::Y };
        let view = Mat4::look_at_rh(eye, c.target, up);
        let e = self.explode;
        // Kulen rundt alt som synes, til skyggekartet og nær- og fjernplanet.
        let (mut lo, mut hi) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        for p in s.corners(e, |c| c != Comp::Glass && self.vis_of(c) > 0.02) {
            lo = lo.min(p);
            hi = hi.max(p);
        }
        let center = (lo + hi) / 2.0;
        let radius = ((hi - lo).length() / 2.0).max(80.0) * 1.01;
        let reach = eye.distance(center);
        let (near, far) = ((reach - radius * 1.5).max(dist * 0.04).max(4.0), reach + radius * 2.5);
        let view_proj = Mat4::perspective_rh_gl(FOV, aspect, near, far) * view;
        let rot = |v: Vec3| -> [f32; 3] {
            let v = v.normalize();
            let (sn, cs) = (c.yaw * DEG).sin_cos();
            [v.x * cs + v.z * sn, v.y, -v.x * sn + v.z * cs]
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
        let mut push = |mesh: MeshRef, model: Mat4, comp: Comp, pass: Pass, cast: bool, center: Vec3| {
            let vis = self.vis_of(comp);
            if vis < 0.02 {
                return;
            }
            // Ruten blekner når den er tatt av, så den ikke ligger som et slør
            // over resten.
            let fade = if pass == Pass::Glass { vis * (1.0 - 0.6 * e as f32) } else { vis };
            let (sel, hov) = (self.selected == Some(comp), self.hover == Some(comp));
            draws.push(Draw {
                mesh,
                model,
                nmat: Mat3::from_mat4(model).inverse().transpose(),
                pass: match pass {
                    Pass::Solid => 0,
                    Pass::Filter => 1,
                    Pass::Glass => 2,
                },
                fade,
                highlight: if sel && self.focus == Some(comp) { 0.12 } else if sel { 0.36 } else if hov { 0.3 } else { 0.0 },
                depth: center.distance(eye),
                // Glassruten slipper pekeren gjennom; rammen rundt kan velges.
                pick: if pass == Pass::Glass || vis < 0.5 { 0 } else { comp.index() as u32 + 1 },
                cast: cast && vis > 0.5,
                selected: sel && pass != Pass::Filter,
                hovered: hov && !sel && pass != Pass::Filter,
            });
        };
        for (i, p) in s.pieces.iter().enumerate() {
            let lm = layout::layer_matrix(p.layer, &s.cfg, &s.case, e);
            let angle = if p.comp == Comp::Gpu { self.gpu_angle } else { self.fan_angle };
            let model = if p.spin == 0.0 { lm * p.at } else { lm * p.at * Mat4::from_rotation_z(angle * p.spin) };
            push(MeshRef::Piece(i), model, p.comp, p.pass, p.cast, lm.transform_point3((p.lo + p.hi) / 2.0));
        }
        for (i, comp) in ropes.iter().enumerate() {
            push(MeshRef::Rope(i), Mat4::IDENTITY, *comp, Pass::Solid, true, Vec3::ZERO);
        }
        let leds = if self.led.iter().any(|v| *v > 0.004) { self.led_points(s) } else { Vec::new() };
        let floor_y = lo.y - 0.5;
        let floor_alpha = smoothstep(2.0, 60.0, eye.y - floor_y) * if self.vis[1] > 0.5 { 1.0 } else { 0.7 };
        Frame {
            draws,
            view_proj,
            cam: eye.to_array(),
            lights,
            accent: self.accent,
            led: self.led,
            leds,
            floor: ([center.x, floor_y, center.z], floor_alpha, radius * 2.3),
            bg: self.bg,
            center: center.to_array(),
            radius,
            shadow_dirty: self.shadow_dirty,
            scale,
        }
    }

    /// Punktene aksentlyset skinner fra: pumpen, minnet, skjermkortet og viftene.
    fn led_points(&self, s: &Scene) -> Vec<[f32; 4]> {
        let (c, cfg) = (&s.case, &s.cfg);
        let mut out = Vec::new();
        let mut add = |layer: Layer, p: [f64; 3], r: f32| {
            let m = layout::layer_matrix(layer, cfg, c, self.explode);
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
            let r = c.rear_fan();
            add(Layer::FanRear, [r[0] + 22.0, r[1], r[2]], 80.0);
        }
        out.truncate(renderer::MAX_LEDS);
        out
    }

    fn current_view(&self) -> Option<&'static str> {
        VIEWS.iter().find(|v| wrap(self.goal.yaw - v.2).abs() < 0.5 && (self.goal.pitch - v.3).abs() < 0.5).map(|v| v.0)
    }
}

/// Hurtigvalget som svarer til tilstanden.
pub fn current_layer(explode: f64, hide: Hide) -> Option<&'static str> {
    LAYERS.iter().find(|l| l.3 == hide && (l.2 - explode).abs() < 0.005).map(|l| l.0)
}

// ================================================================ GLArea

struct Built {
    model: model::Model,
    images: Vec<textures::Image>,
    mats: Vec<MatDef>,
    cfg: Config,
}

pub struct PcView {
    pub area: gtk::GLArea,
    view: RefCell<View>,
    scene: RefCell<Option<Scene>>,
    /// Ferdig bygd, venter på opplasting i neste bilde.
    built: RefCell<Option<Built>>,
    want: RefCell<(Config, Labels)>,
    gpu: RefCell<Option<Renderer>>,
    ropes: RefCell<Vec<Comp>>,
    lcd: RefCell<Option<String>>,
    lcd_dirty: Cell<bool>,
    lcd_accent: Cell<[f32; 3]>,
    last: RefCell<Option<Frame>>,
    size: Cell<(i32, i32)>,
    failed: Cell<bool>,
    running: Cell<bool>,
    building: Cell<bool>,
    generation: Cell<u32>,
    started: std::time::Instant,
    pending_pick: Cell<Option<(f32, f32)>>,
    pick_idle: Cell<bool>,
    pub on_hover: crate::widgets::Slot<dyn Fn(Option<Comp>, f32, f32)>,
    /// Klikk: delen (eller tomt) og om det var et dobbeltklikk.
    pub on_pick: crate::widgets::Slot<dyn Fn(Option<Comp>, bool)>,
    pub on_change: crate::widgets::Slot<dyn Fn()>,
    pub on_wake: crate::widgets::Slot<dyn Fn()>,
    pub on_fail: crate::widgets::Slot<dyn Fn(String)>,
    pub on_ready: crate::widgets::Slot<dyn Fn()>,
    drag_last: Cell<(f64, f64)>,
    drag_moved: Cell<bool>,
    drag_vel: Cell<(f32, f64)>,
    last_click: Cell<(f64, Option<Comp>)>,
}

impl PcView {
    pub fn new(cfg: Config, labels: Labels) -> Rc<PcView> {
        let area = gtk::GLArea::new();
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
        let v = Rc::new(PcView {
            area,
            view: RefCell::new(View::new()),
            scene: RefCell::new(None),
            built: RefCell::new(None),
            want: RefCell::new((cfg, labels)),
            gpu: RefCell::new(None),
            ropes: RefCell::new(Vec::new()),
            lcd: RefCell::new(None),
            lcd_dirty: Cell::new(true),
            lcd_accent: Cell::new([0.5; 3]),
            last: RefCell::new(None),
            size: Cell::new((1, 1)),
            failed: Cell::new(false),
            running: Cell::new(false),
            building: Cell::new(false),
            generation: Cell::new(0),
            started: std::time::Instant::now(),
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
        v.wire();
        v.start_build();
        v
    }

    /// Nytt oppsett eller nye navn: bygg modellen på nytt i bakgrunnen.
    pub fn set_setup(self: &Rc<Self>, cfg: Config, labels: Labels) {
        let next = (cfg, labels);
        if *self.want.borrow() == next {
            return;
        }
        *self.want.borrow_mut() = next;
        self.start_build();
    }

    fn start_build(self: &Rc<Self>) {
        let gen_no = self.generation.get().wrapping_add(1);
        self.generation.set(gen_no);
        // Ett bygg om gangen; det siste oppsettet bygges når det pågående er ferdig.
        if self.building.replace(true) {
            return;
        }
        let (cfg, labels) = self.want.borrow().clone();
        let w = Rc::downgrade(self);
        let handle = gtk::gio::spawn_blocking(move || {
            let model = model::build(&cfg);
            let images = textures::all(&cfg, &model.case.board, &labels);
            let mats = model::palette(&cfg);
            Built { model, images, mats, cfg }
        });
        glib::spawn_future_local(async move {
            let res = handle.await;
            let Some(v) = w.upgrade() else { return };
            v.building.set(false);
            let Ok(built) = res else {
                v.fail(tr!("Modellen kunne ikke bygges").into());
                return;
            };
            *v.scene.borrow_mut() = Some(Scene::new(&built.cfg, &built.model));
            *v.built.borrow_mut() = Some(built);
            {
                let mut s = v.view.borrow_mut();
                s.fit_soon = true;
                s.ropes_dirty = true;
                s.shadow_dirty = true;
                s.dirty = true;
            }
            if v.generation.get() != gen_no {
                v.start_build();
            }
            v.area.queue_render();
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
            v.lcd_dirty.set(true);
        });
        let w = Rc::downgrade(self);
        self.area.connect_render(move |a, _| {
            if let Some(v) = w.upgrade() {
                v.render(a);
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
        self.last.borrow().is_some() && self.built.borrow().is_none() && !self.building.get()
    }

    /// Laster opp en ny modell når den er bygd. `false` når det ikke er noe å tegne.
    fn sync_gpu(self: &Rc<Self>) -> Result<bool, String> {
        let first = self.gpu.borrow().is_none();
        if first {
            if self.built.borrow().is_none() {
                // Konteksten er laget på nytt; nettene ble sluppet etter forrige opplasting.
                self.start_build();
                return Ok(false);
            }
            *self.gpu.borrow_mut() = Some(Renderer::new(crate::lys3d::renderer::context())?);
        }
        let mut gpu = self.gpu.borrow_mut();
        let Some(r) = gpu.as_mut() else { return Ok(false) };
        if let Some(b) = self.built.borrow_mut().take() {
            let pieces: Vec<usize> = b.model.pieces.iter().map(|p| p.mesh).collect();
            r.set_model(&b.model.meshes, &pieces, &b.mats)?;
            for i in &b.images {
                r.set_texture(i)?;
            }
            glib::idle_add_local_once(crate::widgets::trim_memory);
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
            let list = model::ropes(&s.case, &s.cfg, v.explode);
            let (comps, data): (Vec<_>, Vec<_>) = list.into_iter().unzip();
            r.set_ropes(&data)?;
            *self.ropes.borrow_mut() = comps;
        }
        Ok(true)
    }

    fn render(self: &Rc<Self>, a: &gtk::GLArea) {
        if self.failed.get() {
            return;
        }
        if a.error().is_some() {
            self.fail(tr!("GL-feil i GLArea").into());
            return;
        }
        let scale = a.scale_factor();
        let (w, h) = ((a.width() * scale).max(1), (a.height() * scale).max(1));
        self.size.set((w, h));
        if self.scene.borrow().is_none() {
            return;
        }
        let fresh = self.last.borrow().is_none();
        match self.sync_gpu() {
            Ok(true) => {}
            Ok(false) => return,
            Err(e) => {
                self.fail(trf!("3D-modellen kunne ikke startes: {feil}", feil = e));
                return;
            }
        }
        let frame = {
            let scene = self.scene.borrow();
            let Some(s) = scene.as_ref() else { return };
            let mut v = self.view.borrow_mut();
            if v.adapt_after.is_infinite() {
                v.adapt_after = self.now() + 3.0;
            }
            let aspect = w as f32 / h as f32;
            if (v.aspect - aspect).abs() > 1e-3 || fresh {
                v.aspect = aspect;
                v.jump = true;
                v.fit(s);
            }
            let f = v.frame(s, &self.ropes.borrow(), w, h, scale as f32);
            v.shadow_dirty = false;
            v.dirty = false;
            f
        };
        if let Some(r) = self.gpu.borrow_mut().as_mut() {
            r.render(&frame, w, h);
        }
        *self.last.borrow_mut() = Some(frame);
        if fresh && let Some(f) = self.on_ready.borrow().as_ref() {
            f();
        }
    }

    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// Ett steg i løkka (fra sidens tick). `true` så lenge det er mer å gjøre.
    pub fn advance(&self) -> bool {
        if !self.running.get() || self.failed.get() {
            return false;
        }
        let scene = self.scene.borrow();
        let Some(s) = scene.as_ref() else { return true };
        let (busy, draw, dirty) = {
            let mut v = self.view.borrow_mut();
            let (busy, draw) = v.advance(self.now(), s);
            (busy, draw, v.dirty)
        };
        if draw {
            self.area.queue_render();
        }
        busy || dirty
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

    pub fn set_motion(&self, m: Level) {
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
        self.with(|v| {
            v.bg = [bg.red(), bg.green(), bg.blue()];
            v.accent = [accent.red(), accent.green(), accent.blue()].map(srgb_lin);
            v.dirty = true;
        });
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

    pub fn set_gpu_fan(&self, pct: f64) {
        self.with(|v| v.gpu_pct = pct.clamp(0.0, 100.0) as f32);
        self.wake();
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

    pub fn select(&self, c: Option<Comp>) {
        self.with(|v| {
            if v.selected != c {
                v.selected = c;
                v.dirty = true;
            }
        });
        self.wake();
    }

    /// Delen som pekes på i listen ved siden av.
    pub fn set_hover(&self, c: Option<Comp>) {
        self.with(|v| {
            if v.hover != c {
                v.hover = c;
                v.dirty = true;
            }
        });
        self.wake();
    }

    pub fn focus_on(&self, c: Option<Comp>) {
        self.with(|v| v.focus_on(c));
        self.change();
    }

    pub fn focused(&self) -> Option<Comp> {
        self.view.borrow().focus
    }

    pub fn current_view(&self) -> Option<&'static str> {
        self.view.borrow().current_view()
    }

    pub fn saved(&self) -> Saved {
        let v = self.view.borrow();
        Saved { yaw: wrap(v.goal.yaw), pitch: v.goal.pitch, zoom: v.goal.zoom, explode: v.explode_goal, hide: v.hide }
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
            v.shadow_dirty = true;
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
        trf!("PC-en i 3D. Vinkel: {vinkel}. Delene er skilt {prosent}.", vinkel = angle, prosent = fmt::pct(Some(v.explode_goal * 100.0), 0))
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
                s.cam.yaw -= ddx * k;
                s.goal.yaw = s.cam.yaw;
                s.cam.pitch = (s.cam.pitch + ddy * k * 0.8).clamp(PITCH.0, PITCH.1);
                s.goal.pitch = s.cam.pitch;
                s.shadow_dirty = true;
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
                    s.vel = vel.clamp(-400.0, 400.0);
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
    pub fn pick_at(&self, x: f32, y: f32) -> Option<Comp> {
        let last = self.last.borrow();
        let f = last.as_ref()?;
        let gpu = self.gpu.borrow();
        let r = gpu.as_ref()?;
        self.area.make_current();
        if self.area.error().is_some() {
            return None;
        }
        let (w, h) = self.size.get();
        let s = self.area.scale_factor() as f32;
        let id = r.pick(f, (x * s).round() as i32, (y * s).round() as i32, w, h);
        (id > 0).then(|| Comp::from_index(id as usize - 1)).flatten()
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
mod tests;
