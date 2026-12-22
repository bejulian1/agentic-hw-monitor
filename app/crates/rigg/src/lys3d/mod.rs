//! 3D-kortet på Lys (arkitektur.md 6.5): `GtkGLArea` med GLES 3.0 og
//! shaderne fra `web/js/lys3d/`, og det flate kortet som reserve.
//!
//! [`CardView`] er porten av `web/js/lys3d/view.js`: kameraet, lagene (ta
//! av, skill lagene), viftene, peking og input. Den tegner bare når noe
//! endrer seg (input, lag eller kamera som glir, effekter eller vifter som
//! går), og løpende animasjoner høyst ca. 60 ganger i sekundet. I ro tegnes
//! ingenting. Geometrien og teksturene lages i en egen tråd første gang
//! Lys vises. [`CardView::park`] frigjør alt på grafikkortet når ingen ser
//! visningen; kameraet, lagene og merkingen står til [`CardView::wake_up`].
//!
//! **Eies av 2C (Styring og Lys).**

pub mod fans;
pub mod flat;
pub mod layout;
pub mod mesh;
pub mod model;
pub mod pcbtex;
pub mod renderer;
pub mod textures;

use crate::board::parts::{self, Comp, Kind};
use crate::motion::Level;
use crate::pc3d::screen::{Dock, Screen, Tiles};
use glam::{Mat3, Mat4, Vec3, Vec4};
use gtk::prelude::*;
use gtk::{gdk, glib};
use model::{GROUPS, LAYERS, Mat};
use pcbtex::Mask;
pub use renderer::OverlayMesh;
use renderer::{Frame, Leds, Lights, MAX_MARKED, PartDraw, Renderer};
use rigg_core::{fmt, tr, trf};
use std::cell::{Cell, RefCell};
use std::f32::consts::PI;
use std::sync::OnceLock;
use std::rc::Rc;

const DEG: f32 = PI / 180.0;
const FOV: f32 = 26.0 * DEG;
/// Zoomen går fra litt utenfor kortet til noen få millimeter i bildet.
const ZOOM: (f32, f32) = (0.6, 18.0);
/// Hvor sterkt kortets lys farger det bare kretskortet når dekselet er av.
const WASH: f32 = 0.6;
/// Lengre enn dette mellom to steg er et opphold, ikke ett tregt bilde.
const PAUSE_MS: f64 = 1000.0;

/// Hva visningen bygges av.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Subject {
    #[default]
    Card,
    /// Viftemotoren.
    Motor,
}

pub type ViewDef = (&'static str, fn() -> &'static str, f32, f32);

/// De fire vinklene: id, navn, yaw og pitch (grader).
pub const VIEWS: [ViewDef; 4] = [
    ("forfra", || tr!("Forfra"), 0.0, 4.0),
    ("skraatt", || tr!("Skrått"), -33.0, 18.0),
    ("ovenfra", || tr!("Ovenfra"), -8.0, 62.0),
    ("bakfra", || tr!("Bakfra"), 155.0, 14.0),
];
pub const STEPS: [fn() -> &'static str; 4] = [
    || tr!("Hel"),
    || tr!("Uten deksel"),
    || tr!("Uten kjøler"),
    || tr!("Bare kretskort"),
];
pub const STEP_TEXT: [fn() -> &'static str; 4] = [
    || tr!("Alle deler er på: deksel med vifter og lys, kjøler, kretskort, brakett og bakplate."),
    || tr!("Dekselet og viftene er tatt av, så kjøleribben og varmerørene synes."),
    || tr!("Kjøleren er også tatt av. Kretskortet synes med brakett og bakplate."),
    || tr!("Bare kretskortet: GPU-brikken, åtte minnebrikker, strømfaser, kontakter og utganger."),
];

/// Steget der et lag tas av. I viftemotoren går rotoren først og magnetringen
/// så; resten blir stående.
fn layer_step(i: usize, motor: bool) -> usize {
    match LAYERS[i].id {
        "deksel" if motor => 1,
        "vifter" if motor => 2,
        _ if motor => 99,
        _ => LAYERS[i].step,
    }
}

fn clamp(v: f32, a: f32, b: f32) -> f32 {
    v.clamp(a, b)
}
fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
fn ease_in_out(t: f32) -> f32 {
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}
fn smooth_to(cur: f32, target: f32, dt: f32, tau: f32) -> f32 {
    cur + (target - cur) * (1.0 - (-dt / tau).exp())
}
/// Vinkel til −180…180.
pub fn wrap(a: f32) -> f32 {
    (a + 180.0).rem_euclid(360.0) - 180.0
}
fn srgb_lin(v: f32) -> f32 {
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

#[derive(Clone, Copy, Default)]
struct LayerState {
    out: f32,
    goal: f32,
    delay: f32,
}

struct PartMeta {
    group: usize,
    layer: usize,
    mat: Mat,
    rotor: i32,
    lod: Option<&'static str>,
    cast: bool,
    /// Skiven et viftehjul går i, i hjulets egne koordinater.
    disc: Option<[f32; 3]>,
}

/// Det visningen husker mellom økter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Saved {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub step: usize,
    pub explode: f32,
}

impl Default for Saved {
    fn default() -> Self {
        Saved { yaw: VIEWS[1].2, pitch: VIEWS[1].3, zoom: 1.0, step: 0, explode: 0.0 }
    }
}

/// Kameraet, lagene, viftene og lysene (uten GL).
struct View {
    cam: Cam,
    goal: Cam,
    vel: f32,
    step: usize,
    explode: f32,
    explode_goal: f32,
    fans: [fans::Fan; 2],
    spin: fans::Spin,
    led_lin: [f32; 168],
    layer_k: f32,
    dim_zone: usize,
    ambient_on: bool,
    ambient: ([f32; 3], f32),
    hover: Option<usize>,
    hover_comp: Option<usize>,
    focus: Option<usize>,
    /// Valgt komponent, og de som er med i en bane eller et nett.
    selected: Option<usize>,
    marked: Vec<usize>,
    dim: f32,
    /// Lengden av banen som er tegnet til nå, og hele lengden (mm).
    reveal: (f32, f32),
    mask: Mask,
    wash: bool,
    spread: f32,
    motor: bool,
    /// Brukeren (eller et valg) har flyttet blikket: `fit` lar midtpunktet stå.
    held: bool,
    layers: [LayerState; 7],
    layer_bounds: [(Vec3, Vec3); 7],
    parts: Vec<PartMeta>,
    led_pos: Vec<[f32; 3]>,
    bar_a: [f32; 3],
    bar_b: [f32; 3],
    fan_light: [[f32; 3]; 2],
    fan_centers: [[f32; 2]; 2],
    center: Vec3,
    dirty: bool,
    shadow_dirty: bool,
    fit_soon: bool,
    fins_near: bool,
    last_now: f64,
    last_draw: f64,
    drag: bool,
    aspect: f32,
    accent: [f32; 3],
    bg: [f32; 3],
    motion: Level,
    // Vern mot treg grafikk (som demoen): stillbilde for løpende animasjoner.
    slow: bool,
    slow_ema: f64,
    slow_n: u32,
    /// Forrige tikk tegnet et bilde, og hva et bilde koster (ms, glidende snitt).
    drew: bool,
    cost: f64,
    adapt_after: f64,
}

impl View {
    fn new(card: &model::Card) -> View {
        let mut layer_bounds = [(Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)); 7];
        let mut parts = Vec::new();
        for p in &card.parts {
            let layer = model::layer_index(p.layer);
            let mut min = Vec3::from(p.data.min);
            let mut max = Vec3::from(p.data.max);
            if p.rotor >= 0 {
                let c = card.fan_centers[p.rotor as usize];
                min += Vec3::new(c[0], c[1], 0.0);
                max += Vec3::new(c[0], c[1], 0.0);
            }
            let lb = &mut layer_bounds[layer];
            lb.0 = lb.0.min(min);
            lb.1 = lb.1.max(max);
            let disc = (p.rotor >= 0).then(|| [p.data.pos.chunks_exact(3).map(|v| v[0].hypot(v[1])).fold(0.0, f32::max), p.data.min[2], p.data.max[2]]);
            parts.push(PartMeta { group: model::group_index(p.group), layer, mat: p.mat, rotor: p.rotor, lod: p.lod, cast: p.cast, disc });
        }
        let cam = Cam { yaw: VIEWS[1].2, pitch: VIEWS[1].3, zoom: 1.0, dist: 700.0, target: Vec3::ZERO };
        View {
            cam,
            goal: cam,
            vel: 0.0,
            step: 0,
            explode: 0.0,
            explode_goal: 0.0,
            fans: [fans::Fan::Unknown; 2],
            spin: fans::Spin::default(),
            led_lin: [0.0; 168],
            layer_k: 1.0,
            dim_zone: 0,
            ambient_on: false,
            ambient: ([0.0; 3], 0.0),
            hover: None,
            hover_comp: None,
            focus: None,
            selected: None,
            marked: Vec::new(),
            dim: 0.0,
            reveal: (0.0, 0.0),
            mask: Mask::Black,
            wash: true,
            spread: card.spread,
            motor: card.motor,
            held: false,
            layers: [LayerState::default(); 7],
            layer_bounds,
            parts,
            led_pos: card.led_pos.clone(),
            bar_a: card.bar_a,
            bar_b: card.bar_b,
            fan_light: card.fan_light,
            fan_centers: card.fan_centers,
            center: Vec3::from(card.center),
            dirty: true,
            shadow_dirty: true,
            fit_soon: true,
            fins_near: false,
            last_now: 0.0,
            last_draw: 0.0,
            drag: false,
            aspect: 1.6,
            accent: [0.09, 0.33, 0.93],
            bg: [0x16 as f32 / 255.0, 0x18 as f32 / 255.0, 0x1b as f32 / 255.0],
            motion: Level::Full,
            slow: false,
            slow_ema: 0.0,
            slow_n: 0,
            drew: false,
            cost: 0.0,
            adapt_after: f64::INFINITY,
        }
    }

    fn eff_motion(&self) -> Level {
        if self.motion == Level::Full && self.slow { Level::Reduced } else { self.motion }
    }

    fn set_step(&mut self, n: usize) {
        let n = n.min(3);
        if n == self.step {
            return;
        }
        let up = n > self.step;
        self.step = n;
        self.shadow_dirty = true;
        self.hover = None;
        self.hover_comp = None;
        let m = self.motion;
        let motor = self.motor;
        let step = |i: usize| layer_step(i, motor);
        let changing: Vec<usize> = (0..7).filter(|i| (self.layers[*i].goal == 1.0) != (n >= step(*i))).collect();
        let mut order: Vec<usize> = changing.iter().map(|i| step(*i)).collect();
        order.sort();
        order.dedup();
        if !up {
            order.reverse();
        }
        for i in changing {
            let s = &mut self.layers[i];
            s.goal = if n >= step(i) { 1.0 } else { 0.0 };
            s.delay = if m == Level::Full { order.iter().position(|x| *x == step(i)).unwrap_or(0) as f32 * 0.14 } else { 0.0 };
            if m == Level::Off {
                s.out = s.goal;
            }
        }
        self.fit_soon = true;
        self.dirty = true;
    }

    fn set_explode(&mut self, e: f32, follow: bool) {
        self.explode_goal = clamp(e, 0.0, 1.0);
        if follow || self.motion != Level::Full {
            self.explode = self.explode_goal;
        }
        self.shadow_dirty = true;
        self.fit_soon = true;
        self.dirty = true;
    }

    fn jump_if_still(&mut self) {
        if self.motion != Level::Full {
            self.cam = self.goal;
            self.shadow_dirty = true;
        }
    }

    fn set_view(&mut self, name: &str) {
        let Some(v) = VIEWS.iter().find(|v| v.0 == name) else { return };
        self.goal.yaw = self.cam.yaw + wrap(v.2 - self.cam.yaw);
        self.goal.pitch = v.3;
        self.goal.zoom = 1.0;
        self.held = false;
        self.vel = 0.0;
        self.fit(false, Some((self.goal.yaw, v.3)));
        self.jump_if_still();
        self.dirty = true;
    }

    fn rotate_by(&mut self, dy: f32, dp: f32) {
        self.goal.yaw += dy;
        self.goal.pitch = clamp(self.goal.pitch + dp, -60.0, 85.0);
        self.vel = 0.0;
        self.jump_if_still();
        self.dirty = true;
    }

    fn zoom_by(&mut self, f: f32) {
        self.zoom_at(f, [0.0, 0.0]);
    }

    /// Zoomer slik at punktet under pekeren blir stående. `at` går fra −1 til
    /// 1 over visningen, med y opp.
    fn zoom_at(&mut self, f: f32, at: [f32; 2]) {
        let before = self.goal.dist / self.goal.zoom;
        self.goal.zoom = clamp(self.goal.zoom * f, ZOOM.0, ZOOM.1);
        if self.goal.zoom <= 1.0 && f < 1.0 {
            self.held = false;
            self.fit(false, None);
        } else {
            let (right, up, _) = axes(self.goal.yaw, self.goal.pitch);
            let ty = (FOV / 2.0).tan();
            let shift = before - self.goal.dist / self.goal.zoom;
            self.look_at(self.goal.target + (right * at[0] * ty * self.aspect + up * at[1] * ty) * shift);
        }
        self.jump_if_still();
        self.dirty = true;
    }

    /// Flytter blikket, innenfor modellen.
    fn look_at(&mut self, target: Vec3) {
        let (min, max) = self.visible_bounds(true);
        self.goal.target = target.clamp(min, max);
        self.held = true;
        self.dirty = true;
    }

    /// Flytter bildet `dx`, `dy` piksler av en visning som er `h` piksler høy.
    fn pan(&mut self, dx: f32, dy: f32, h: f32) {
        let mm = 2.0 * self.goal.dist / self.goal.zoom * (FOV / 2.0).tan() / h.max(1.0);
        let (right, up, _) = axes(self.goal.yaw, self.goal.pitch);
        self.look_at(self.goal.target + (up * dy - right * dx) * mm);
        self.cam.target = self.goal.target;
    }

    /// Flyr til en boks i lagets koordinater og viser den fra riktig side.
    fn fly_to(&mut self, min: Vec3, max: Vec3, layer: usize, back: bool) {
        let l = &LAYERS[layer];
        let off = Vec3::from(l.dir) * l.spread.abs() * self.spread * self.explode_goal;
        let behind = wrap(self.goal.yaw).abs() > 90.0;
        if behind != back && !self.motor {
            self.goal.yaw = self.cam.yaw + wrap(if back { 162.0 } else { -14.0 } - self.cam.yaw);
        }
        if !self.motor {
            self.goal.pitch = clamp(self.goal.pitch, 12.0, 46.0);
        }
        self.vel = 0.0;
        let radius = ((max - min).length() * 1.15).max(6.5);
        self.goal.zoom = clamp(self.goal.dist * (FOV / 2.0).tan() / radius, 1.0, 12.0);
        self.look_at((min + max) / 2.0 + off - self.center);
        self.jump_if_still();
    }

    /// Komponenten er en del av laget (og modellen) som vises.
    fn comp_layer(&self, c: &Comp) -> Option<usize> {
        if c.motor != self.motor {
            return None;
        }
        let group = model::group_index(parts::group(c));
        self.parts.iter().find(|p| p.group == group).map(|p| p.layer)
    }

    fn layer_offset(&self, i: usize) -> Vec3 {
        let l = &LAYERS[i];
        let out = self.layers[i].out;
        let spread = l.spread.abs() * self.spread * self.explode;
        let lift = if self.motion == Level::Full { ease_in_out(clamp(out, 0.0, 1.0)) } else { 0.0 };
        let lift = lift * if self.motor { 0.35 } else { 1.0 };
        let d = spread + lift * 150.0;
        Vec3::new(l.dir[0] * d, l.dir[1] * d + lift * 40.0, l.dir[2] * d)
    }

    fn layer_alpha(&self, i: usize) -> f32 {
        let out = self.layers[i].out;
        if self.motion == Level::Full { 1.0 - smoothstep(0.3, 0.95, out) } else { 1.0 - out }
    }

    /// Rammen rundt lagene som er på, relativt til kortets sentrum.
    fn visible_bounds(&self, goal: bool) -> (Vec3, Vec3) {
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for (i, l) in LAYERS.iter().enumerate() {
            let s = &self.layers[i];
            if (if goal { s.goal } else { s.out }) >= 0.5 {
                continue;
            }
            let (bmin, bmax) = self.layer_bounds[i];
            if !bmin.is_finite() {
                continue;
            }
            let spread = l.spread.abs() * self.spread * if goal { self.explode_goal } else { self.explode };
            let off = Vec3::from(l.dir) * spread;
            min = min.min(bmin + off - self.center);
            max = max.max(bmax + off - self.center);
        }
        if !min.is_finite() {
            return (Vec3::splat(-10.0), Vec3::splat(10.0));
        }
        (min, max)
    }

    /// Avstand og sentrum som får de synlige lagene til å fylle visningen.
    fn fit(&mut self, jump: bool, at: Option<(f32, f32)>) {
        let (min, max) = self.visible_bounds(true);
        let target = (min + max) / 2.0;
        let (yaw, pitch) = at.unwrap_or((self.goal.yaw, self.goal.pitch));
        let ty = (FOV / 2.0).tan();
        let tx = ty * self.aspect;
        let (right, up, fwd) = axes(yaw, pitch);
        let margin = 0.92;
        let mut dist = 0.0f32;
        for i in 0..8 {
            let p = Vec3::new(if i & 1 != 0 { max.x } else { min.x }, if i & 2 != 0 { max.y } else { min.y }, if i & 4 != 0 { max.z } else { min.z });
            let d = p - target;
            let x = d.dot(right);
            let y = d.dot(up);
            let z = d.dot(fwd);
            dist = dist.max(x.abs() / (tx * margin) + z).max(y.abs() / (ty * margin) + z);
        }
        let old = self.goal.dist;
        self.goal.dist = dist;
        if self.held {
            // Behold utsnittet: avstanden til det brukeren ser på er den samme.
            self.goal.zoom = clamp(self.goal.zoom * dist / old.max(1.0), ZOOM.0, ZOOM.1);
            if jump || self.motion != Level::Full {
                self.cam = self.goal;
            } else {
                self.cam.zoom *= dist / self.cam.dist.max(1.0);
                self.cam.dist = dist;
            }
            return;
        }
        self.goal.target = target;
        if jump || self.motion != Level::Full {
            self.cam.dist = dist;
            self.cam.target = target;
        }
    }

    /// Ett steg i løkka. Gir (mer å gjøre, tegn nå).
    fn advance(&mut self, now: f64) -> (bool, bool) {
        let interval = if self.last_now > 0.0 { (now - self.last_now) * 1000.0 } else { 16.0 };
        let dt = if self.last_now > 0.0 { (interval / 1000.0).min(0.1) as f32 } else { 1.0 / 60.0 };
        let dt_real = if self.last_now > 0.0 { (interval / 1000.0).min(0.5) as f32 } else { 1.0 / 60.0 };
        self.last_now = now;
        let m = self.eff_motion();
        let mut busy = false;
        // Lag
        let mut layers_moving = false;
        for s in self.layers.iter_mut() {
            if s.out == s.goal {
                continue;
            }
            if s.delay > 0.0 {
                s.delay -= dt_real;
                layers_moving = true;
                continue;
            }
            let dur = match m {
                Level::Full => 0.62,
                Level::Reduced => 0.12,
                Level::Off => 0.0,
            };
            s.out = if dur > 0.0 {
                if s.goal > s.out { (s.out + dt_real / dur).min(s.goal) } else { (s.out - dt_real / dur).max(s.goal) }
            } else {
                s.goal
            };
            layers_moving = true;
        }
        if (self.explode - self.explode_goal).abs() > 1e-4 {
            self.explode = if m == Level::Full { smooth_to(self.explode, self.explode_goal, dt_real, 0.12) } else { self.explode_goal };
            layers_moving = true;
        } else {
            self.explode = self.explode_goal;
        }
        if self.fit_soon {
            self.fit_soon = false;
            self.fit(false, None);
        }
        if self.reveal.0 < self.reveal.1 {
            self.reveal.0 = if m == Level::Full { (self.reveal.0 + dt_real * self.reveal.1 / 1.5).min(self.reveal.1) } else { self.reveal.1 };
            self.dirty = true;
            busy = true;
        }
        if layers_moving {
            busy = true;
            self.shadow_dirty = true;
        }
        // Kamera: treghet etter dra, og glidning mot målet.
        if self.vel != 0.0 && m == Level::Full && !self.drag {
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
        let cam_moving = (c.yaw - g.yaw).abs() > 0.01 || (c.pitch - g.pitch).abs() > 0.01 || (c.zoom - g.zoom).abs() > 1e-4 || (c.dist - g.dist).abs() > 0.05 || (c.target - g.target).abs().max_element() > 0.02;
        if cam_moving {
            if m == Level::Full && !self.drag {
                let before = self.cam.yaw;
                self.cam.yaw = smooth_to(c.yaw, g.yaw, dt_real, 0.11);
                self.cam.pitch = smooth_to(c.pitch, g.pitch, dt_real, 0.11);
                self.cam.zoom = smooth_to(c.zoom, g.zoom, dt_real, 0.09);
                self.cam.dist = smooth_to(c.dist, g.dist, dt_real, 0.16);
                // Samme tempo som zoomen når blikket er flyttet, så punktet under pekeren står.
                let tau = if self.held { 0.09 } else { 0.16 };
                self.cam.target = c.target + (g.target - c.target) * (1.0 - (-dt_real / tau).exp());
                if (self.cam.yaw - before).abs() > 1e-3 {
                    self.shadow_dirty = true;
                }
            } else {
                if c.yaw != g.yaw {
                    self.shadow_dirty = true;
                }
                self.cam = g;
            }
            busy = true;
        }
        // Vifter: farten glir, og de står stille ved redusert eller ingen bevegelse.
        // Uten synlige hjul (dekselet er av) er det ingenting å tegne.
        let shown = self.layers[if self.motor { 0 } else { 1 }].out < 1.0;
        let other = busy || self.dirty;
        let turning = self.spin.advance(dt_real, m == Level::Full && shown);
        busy |= turning;
        // Tiden fra et tegnet bilde til neste tikk er det bildet kostet.
        let drew = std::mem::take(&mut self.drew);
        if drew && interval < PAUSE_MS {
            self.cost = if self.cost > 0.0 { self.cost + (interval - self.cost) * 0.25 } else { interval };
        }
        // Tegn: alltid ved endring fra input, ellers høyst ~60 bilder i sekundet.
        // 14 ms: tåler at frame clock på 60 Hz går litt ujevnt, og gir 60 bilder/s også på 240 Hz (hvert 4. tikk).
        // Når bare viftene går, holder 30 bilder/s og alltid litt pust mellom bildene.
        let every = if other { 14.0 } else { fan_interval(self.cost, self.spin.fastest()) };
        let due = (now - self.last_draw) * 1000.0 >= every;
        let draw = self.dirty || (busy && due);
        if draw {
            self.last_draw = now;
            self.drew = true;
        }
        if other {
            self.watch_speed(now, interval, busy && !self.drag && !layers_moving && !cam_moving, 50.0);
        } else if drew {
            // Travel maskin gir færre viftebilder. Først når ett bilde tar så lang tid
            // at resten av vinduet hakker, er 2D riktigere.
            self.watch_speed(now, interval, true, 120.0);
        }
        if !(busy || self.dirty) {
            self.last_now = 0.0;
        }
        (busy, draw)
    }

    fn watch_speed(&mut self, now: f64, interval: f64, steady: bool, limit: f64) {
        // Et opphold (hvilemodus, skjult vindu) sier ingenting om grafikken.
        let steady = steady && interval < PAUSE_MS;
        if self.slow || !steady || now < self.adapt_after {
            self.slow_n = 0;
            self.slow_ema = 0.0;
            return;
        }
        self.slow_ema = if self.slow_ema > 0.0 { self.slow_ema + (interval - self.slow_ema) * 0.25 } else { interval };
        // Tolv bilder på rad med snitt over grensen (50 ms): ett enkelt hikk (en stor
        // jobb på hovedtråden) skal ikke sende kortet til 2D. Med cairo går
        // løkka med ca. 33 ms (30 bilder/s), så marginen er mindre (runde 3C).
        if self.slow_ema >= limit {
            self.slow_n += 1;
        } else {
            self.slow_n = 0;
        }
        if self.slow_n < 12 {
            return;
        }
        self.slow = true;
    }

    fn frame_data(&mut self, w: i32, h: i32) -> Frame {
        self.aspect = w as f32 / h.max(1) as f32;
        let c = self.cam;
        let yaw = c.yaw * DEG;
        let dist = c.dist / c.zoom;
        let t = c.target;
        let eye = t + axes(c.yaw, c.pitch).2 * dist;
        let view = Mat4::look_at_rh(eye, t, Vec3::Y);
        let r = 190.0;
        let proj = Mat4::perspective_rh_gl(FOV, self.aspect, (dist - r * 1.6).max(4.0), dist + r * 2.4);
        let view_proj = proj * view;
        let rot = |v: Vec3| -> [f32; 3] {
            let v = v.normalize();
            let (s, cs) = yaw.sin_cos();
            [v.x * cs + v.z * s, v.y, -v.x * s + v.z * cs]
        };
        let lights = Lights {
            key: rot(Vec3::new(-0.45, 0.78, 0.68)),
            key_col: [1.75, 1.73, 1.68],
            fill: rot(Vec3::new(0.8, 0.22, 0.55)),
            fill_col: [0.45, 0.50, 0.58],
            rim: rot(Vec3::new(0.2, 0.55, -0.85)),
            rim_col: [0.95, 1.05, 1.2],
            sky: [0.1, 0.105, 0.12],
            ground: [0.028, 0.029, 0.033],
            exposure: 1.0,
            env: 2.0,
        };
        let offsets: Vec<Vec3> = (0..7).map(|i| self.layer_offset(i)).collect();
        let alphas: Vec<f32> = (0..7).map(|i| self.layer_alpha(i)).collect();
        // En komponent lyses opp for seg selv. Bare deler uten egne bokser lyses opp som gruppe.
        let whole = |i: usize| matches!(parts::all()[i].kind, Kind::Rotor | Kind::Magnet | Kind::Bearing);
        let hl = match self.hover_comp {
            Some(i) if !whole(i) => None,
            _ => self.hover.or(self.focus),
        }
        .or(self.selected.filter(|i| whole(*i)).map(|i| model::group_index(parts::group(&parts::all()[i]))));
        let mut marked: Vec<usize> = self.hover_comp.into_iter().chain(self.selected).chain(self.marked.iter().copied()).filter(|i| !whole(*i)).collect();
        marked.dedup();
        let fits = marked.len() <= MAX_MARKED;
        marked.truncate(MAX_MARKED);
        let marked_layers: Vec<usize> = marked.iter().filter_map(|i| self.comp_layer(&parts::all()[*i])).collect();
        let boxes = marked.iter().map(|i| parts::all()[*i].bounds()).map(|(a, b)| [a, b]).collect();
        let dim = if fits { self.dim } else { 0.0 };
        let substrate = model::group_index("pcb");
        let stator = model::group_index("m-stator");
        // Nivådetaljer for lamellene: detaljert først når de ikke gir moaré (≈ 9 px per periode).
        let px_per_mm = h as f32 / (2.0 * dist * (FOV / 2.0).tan());
        let pitch_px = layout::FINS.pitch as f32 * px_per_mm;
        let near = if self.fins_near { pitch_px > 8.5 } else { pitch_px > 9.5 };
        if near != self.fins_near {
            self.fins_near = near;
            self.shadow_dirty = true;
        }
        let mut parts = Vec::with_capacity(self.parts.len());
        for (i, p) in self.parts.iter().enumerate() {
            let off = offsets[p.layer];
            let base = Mat4::from_translation(off - self.center);
            let (still, model) = if p.rotor >= 0 {
                let fc = self.fan_centers[p.rotor as usize];
                let still = base * Mat4::from_translation(Vec3::new(fc[0], fc[1], 0.0));
                (still, still * Mat4::from_rotation_z(-self.spin.angle[p.rotor as usize]))
            } else {
                (base, base)
            };
            let alpha = alphas[p.layer];
            let lb = self.layer_bounds[p.layer];
            let cz = (lb.0 + lb.1) / 2.0 + off - self.center;
            parts.push(PartDraw {
                mesh: i,
                mat: p.mat,
                model,
                nmat: Mat3::from_mat4(model).inverse().transpose(),
                still,
                disc: p.disc,
                alpha,
                visible: alpha > 0.004 && p.lod.is_none_or(|l| (l == "near") == near),
                highlight: if hl != Some(p.group) { 0.0 } else if p.group == substrate { 0.26 } else { 1.0 },
                depth: cz.distance(eye),
                pick_id: p.group as u32 + 1,
                cast: p.cast,
                // Statoren er ingen egen komponent. Boksen rundt en skrå vikling når bort i den.
                selectable: p.group != stator && (dim > 0.0 || marked_layers.contains(&p.layer)),
            });
        }
        // LED-ene: farge (lineær), sonedemping, pust og lagets synlighet.
        let d_a = if self.motor { 0.0 } else { alphas[0] };
        // Uten dekselet lyser de samme fargene ned på kretskortet fra lav høyde,
        // så loddemasken og komponentene kan ses i kortets lys.
        let bare = if self.wash && !self.motor { (1.0 - alphas[0]) * WASH } else { 0.0 };
        let gain = d_a.max(bare);
        let d_off = if bare > d_a { Vec3::new(0.0, 0.0, -22.0) } else { offsets[0] };
        let zone_gain = [0, 1, 2].map(|z| (if self.dim_zone == 0 || self.dim_zone == z + 1 { 1.0 } else { 0.3 }) * self.layer_k);
        let to_world = |p: [f32; 3]| -> [f32; 3] { (Vec3::from(p) + d_off - self.center).to_array() };
        let avg = |a: usize, b: usize, gain: f32| -> [f32; 3] {
            let mut s = [0.0f32; 3];
            for i in a..b {
                for (k, sk) in s.iter_mut().enumerate() {
                    *sk += self.led_lin[i * 3 + k];
                }
            }
            s.map(|v| v / (b - a) as f32 * gain)
        };
        let leds = Leds {
            colors: self.led_lin,
            zone_gain,
            bar_a: to_world(self.bar_a),
            bar_b: to_world(self.bar_b),
            bar_col: avg(0, 20, zone_gain[0] * gain * 3.2),
            f1_pos: to_world(self.fan_light[0]),
            f1_col: avg(20, 38, zone_gain[1] * gain * 1.8),
            f2_pos: to_world(self.fan_light[1]),
            f2_col: avg(38, 56, zone_gain[2] * gain * 1.8),
        };
        let mut glow = [0.0f32; 56 * 6];
        for i in 0..56 {
            let w3 = to_world(self.led_pos[i]);
            let gz = zone_gain[rigg_led_zone(i)] * d_a;
            glow[i * 6..i * 6 + 3].copy_from_slice(&w3);
            for k in 0..3 {
                glow[i * 6 + 3 + k] = self.led_lin[i * 3 + k] * gz;
            }
        }
        // Scenens kule (skyggekartet) og gulvet under kortet.
        let (vmin, vmax) = self.visible_bounds(false);
        let sc = (vmin + vmax) / 2.0;
        let sr = ((vmax - vmin).length() / 2.0).max(if self.motor { 30.0 } else { 60.0 }) * 1.02;
        let floor_y = -self.center.y - 26.0;
        let floor_alpha = if self.motor { 0.0 } else { smoothstep(4.0, 70.0, eye.y - floor_y) };
        let cp = view_proj * Vec4::new(t.x, t.y, t.z, 1.0);
        let cpw = if cp.w != 0.0 { cp.w } else { 1.0 };
        let ambient = if self.ambient_on && self.ambient.1 > 0.0 { Some(([cp.x / cpw * 0.5 + 0.5, cp.y / cpw * 0.5 + 0.5], self.ambient.0, self.ambient.1 * 0.42)) } else { None };
        Frame {
            parts,
            view,
            proj,
            view_proj,
            cam_pos: eye.to_array(),
            lights,
            leds,
            accent: self.accent,
            glow,
            glow_count: if d_a > 0.01 { 56 } else { 0 },
            floor_center: [sc.x, floor_y, sc.z],
            floor_alpha,
            ambient,
            bg: self.bg,
            scene_center: sc.to_array(),
            scene_radius: sr,
            shadow_dirty: self.shadow_dirty,
            pcb: {
                let p = self.mask.palette();
                let mut out = [0.0; 15];
                for (c, v) in [p.mask, p.pour, p.trace, p.metal, p.silk].into_iter().zip(out.chunks_exact_mut(3)) {
                    v.copy_from_slice(&[16, 8, 0].map(|k| srgb_lin(((c >> k) & 255) as f32 / 255.0)));
                }
                out
            },
            marked: boxes,
            dim,
            overlay_model: Mat4::from_translation(-self.center + offsets[model::layer_index("kretskort")]),
            overlay_reveal: self.reveal.0,
        }
    }

    /// Komponenten i gruppen (eller tett ved pekeren på kretskortet) som
    /// strålen gjennom `ndc` treffer først.
    fn pick_comp(&self, f: &Frame, group: usize, ndc: [f32; 2], height: f32) -> Option<usize> {
        let inv = f.view_proj.inverse();
        let (a, b) = (inv.project_point3(Vec3::new(ndc[0], ndc[1], -1.0)), inv.project_point3(Vec3::new(ndc[0], ndc[1], 0.9)));
        let dir = (b - a).normalize_or_zero();
        let eye = Vec3::from(f.cam_pos);
        let hit = |i: usize, grow: f32| {
            let c = &parts::all()[i];
            let layer = self.comp_layer(c)?;
            let from = eye - self.layer_offset(layer) + self.center;
            let (min, max) = c.bounds();
            ray_box(from, dir, Vec3::from(min) - grow, Vec3::from(max) + grow).map(|d| {
                // Ved likt treff vinner den nærmeste midten.
                let mid = (Vec3::from(min) + Vec3::from(max)) / 2.0 - from;
                (d, mid.reject_from(dir).length(), i)
            })
        };
        let nearest = |list: &[usize], grow: f32, by_center: bool| {
            list.iter().filter_map(|i| hit(*i, grow)).min_by(|a, b| if by_center { a.1.total_cmp(&b.1) } else { a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)) }).map(|h| h.2)
        };
        let pcb = model::group_index("pcb");
        if group != pcb && group != model::group_index("smd") {
            return nearest(comps_in(group), 0.12, false).or_else(|| nearest(comps_in(group), 1.2, true));
        }
        // Små deler: noen piksler slingringsmonn rundt pekeren.
        let mm = 2.0 * self.cam.dist / self.cam.zoom * (FOV / 2.0).tan() / height.max(1.0);
        let grow = (mm * 5.0).min(0.9);
        if mm > 0.55 {
            return None;
        }
        let small = if dir.z > 0.0 { "backcaps" } else { "smd" };
        nearest(comps_in(model::group_index(small)), grow, true).or_else(|| nearest(comps_in(pcb), 0.4, true))
    }

    fn describe(&self) -> String {
        if self.motor {
            return tr!("Viftemotor i 3D: rotor, magnetring, stator med viklinger og driverkort.").into();
        }
        let y = wrap(self.goal.yaw);
        let p = self.goal.pitch;
        let side = if y < 0.0 { tr!("fra venstre") } else { tr!("fra høyre") };
        let ay = y.abs();
        let angle = if p > 50.0 {
            tr!("ovenfra, med lyslisten mot deg").to_string()
        } else if p < -25.0 {
            tr!("nedenfra").to_string()
        } else if ay < 12.0 {
            tr!("rett forfra").to_string()
        } else if ay < 70.0 {
            trf!("skrått forfra {side}", side = side)
        } else if ay < 110.0 {
            if y < 0.0 {
                tr!("fra siden med braketten og utgangene").to_string()
            } else {
                tr!("fra enden").to_string()
            }
        } else if ay < 168.0 {
            trf!("skrått bakfra {side}", side = side)
        } else {
            tr!("rett bakfra, mot bakplaten").to_string()
        };
        let ex = if self.step < 3 && self.explode_goal > 0.05 {
            format!(" {}", trf!("Lagene er skilt fra hverandre ({prosent}).", prosent = fmt::pct(Some(f64::from(self.explode_goal) * 100.0), 0)))
        } else {
            String::new()
        };
        let fans = if self.layers[1].goal >= 0.5 {
            String::new()
        } else {
            format!(" {}", fans::summary(self.fans))
        };
        format!("{}{ex}{fans}", trf!("Skjermkort i 3D, sett {vinkel}. {lag}", vinkel = angle, lag = STEP_TEXT[self.step]()))
    }

    fn visible_groups(&self) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        for (li, _) in LAYERS.iter().enumerate() {
            if self.layers[li].goal >= 0.5 {
                continue;
            }
            for p in self.parts.iter().filter(|p| p.layer == li) {
                if !out.contains(&p.group) {
                    out.push(p.group);
                }
            }
        }
        out
    }

    fn current_view(&self) -> Option<&'static str> {
        VIEWS.iter().find(|v| wrap(self.goal.yaw - v.2).abs() < 0.5 && (self.goal.pitch - v.3).abs() < 0.5).map(|v| v.0)
    }
}

/// Kameraets høyre, opp og retningen fra målet mot kameraet (grader inn).
fn axes(yaw: f32, pitch: f32) -> (Vec3, Vec3, Vec3) {
    let ((sy, cy), (sp, cp)) = ((yaw * DEG).sin_cos(), (pitch * DEG).sin_cos());
    (Vec3::new(cy, 0.0, -sy), Vec3::new(-sp * sy, cp, -sp * cy), Vec3::new(cp * sy, sp, cp * cy))
}

/// Komponentene i hver gruppe, for peking.
fn comps_in(group: usize) -> &'static [usize] {
    static BY_GROUP: OnceLock<Vec<Vec<usize>>> = OnceLock::new();
    &BY_GROUP.get_or_init(|| {
        let mut v = vec![Vec::new(); GROUPS.len()];
        for (i, c) in parts::all().iter().enumerate() {
            v[model::group_index(parts::group(c))].push(i);
        }
        v
    })[group]
}

/// Avstanden langs strålen til boksen, hvis den treffer.
fn ray_box(from: Vec3, dir: Vec3, min: Vec3, max: Vec3) -> Option<f32> {
    let inv = dir.recip();
    let (a, b) = ((min - from) * inv, (max - from) * inv);
    let near = a.min(b).max_element();
    let far = a.max(b).min_element();
    (near <= far && far > 0.0).then_some(near.max(0.0))
}

fn rigg_led_zone(i: usize) -> usize {
    crate::rgb::led_zone(i)
}

// ================================================================ GLArea

/// En del under pekeren: gruppe, navn, beskrivelse, sone.
#[derive(Clone, Debug)]
pub struct PartInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    pub zone: Option<&'static str>,
    /// Enkeltkomponenten under pekeren (indeks i `board::parts::all`).
    pub comp: Option<usize>,
}

impl PartInfo {
    pub fn title(&self) -> String {
        if let Some(i) = self.comp {
            let c = &parts::all()[i];
            return format!("{} · {}", c.id, crate::board::text::name(c));
        }
        let reference = match self.id {
            "gpu" => "U1",
            "memory" => "M1–M8",
            "chokes" => "L1–L10",
            "caps" => "C1–C15",
            "stages" => "Q1–Q10",
            "power" => "J2 / J3",
            "headers" => "J5 / J6",
            _ => return self.name.to_owned(),
        };
        format!("{} · {reference}", self.name)
    }
}

pub fn group_info(i: usize) -> PartInfo {
    let g = GROUPS[i.min(GROUPS.len() - 1)];
    PartInfo { id: g.0, name: (g.1)(), desc: (g.2)(), zone: g.3, comp: None }
}

type Built = (model::Card, Vec<textures::Image>);

/// Hvor lang tid ting tok (til målingene i maalinger.md).
#[derive(Clone, Copy, Debug, Default)]
pub struct Timing {
    pub build_ms: f64,
    pub upload_ms: f64,
    pub first_frame_ms: f64,
    pub frames: u64,
    pub draw_ms_sum: f64,
    pub draw_ms_max: f64,
}

/// Millisekunder mellom bildene når bare viftene dreier. Aldri så lenge at
/// et hjul går mer enn 0,4 bladdeling per bilde, for da kan det se ut til å gå baklengs.
fn fan_interval(cost_ms: f64, rate: f32) -> f64 {
    let strobe = 400.0 / (f64::from(rate) * layout::FAN.blades as f64).max(0.1);
    (cost_ms * 1.4).min(strobe).max(30.0)
}

pub struct CardView {
    pub area: gtk::GLArea,
    /// Det siden setter inn: flaten, eller stillbildet mens den er sluppet.
    pub dock: Dock,
    subject: Subject,
    /// Merkingen. Den lastes opp i neste bilde når den er ny for grafikkortet.
    overlay: RefCell<Vec<OverlayMesh>>,
    overlay_dirty: Cell<bool>,
    view: RefCell<Option<View>>,
    gpu: RefCell<Option<Renderer>>,
    /// Ferdig bygd, venter på opplasting. Slippes når grafikkortet har det.
    built: RefCell<Option<Built>>,
    building: Cell<bool>,
    /// Siden har fått satt opp visningen (`on_ready`).
    seen: Cell<bool>,
    last: RefCell<Option<Frame>>,
    tiles: RefCell<Tiles>,
    size: Cell<(i32, i32)>,
    failed: Cell<bool>,
    running: Cell<bool>,
    started: std::time::Instant,
    pub timing: Cell<Timing>,
    /// Bildet må tegnes på nytt før det vises.
    stale: Cell<bool>,
    pending_pick: Cell<Option<(f32, f32)>>,
    pointer: Cell<(f32, f32)>,
    pick_idle: Cell<bool>,
    pub on_hover: crate::widgets::Slot<dyn Fn(Option<PartInfo>, f32, f32)>,
    pub on_part: crate::widgets::Slot<dyn Fn(Option<PartInfo>)>,
    pub on_change: RefCell<Option<Box<dyn Fn()>>>,
    pub on_wake: RefCell<Option<Box<dyn Fn()>>>,
    pub on_fail: crate::widgets::Slot<dyn Fn(String)>,
    /// Lastet opp og klar. `true` den første gangen; siden kommer den etter
    /// hver hvile, og da er kameraet og lagene de samme som før.
    pub on_ready: crate::widgets::Slot<dyn Fn(bool)>,
    pending_saved: Cell<Option<Saved>>,
    drag_last: Cell<(f64, f64)>,
    drag_moved: Cell<bool>,
    drag_pan: Cell<bool>,
    drag_vel: Cell<(f32, f64)>,
}

impl CardView {
    pub fn new() -> Rc<CardView> {
        Self::make(Subject::Card, true)
    }

    pub fn with_subject(subject: Subject) -> Rc<CardView> {
        Self::make(subject, false)
    }

    fn make(subject: Subject, offload: bool) -> Rc<CardView> {
        let me: Rc<RefCell<std::rc::Weak<CardView>>> = Rc::default();
        let w = me.clone();
        let area: gtk::GLArea = Screen::new(move |snap| w.borrow().upgrade().is_some_and(|v| v.present(snap))).upcast();
        area.set_allowed_apis(gdk::GLAPI::GLES);
        area.set_required_version(3, 0);
        area.set_has_depth_buffer(false);
        area.set_has_stencil_buffer(false);
        area.set_auto_render(false);
        area.set_hexpand(true);
        area.set_vexpand(true);
        area.set_focusable(true);
        area.set_focus_on_click(true);
        area.add_css_class("rgb-view");
        area.set_accessible_role(gtk::AccessibleRole::Application);
        area.update_property(&[
            gtk::accessible::Property::Label(if subject == Subject::Card { tr!("Skjermkortet i 3D") } else { tr!("Viftemotoren i 3D") }),
            gtk::accessible::Property::RoleDescription(tr!("3D-visning")),
        ]);
        // Kretskort har tekst og knapper tett over modellen, og sendes ikke for seg.
        let dock = Dock::new(&area, offload);
        let v = Rc::new(CardView {
            area,
            dock,
            subject,
            overlay: RefCell::default(),
            overlay_dirty: Cell::new(false),
            view: RefCell::new(None),
            gpu: RefCell::new(None),
            built: RefCell::new(None),
            building: Cell::new(false),
            seen: Cell::new(false),
            last: RefCell::new(None),
            tiles: RefCell::default(),
            size: Cell::new((1, 1)),
            failed: Cell::new(false),
            running: Cell::new(false),
            started: std::time::Instant::now(),
            timing: Cell::new(Timing::default()),
            stale: Cell::new(true),
            pending_pick: Cell::new(None),
            pointer: Cell::new((0.0, 0.0)),
            pick_idle: Cell::new(false),
            on_hover: RefCell::new(None),
            on_part: RefCell::new(None),
            on_change: RefCell::new(None),
            on_wake: RefCell::new(None),
            on_fail: RefCell::new(None),
            on_ready: RefCell::new(None),
            pending_saved: Cell::new(None),
            drag_last: Cell::new((0.0, 0.0)),
            drag_moved: Cell::new(false),
            drag_pan: Cell::new(false),
            drag_vel: Cell::new((0.0, 0.0)),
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
        glib::idle_add_local_once(crate::widgets::trim_memory);
    }

    /// Bygger og laster opp på nytt etter [`CardView::park`]. Alt står som før.
    pub fn wake_up(self: &Rc<Self>) {
        if !self.dock.parked() {
            return;
        }
        self.dock.wake();
        self.start_build();
        self.wake();
    }

    /// Geometrien og teksturene lages i en egen tråd (ingenting fryser). Er
    /// visningen sluppet når de er ferdige, kastes de.
    fn start_build(self: &Rc<Self>) {
        if self.building.replace(true) {
            return;
        }
        let w = Rc::downgrade(self);
        let t0 = std::time::Instant::now();
        let subject = self.subject;
        textures::prepare_text();
        let handle = gtk::gio::spawn_blocking(move || match subject {
            Subject::Card => (model::build(), textures::all()),
            Subject::Motor => (model::build_motor(), textures::motor()),
        });
        glib::spawn_future_local(async move {
            let res = handle.await;
            let Some(v) = w.upgrade() else { return };
            v.building.set(false);
            let Ok(built) = res else {
                v.fail(trf!("3D-kortet kunne ikke startes: {feil}", feil = "bygg"));
                return;
            };
            let mut t = v.timing.get();
            t.build_ms = t0.elapsed().as_secs_f64() * 1000.0;
            crate::maal::took("bygg", t0);
            v.timing.set(t);
            if v.view.borrow().is_none() {
                let mut view = View::new(&built.0);
                if let Some(s) = v.pending_saved.take() {
                    Self::apply_saved(&mut view, s);
                }
                *v.view.borrow_mut() = Some(view);
            }
            if v.dock.parked() {
                return;
            }
            *v.built.borrow_mut() = Some(built);
            v.with(|s| s.dirty = true);
            v.repaint();
            v.change();
        });
    }

    fn apply_saved(view: &mut View, s: Saved) {
        view.goal.yaw = s.yaw;
        view.goal.pitch = clamp(s.pitch, -60.0, 85.0);
        view.goal.zoom = clamp(s.zoom, ZOOM.0, 3.2);
        view.cam = view.goal;
        view.step = s.step.min(3);
        for (i, l) in LAYERS.iter().enumerate() {
            let on = view.step >= l.step;
            view.layers[i] = LayerState { out: if on { 1.0 } else { 0.0 }, goal: if on { 1.0 } else { 0.0 }, delay: 0.0 };
        }
        view.explode = clamp(s.explode, 0.0, 1.0);
        view.explode_goal = view.explode;
        view.fit(true, None);
        view.shadow_dirty = true;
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
            if a.error().is_none()
                && let Some(r) = v.gpu.borrow_mut().take()
            {
                r.destroy();
            }
            v.gpu.borrow_mut().take();
            v.last.borrow_mut().take();
            v.tiles.borrow_mut().clear();
            v.stale.set(true);
            v.overlay_dirty.set(true);
            // Skyggekartet er borte.
            v.with(|s| s.shadow_dirty = true);
        });
        let w = Rc::downgrade(self);
        self.area.connect_render(move |_, _ctx| {
            if let Some(v) = w.upgrade() {
                v.render();
            }
            glib::Propagation::Stop
        });
        // En ny størrelse gir nye, tomme buffere, også når ingenting beveger seg.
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
        eprintln!("Lys: {msg}");
        if let Some(f) = self.on_fail.borrow().as_ref() {
            f(msg);
        }
    }

    pub fn ready(&self) -> bool {
        self.gpu.borrow().is_some() && self.view.borrow().is_some()
    }

    fn upload(&self) -> Result<(), String> {
        let t0 = std::time::Instant::now();
        let built = self.built.borrow();
        let Some((card, images)) = built.as_ref() else { return Err("ikke bygd".into()) };
        let mut r = Renderer::new(renderer::context())?;
        for p in &card.parts {
            r.add_mesh(&p.data)?;
        }
        for img in images {
            r.add_texture(img)?;
        }
        *self.gpu.borrow_mut() = Some(r);
        let mut t = self.timing.get();
        t.upload_ms = t0.elapsed().as_secs_f64() * 1000.0;
        crate::maal::took("opplasting", t0);
        self.timing.set(t);
        Ok(())
    }

    /// Bildet slik det skal se ut nå, og størrelsen i piksler. Laster opp
    /// modellen først når den er ny. Konteksten er gjeldende.
    fn next(self: &Rc<Self>) -> Option<(Frame, (i32, i32))> {
        if self.failed.get() {
            return None;
        }
        let a = &self.area;
        if a.error().is_some() {
            self.fail(tr!("GL-feil i GLArea").into());
            return None;
        }
        let (w, h) = self.pixels();
        self.size.set((w, h));
        if self.view.borrow().is_none() {
            return None;
        }
        if self.gpu.borrow().is_none() {
            if self.built.borrow().is_none() {
                // Konteksten er laget på nytt, og CPU-kopiene er sluppet.
                self.start_build();
                return None;
            }
            if let Err(e) = self.upload() {
                self.fail(trf!("3D-kortet kunne ikke startes: {feil}", feil = e));
                return None;
            }
            // GPU-en har alt nå. CPU-kopiene og det byggetråden lot ligge igjen
            // i malloc, gis tilbake (runde 3C).
            self.built.borrow_mut().take();
            glib::idle_add_local_once(crate::widgets::trim_memory);
            let first = !self.seen.replace(true);
            if let Some(f) = self.on_ready.borrow().as_ref() {
                f(first);
            }
        }
        if self.overlay_dirty.replace(false)
            && let Some(r) = self.gpu.borrow_mut().as_mut()
            && let Err(e) = r.set_overlay(&self.overlay.borrow())
        {
            eprintln!("Kretskort: {e}");
        }
        let mut vb = self.view.borrow_mut();
        let v = vb.as_mut()?;
        if v.adapt_after.is_infinite() {
            v.adapt_after = self.now() + 2.5;
        }
        let aspect_before = v.aspect;
        v.aspect = w as f32 / h as f32;
        if (aspect_before - v.aspect).abs() > 1e-3 {
            v.fit(true, None);
        }
        let f = v.frame_data(w, h);
        v.shadow_dirty = false;
        v.dirty = false;
        Some((f, (w, h)))
    }

    fn shown(self: &Rc<Self>, frame: Frame, t0: std::time::Instant) {
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        let mut t = self.timing.get();
        if t.frames == 0 {
            t.first_frame_ms = self.started.elapsed().as_secs_f64() * 1000.0;
        }
        t.frames += 1;
        t.draw_ms_sum += ms;
        t.draw_ms_max = t.draw_ms_max.max(ms);
        self.timing.set(t);
        *self.last.borrow_mut() = Some(frame);
        if self.dock.has_still() {
            let w = Rc::downgrade(self);
            glib::idle_add_local_once(move || {
                if let Some(v) = w.upgrade().filter(|v| !v.dock.parked()) {
                    v.dock.drop_still();
                }
            });
        }
    }

    /// Tegner i bufferen GTK har bundet (render-signalet).
    fn render(self: &Rc<Self>) {
        let t0 = std::time::Instant::now();
        let Some((frame, (w, h))) = self.next() else { return };
        if let Some(r) = self.gpu.borrow_mut().as_mut() {
            r.render(&frame, w, h);
            crate::maal::count("3d-kort");
        }
        self.shown(frame, t0);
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
    /// grafikkortet ([`CardView::poll`]). Ellers vises det nå, så det følger hånden.
    fn draw(self: &Rc<Self>) {
        if !crate::widgets::cairo_renderer() || self.stale.get() || self.last.borrow().is_none() || !self.tiles.borrow().shows(self.pixels(), self.whole()) {
            return self.repaint();
        }
        self.area.make_current();
        let t0 = std::time::Instant::now();
        let Some((frame, size)) = self.next() else { return };
        let whole = self.whole();
        let done = {
            let (mut gpu, last, mut tiles) = (self.gpu.borrow_mut(), self.last.borrow(), self.tiles.borrow_mut());
            let (Some(r), Some(old)) = (gpu.as_mut(), last.as_ref()) else { return };
            if frame.view_proj == old.view_proj {
                tiles.start(r, &frame, Some(old), size, whole)
            } else {
                tiles.update(r, &frame, Some(old), size, whole).map(|n| (n > 0, n > 0))
            }
        };
        match done {
            Ok((new, now)) => {
                if new {
                    crate::maal::count("3d-kort");
                }
                if now {
                    self.area.queue_draw();
                }
                self.shown(frame, t0);
            }
            Err(e) => {
                eprintln!("Lys: {e}");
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

    /// Leverer bildet i ruter når vinduet tegnes med cairo (`pc3d::screen`).
    /// `false` når det ikke er noe å vise ennå.
    fn present(self: &Rc<Self>, snap: &gtk::Snapshot) -> bool {
        // Løkka har tegnet det som er nytt.
        if !self.stale.get() && self.last.borrow().is_some() && self.tiles.borrow().shows(self.pixels(), self.whole()) {
            self.tiles.borrow().show(snap, self.area.scale_factor() as f32);
            return true;
        }
        self.area.make_current();
        let t0 = std::time::Instant::now();
        let Some((frame, size)) = self.next() else { return false };
        let scale = self.area.scale_factor();
        let whole = self.whole();
        self.stale.set(false);
        let done = {
            let mut gpu = self.gpu.borrow_mut();
            let Some(r) = gpu.as_mut() else { return false };
            self.tiles.borrow_mut().update(r, &frame, self.last.borrow().as_ref(), size, whole)
        };
        match done {
            Ok(_) => {
                crate::maal::count("3d-kort");
                self.tiles.borrow().show(snap, scale as f32);
                self.shown(frame, t0);
                true
            }
            Err(e) => {
                self.fail(trf!("3D-kortet kunne ikke startes: {feil}", feil = e));
                false
            }
        }
    }

    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// Ett steg i løkka (fra sidens tick). Gir `true` så lenge det er mer å gjøre.
    pub fn advance(self: &Rc<Self>) -> bool {
        if !self.running.get() || self.failed.get() {
            return false;
        }
        let now = self.now();
        let (busy, draw, dirty) = {
            let mut vb = self.view.borrow_mut();
            let Some(v) = vb.as_mut() else { return false };
            let (busy, draw) = v.advance(now);
            (busy, draw, v.dirty)
        };
        if draw {
            self.draw();
        }
        self.poll();
        busy || dirty || self.tiles.borrow().waiting()
    }

    pub fn set_running(&self, on: bool) {
        self.running.set(on);
        if !on && let Some(v) = self.view.borrow_mut().as_mut() {
            v.last_now = 0.0;
        }
        if on {
            self.wake();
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
        if let Some(v) = self.view.borrow_mut().as_mut() {
            f(v);
        }
    }

    // ---- Styring fra siden ----

    /// Fargene fra motoren (sRGB 0–255), pusten, sonen og bakgrunnslyset.
    pub fn set_lights(&self, e: &crate::rgb::Engine) {
        let mut changed = false;
        self.with(|v| {
            for i in 0..168 {
                let l = srgb_lin(e.cur[i] / 255.0);
                if l != v.led_lin[i] {
                    v.led_lin[i] = l;
                    changed = true;
                }
            }
            if v.layer_k != e.layer_k || v.dim_zone != e.zone {
                changed = true;
            }
            v.layer_k = e.layer_k;
            v.dim_zone = e.zone;
            let amb = (e.ambient.unwrap_or([0.0; 3]), e.ambient_a);
            if amb != v.ambient {
                changed = changed || v.ambient_on;
                v.ambient = amb;
            }
            if changed {
                v.dirty = true;
            }
        });
        if changed {
            self.wake();
        }
    }

    pub fn set_ambient_enabled(&self, on: bool) {
        self.with(|v| {
            if v.ambient_on != on {
                v.ambient_on = on;
                v.dirty = true;
            }
        });
        self.wake();
    }

    /// Lest turtall (eller prosent) for hver vifte. Hjulene går i takt med det.
    pub fn spin_like(&self, fans: [fans::Fan; 2]) {
        let mut changed = false;
        self.with(|v| {
            changed = v.fans != fans;
            v.fans = fans;
            v.spin.set(fans);
        });
        if changed {
            self.change();
        }
    }

    /// Vinkelen til viftehjulene (radianer), til målinger.
    pub fn spin_angle(&self) -> [f32; 2] {
        self.view.borrow().as_ref().map_or([0.0; 2], |v| v.spin.angle)
    }

    pub fn set_mask(&self, mask: Mask) {
        self.with(|v| {
            v.dirty = v.dirty || v.mask != mask;
            v.mask = mask;
        });
        self.wake();
    }

    /// Skal kortets lys farge kretskortet når dekselet er av?
    pub fn set_wash(&self, on: bool) {
        self.with(|v| {
            v.dirty = v.dirty || v.wash != on;
            v.wash = on;
        });
        self.wake();
    }

    /// Merker komponenter og baner. `marked` er de andre delene i banen eller
    /// nettet, og `dim` hvor mye resten av kortet dempes.
    pub fn set_marks(&self, selected: Option<usize>, marked: Vec<usize>, dim: f32, overlay: Vec<OverlayMesh>) {
        let length = overlay.iter().flat_map(|m| m.data.uv.chunks_exact(2)).map(|uv| uv[0]).fold(0.0, f32::max);
        self.with(|v| {
            v.selected = selected;
            v.marked = marked;
            v.dim = dim;
            v.reveal = (if v.motion == Level::Full { 0.0 } else { length }, length);
            v.dirty = true;
        });
        *self.overlay.borrow_mut() = overlay;
        self.overlay_dirty.set(true);
        self.wake();
    }

    /// Flyr til en komponent.
    pub fn fly_to(&self, comp: usize) {
        self.with(|v| {
            let c = &parts::all()[comp];
            if let Some(layer) = v.comp_layer(c) {
                let (min, max) = c.bounds();
                v.fly_to(min.into(), max.into(), layer, c.back);
            }
        });
        self.change();
    }

    /// Viser et område på kortet: punktene i millimeter.
    pub fn fly_over(&self, points: &[[f64; 2]]) {
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for p in points {
            let p = Vec3::new(p[0] as f32, p[1] as f32, 0.0);
            min = min.min(p);
            max = max.max(p + Vec3::Z);
        }
        if min.is_finite() {
            self.with(|v| v.fly_to(min, max, model::layer_index("kretskort"), false));
            self.change();
        }
    }

    pub fn set_motion(&self, m: Level) {
        self.with(|v| {
            v.motion = m;
            v.dirty = true;
        });
        self.wake();
    }

    /// Hva ett bilde koster hovedtråden nå, i millisekunder.
    pub fn frame_cost(&self) -> f64 {
        self.view.borrow().as_ref().map_or(0.0, |v| v.cost)
    }

    pub fn slow(&self) -> bool {
        self.view.borrow().as_ref().is_some_and(|v| v.slow)
    }

    pub fn set_colors(&self, bg: gdk::RGBA, accent: gdk::RGBA) {
        let mut other = false;
        self.with(|v| {
            let before = v.bg;
            v.bg = [bg.red(), bg.green(), bg.blue()];
            other = before != v.bg;
            v.accent = [srgb_lin(accent.red()), srgb_lin(accent.green()), srgb_lin(accent.blue())];
            v.dirty = true;
        });
        if other {
            // Et stillbilde i det gamle temaet passer ikke lenger.
            self.dock.drop_still();
        }
        self.wake();
    }

    pub fn set_step(&self, n: usize) {
        self.with(|v| v.set_step(n));
        self.change();
    }

    pub fn set_explode(&self, e: f64, follow: bool) {
        self.with(|v| v.set_explode(e as f32, follow));
        self.change();
    }

    pub fn set_view(&self, name: &str) {
        self.with(|v| v.set_view(name));
        self.change();
    }

    pub fn reset_view(&self) {
        self.set_view("skraatt");
    }

    pub fn rotate_by(&self, dy: f32, dp: f32) {
        self.with(|v| v.rotate_by(dy, dp));
        self.change();
    }

    pub fn zoom_by(&self, f: f32) {
        self.with(|v| v.zoom_by(f));
        self.change();
    }

    pub fn set_focus_group(&self, g: Option<&str>) {
        let gi = g.map(model::group_index);
        self.with(|v| {
            if v.focus != gi {
                v.focus = gi;
                v.dirty = true;
            }
        });
        self.wake();
    }

    pub fn step(&self) -> usize {
        self.view.borrow().as_ref().map_or(0, |v| v.step)
    }

    pub fn explode_goal(&self) -> f64 {
        self.view.borrow().as_ref().map_or(0.0, |v| v.explode_goal as f64)
    }

    pub fn current_view(&self) -> Option<&'static str> {
        self.view.borrow().as_ref().and_then(|v| v.current_view())
    }

    pub fn describe(&self) -> String {
        self.view.borrow().as_ref().map(|v| v.describe()).unwrap_or_else(|| tr!("Bygger 3D-kortet …").into())
    }

    pub fn visible_groups(&self) -> Vec<PartInfo> {
        self.view.borrow().as_ref().map(|v| v.visible_groups().into_iter().map(group_info).collect()).unwrap_or_default()
    }

    /// Det som huskes mellom økter.
    pub fn saved(&self) -> Option<Saved> {
        self.view.borrow().as_ref().map(|v| Saved { yaw: wrap(v.goal.yaw), pitch: v.goal.pitch, zoom: v.goal.zoom, step: v.step, explode: v.explode_goal })
    }

    /// Kameraet, lagene og merkingen som tekst, og om grafikkortet er sluppet.
    pub(crate) fn debug_state(&self) -> (String, bool) {
        let v = self.view.borrow();
        let text = v.as_ref().map(|v| format!("{:.2?} steg {} skilt {:.2} valgt {:?} {:?} demp {:.2} masken {:?} bane {}", v.goal, v.step, v.explode_goal, v.selected, v.marked, v.dim, v.mask, self.overlay.borrow().len()));
        (text.unwrap_or_default(), self.dock.parked() && self.gpu.borrow().is_none() && self.built.borrow().is_none() && !self.area.is_realized())
    }

    /// Setter kamera og lag direkte (ved oppstart, uten animasjon).
    pub fn restore(&self, s: Saved) {
        let mut done = false;
        self.with(|v| {
            Self::apply_saved(v, s);
            done = true;
        });
        if !done {
            self.pending_saved.set(Some(s));
        }
        self.change();
    }

    // ---- Input ----

    fn bind_input(self: &Rc<Self>) {
        let a = &self.area;
        // Dra for å vri. Et klikk uten bevegelse velger sonen eller delen.
        // Høyre eller midtre knapp (eller Shift) flytter bildet.
        let drag = gtk::GestureDrag::new();
        drag.set_button(0);
        let w = Rc::downgrade(self);
        drag.connect_drag_begin(move |g, _, _| {
            let Some(v) = w.upgrade() else { return };
            v.area.grab_focus();
            v.drag_last.set((0.0, 0.0));
            v.drag_moved.set(false);
            v.drag_vel.set((0.0, v.now()));
            v.with(|s| s.vel = 0.0);
            let shift = g.current_event_state().contains(gdk::ModifierType::SHIFT_MASK);
            v.drag_pan.set(g.current_button() != gdk::BUTTON_PRIMARY || shift);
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
                    s.hover_comp = None;
                });
                v.area.add_css_class("dragging");
                if let Some(f) = v.on_hover.borrow().as_ref() {
                    f(None, 0.0, 0.0);
                }
            }
            let (lx, ly) = v.drag_last.get();
            let (ddx, ddy) = ((dx - lx) as f32, (dy - ly) as f32);
            v.drag_last.set((dx, dy));
            if v.drag_pan.get() {
                let h = v.area.height() as f32;
                v.with(|s| s.pan(ddx, ddy, h));
                v.change();
                return;
            }
            let k = 0.36 / v.view.borrow().as_ref().map_or(1.0, |s| s.cam.zoom.max(1.0).powf(0.4));
            let now = v.now();
            let (pv, pt) = v.drag_vel.get();
            let dtm = ((now - pt) * 1000.0).max(1.0) as f32;
            v.drag_vel.set((pv + ((-ddx * k * 1000.0 / dtm) - pv) * 0.5, now));
            v.with(|s| {
                s.cam.yaw -= ddx * k;
                s.goal.yaw = s.cam.yaw;
                s.cam.pitch = clamp(s.cam.pitch + ddy * k * 0.8, -60.0, 85.0);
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
            let full = v.view.borrow().as_ref().is_some_and(|s| s.motion == Level::Full);
            let recent = (v.now() - t) * 1000.0 < 80.0 && !v.drag_pan.get();
            v.with(|s| {
                s.drag = false;
                if moved && full && recent {
                    s.vel = clamp(vel, -400.0, 400.0);
                }
            });
            if !moved && !v.drag_pan.get() && let Some((x, y)) = g.start_point() {
                v.click(x as f32, y as f32);
            }
            v.wake();
        });
        a.add_controller(drag);
        // Dobbeltklikk: tilbake til standardvinkelen.
        let dbl = gtk::GestureClick::new();
        let w = Rc::downgrade(self);
        dbl.connect_pressed(move |_, n, _, _| {
            if n == 2
                && let Some(v) = w.upgrade()
            {
                v.reset_view();
            }
        });
        a.add_controller(dbl);
        // Peking: delen under pekeren (én piksel tegnes, høyst én gang per bilde).
        let motion = gtk::EventControllerMotion::new();
        let w = Rc::downgrade(self);
        motion.connect_motion(move |_, x, y| {
            let Some(v) = w.upgrade() else { return };
            v.pointer.set((x as f32, y as f32));
            if v.view.borrow().as_ref().is_some_and(|s| s.drag) {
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
            let mut changed = false;
            v.with(|s| {
                if s.hover_comp.take().is_some() | s.hover.take().is_some() {
                    s.dirty = true;
                    changed = true;
                }
            });
            if let Some(f) = v.on_hover.borrow().as_ref() {
                f(None, 0.0, 0.0);
            }
            if changed {
                v.wake();
            }
        });
        a.add_controller(motion);
        // Rull for å zoome.
        let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        let w = Rc::downgrade(self);
        scroll.connect_scroll(move |_, _, dy| {
            let Some(v) = w.upgrade() else { return glib::Propagation::Proceed };
            let (x, y) = v.pointer.get();
            let at = [x / v.area.width().max(1) as f32 * 2.0 - 1.0, 1.0 - y / v.area.height().max(1) as f32 * 2.0];
            v.with(|s| s.zoom_at((-dy as f32 * 0.16).exp(), at));
            v.change();
            glib::Propagation::Stop
        });
        a.add_controller(scroll);
        // Taster: piltaster vrir, + og − zoomer, 0 og Home tilbakestiller.
        let keys = gtk::EventControllerKey::new();
        let w = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, k, _, m| {
            let Some(v) = w.upgrade() else { return glib::Propagation::Proceed };
            if m.intersects(gdk::ModifierType::ALT_MASK | gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::SUPER_MASK) {
                return glib::Propagation::Proceed;
            }
            let big = m.contains(gdk::ModifierType::SHIFT_MASK);
            let used = match k {
                gdk::Key::Left => {
                    v.with(|s| s.rotate_by(if big { -45.0 } else { -15.0 }, 0.0));
                    true
                }
                gdk::Key::Right => {
                    v.with(|s| s.rotate_by(if big { 45.0 } else { 15.0 }, 0.0));
                    true
                }
                gdk::Key::Up => {
                    v.with(|s| s.rotate_by(0.0, if big { 30.0 } else { 10.0 }));
                    true
                }
                gdk::Key::Down => {
                    v.with(|s| s.rotate_by(0.0, if big { -30.0 } else { -10.0 }));
                    true
                }
                gdk::Key::plus | gdk::Key::equal | gdk::Key::KP_Add => {
                    v.with(|s| s.zoom_by(1.2));
                    true
                }
                gdk::Key::minus | gdk::Key::underscore | gdk::Key::KP_Subtract => {
                    v.with(|s| s.zoom_by(1.0 / 1.2));
                    true
                }
                gdk::Key::_0 | gdk::Key::KP_0 | gdk::Key::Home => {
                    v.reset_view();
                    true
                }
                _ => false,
            };
            if used {
                v.change();
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        a.add_controller(keys);
    }

    /// Delen under et punkt i GLArea-ens koordinater (logiske piksler):
    /// gruppen fra GPU-en (den vet hva som dekker hva), og komponenten fra
    /// strålen gjennom punktet.
    fn pick_at(&self, x: f32, y: f32) -> Option<PartInfo> {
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
        let group = (1..=GROUPS.len() as u32).contains(&id).then(|| id as usize - 1)?;
        let comp = self.view.borrow().as_ref().and_then(|v| v.pick_comp(f, group, [x * s / w as f32 * 2.0 - 1.0, 1.0 - y * s / h as f32 * 2.0], h as f32 / s));
        // En komponent som ligger tett ved pekeren på selve kortet, hører til sin egen gruppe.
        let group = comp.map_or(group, |i| model::group_index(parts::group(&parts::all()[i])));
        Some(PartInfo { comp, ..group_info(group) })
    }

    fn do_hover(&self) {
        let Some((x, y)) = self.pending_pick.take() else { return };
        if self.view.borrow().as_ref().is_some_and(|view| view.drag) {
            return;
        }
        let part = self.pick_at(x, y);
        let (g, comp) = (part.as_ref().map(|p| model::group_index(p.id)), part.as_ref().and_then(|p| p.comp));
        let mut changed = false;
        self.with(|s| {
            if (s.hover, s.hover_comp) != (g, comp) {
                s.hover = g;
                s.hover_comp = comp;
                s.dirty = true;
                changed = true;
            }
        });
        if changed {
            self.wake();
        }
        if let Some(f) = self.on_hover.borrow().as_ref() {
            f(part, x, y);
        }
    }

    fn click(&self, x: f32, y: f32) {
        if let Some(f) = self.on_part.borrow().as_ref() {
            f(self.pick_at(x, y));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viftene_tegnes_sjeldnere_paa_en_travel_maskin_uten_aa_gaa_baklengs() {
        assert_eq!(fan_interval(4.0, 0.6), 30.0);
        assert_eq!(fan_interval(30.0, 0.3), 42.0);
        for rate in [0.1, 0.5, fans::MAX_RATE] {
            let ms = fan_interval(500.0, rate);
            let step = f64::from(rate) * layout::FAN.blades as f64 * ms / 1000.0;
            assert!(step < 0.5, "{rate}: {step}");
        }
    }

    #[test]
    fn kretskort_uten_animasjon_fjerner_skygger_og_peking_fra_skjulte_lag() {
        let mut view = View::new(&model::build());
        view.motion = Level::Off;
        view.shadow_dirty = false;
        view.hover = Some(model::group_index("fan1"));
        view.set_step(3);
        assert!(view.shadow_dirty);
        assert!(view.hover.is_none());
        let visible = view.visible_groups();
        assert!(visible.contains(&model::group_index("gpu")));
        assert!(!visible.contains(&model::group_index("fan1")));
        let bounds = view.visible_bounds(false);
        view.set_explode(1.0, true);
        assert_eq!(bounds, view.visible_bounds(false));
        view.set_step(0);
        assert!(view.visible_groups().contains(&model::group_index("fan1")));
        assert_ne!(bounds, view.visible_bounds(false));
    }

    fn still(card: &model::Card, step: usize) -> View {
        let mut view = View::new(card);
        view.motion = Level::Off;
        view.aspect = 1.6;
        view.set_step(step);
        view.set_view("forfra");
        view
    }

    #[test]
    fn hver_komponent_kan_pekes_paa_naar_blikket_er_paa_den() {
        for (card, motor) in [(model::build(), false), (model::build_motor(), true)] {
            let mut view = still(&card, if motor { 0 } else { 3 });
            view.set_explode(1.0, true);
            for (i, c) in parts::all().iter().enumerate().filter(|(_, c)| c.motor == motor) {
                let layer = view.comp_layer(c).unwrap();
                let (min, max) = c.bounds();
                view.fly_to(min.into(), max.into(), layer, c.back);
                assert!((ZOOM.0..=ZOOM.1).contains(&view.cam.zoom));
                let frame = view.frame_data(1280, 800);
                let group = model::group_index(parts::group(c));
                let hit = view.pick_comp(&frame, group, [0.0, 0.0], 800.0);
                assert_eq!(hit, Some(i), "{} ble {:?}", c.id, hit.map(|h| &parts::all()[h].id));
            }
        }
    }

    #[test]
    fn zoom_mot_pekeren_holder_punktet_i_ro() {
        let mut view = still(&model::build(), 3);
        let point = Vec3::new(40.0, 20.0, 0.0);
        let place = |v: &mut View| {
            let f = v.frame_data(1280, 800);
            let p = f.view_proj.project_point3(point);
            [p.x, p.y]
        };
        // Punktet ligger i planet gjennom målet når kortet ses rett forfra.
        view.goal.pitch = 0.0;
        view.goal.target = Vec3::ZERO;
        view.cam = view.goal;
        let before = place(&mut view);
        view.zoom_at(3.0, before);
        let after = place(&mut view);
        assert!((before[0] - after[0]).abs() < 0.02 && (before[1] - after[1]).abs() < 0.02, "{before:?} {after:?}");
        view.zoom_at(0.01, [0.0, 0.0]);
        assert!(!view.held);
    }

    #[test]
    fn viftene_foelger_turtallet_og_hviler_uten_data() {
        let mut view = still(&model::build(), 0);
        view.motion = Level::Full;
        view.cam = view.goal;
        view.dirty = false;
        view.spin.set([fans::Fan::Unknown; 2]);
        for i in 0..200 {
            view.advance(1.0 + f64::from(i) / 60.0);
        }
        view.dirty = false;
        assert_eq!(view.advance(6.0), (false, false));
        view.spin.set([fans::Fan::Rpm(1200.0), fans::Fan::Rpm(0.0)]);
        let start = view.spin.angle;
        for i in 0..60 {
            assert!(view.advance(7.0 + f64::from(i) / 60.0).0);
        }
        assert_ne!(view.spin.angle[0], start[0]);
        assert_eq!(view.spin.angle[1], start[1]);
        // Uten synlige vifter er det ingenting å gjøre, selv om turtallet er lest.
        view.motion = Level::Off;
        view.set_step(3);
        view.motion = Level::Full;
        for i in 0..200 {
            view.advance(9.0 + f64::from(i) / 60.0);
        }
        view.dirty = false;
        assert_eq!(view.advance(20.0), (false, false));
    }

    #[test]
    fn bare_viftene_tegnes_paa_nytt_naar_bare_de_gaar() {
        use crate::pc3d::screen::Redraw;
        for (card, motor) in [(model::build(), false), (model::build_motor(), true)] {
            let mut v = still(&card, 0);
            v.frame_data(1280, 800);
            v.shadow_dirty = false;
            let a = v.frame_data(1280, 800);
            assert_eq!(v.frame_data(1280, 800).since(&a, 1280, 800), Redraw::Nothing);
            v.spin.angle[0] += 0.3;
            let b = v.frame_data(1280, 800);
            let Redraw::Part([x, y, w, h]) = b.since(&a, 1280, 800) else { panic!("motor: {motor}") };
            assert!(x >= 0 && y >= 0 && x + w <= 1280 && y + h <= 800 && w * h < 1280 * 800 * 3 / 4, "{x} {y} {w} {h}");
            // Lyset, kameraet og skyggen gjelder hele bildet.
            v.led_lin[0] += 0.1;
            let c = v.frame_data(1280, 800);
            assert_eq!(c.since(&b, 1280, 800), Redraw::All);
            v.cam.yaw += 1.0;
            assert_eq!(v.frame_data(1280, 800).since(&c, 1280, 800), Redraw::All);
            v.cam.yaw -= 1.0;
            v.shadow_dirty = true;
            assert_eq!(v.frame_data(1280, 800).since(&c, 1280, 800), Redraw::All);
        }
    }

    #[test]
    fn hjul_som_ikke_synes_gir_ikke_nytt_bilde() {
        use crate::pc3d::screen::Redraw;
        let mut v = still(&model::build(), 3);
        let a = v.frame_data(1280, 800);
        v.shadow_dirty = false;
        v.spin.angle = [1.0, 2.0];
        assert_eq!(v.frame_data(1280, 800).since(&a, 1280, 800), Redraw::Nothing);
    }

    #[test]
    fn et_opphold_stopper_ikke_animasjonene() {
        // Vinduet var minimert midt i animasjonen: ett steg tok tjue sekunder.
        let mut v = still(&model::build(), 0);
        v.motion = Level::Full;
        v.adapt_after = 0.0;
        v.spin.set([fans::Fan::Rpm(1200.0); 2]);
        let mut now = 10.0;
        for i in 0..200 {
            now += if i == 40 { 20.0 } else { 0.033 };
            let (_, draw) = v.advance(now);
            if draw {
                v.dirty = false;
            }
        }
        assert!(!v.slow && v.cost < 100.0, "{}", v.cost);
        // En maskin som virkelig er treg, får fortsatt 2D.
        for _ in 0..80 {
            now += 0.4;
            if v.advance(now).1 {
                v.dirty = false;
            }
        }
        assert!(v.slow);
    }

    /// Det som bare tegnes i rammen rundt viftene, blir likt et helt nytt bilde.
    #[test]
    #[ignore = "krever et grafikkort med EGL"]
    fn delvis_tegning_gir_samme_bilde_som_hel() {
        use crate::pc3d::screen::{Redraw, Source};
        let egl = crate::pc3d::bench::Egl::new().expect("EGL uten vindu");
        let (w, h) = (1000, 620);
        for (name, card, images, step) in [
            ("kort", model::build(), textures::all(), 0),
            ("motor", model::build_motor(), textures::motor(), 0),
        ] {
            let mut r = Renderer::new(egl.context(false)).unwrap();
            for p in &card.parts {
                r.add_mesh(&p.data).unwrap();
            }
            for i in &images {
                r.add_texture(i).unwrap();
            }
            let mut v = still(&card, step);
            v.aspect = w as f32 / h as f32;
            v.led_lin = std::array::from_fn(|i| [0.1, 0.5, 0.9][i % 3]);
            v.set_explode(0.55, true);
            v.set_view("skraatt");
            let read = |r: &Renderer| {
                let mut px = vec![0u8; (w * h * 4) as usize];
                r.read([0, 0, w, h], &mut px);
                px
            };
            let mut old = v.frame_data(w, h);
            v.shadow_dirty = false;
            r.render_own(&old, w, h, None).unwrap();
            let start = read(&r);
            for _ in 0..12 {
                v.spin.angle.iter_mut().for_each(|a| *a += 0.37);
                let f = v.frame_data(w, h);
                let Redraw::Part(p) = f.since(&old, w, h) else { panic!("{name}") };
                r.render_own(&f, w, h, Some(p)).unwrap();
                old = f;
            }
            let part = read(&r);
            r.render_own(&old, w, h, None).unwrap();
            let whole = read(&r);
            // Avrundingen kan skille ett trinn, også mellom to hele bilder.
            let differ = |a: &[u8], b: &[u8]| a.chunks_exact(4).zip(b.chunks_exact(4)).filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) > 2)).count();
            assert!(differ(&start, &part) > 1000, "{name}: viftene har gått");
            assert_eq!(differ(&part, &whole), 0, "{name}");
            r.destroy();
        }
    }
}
