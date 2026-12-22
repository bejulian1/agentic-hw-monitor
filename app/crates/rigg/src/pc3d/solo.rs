//! Én del alene i 3D: alt annet er borte, og kameraet går hele veien rundt
//! delens eget sentrum, også bak og under. Tilbake igjen er utvalget, vinkelen
//! og zoomen de samme som før.
//!
//! Avstanden regnes av kulen rundt delen, så den aldri går ut av bildet når
//! den vris. Vinkelen endres bare av den som ser på.

use super::parts::Group;
use super::{Cam, Comp, DEG, FOV, PITCH, PcView, Target, View, World, ZOOM, wrap};
use crate::motion::Level;
use glam::Vec3;
use rigg_core::tr;

pub type SideDef = (&'static str, fn() -> &'static str, f32, f32);

/// Sidene av en del: id, navn, yaw og pitch (grader).
pub const SIDES: [SideDef; 6] = [
    ("foran", || tr!("Foran"), 0.0, 0.0),
    ("hoyre", || tr!("Høyre"), 90.0, 0.0),
    ("bak", || tr!("Bak"), 180.0, 0.0),
    ("venstre", || tr!("Venstre"), -90.0, 0.0),
    ("over", || tr!("Over"), 0.0, 90.0),
    ("under", || tr!("Under"), 0.0, -90.0),
];

/// Nærmeste zoom: kameraet skal aldri inn i delen.
const NEAR: f32 = 4.5;

/// Tilstanden mens en del vises alene.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Solo {
    pub on: Option<Target>,
    /// Delen som var alene sist; den tones tilbake til resten.
    pub last: Option<Target>,
    /// Hvor langt overgangen har kommet (0–1).
    pub k: f32,
    /// Kameraet og nærbildet fra før.
    pub stash: Option<(Cam, Option<Target>)>,
    /// Utsnittet må regnes ut på nytt når delen settes tilbake.
    stale: bool,
}

/// Hører `t` med når `f` vises alene? Hovedkortet er kortet med alt som er
/// loddet fast på det.
pub fn belongs(f: Target, t: Target) -> bool {
    t == f || (f == Target::from(Comp::Board) && t.sub.is_none() && t.comp.group() == Group::Board)
}

impl View {
    /// Viser én del alene, eller går tilbake (`None`).
    pub(super) fn set_solo(&mut self, t: Option<Target>) {
        if self.solo.on == t {
            return;
        }
        self.vel = 0.0;
        self.hover = None;
        match t {
            Some(t) => {
                if self.solo.on.is_none() {
                    self.solo.stash = Some((self.goal, self.focus));
                    self.solo.stale = false;
                    // Delen skal stå i ro når den blir alene.
                    if let Some(g) = self.guide.as_mut() {
                        g.put(g.goal);
                        self.ropes_dirty = true;
                    }
                }
                self.solo.on = Some(t);
                self.solo.last = Some(t);
                self.goal.zoom = 1.0;
                self.fit_soon = true;
            }
            None => {
                self.solo.on = None;
                if let Some((cam, focus)) = self.solo.stash.take() {
                    // Korteste vei tilbake, også etter flere runder.
                    self.cam.pitch = wrap(self.cam.pitch);
                    self.goal = cam;
                    self.goal.yaw = self.cam.yaw + wrap(cam.yaw - self.cam.yaw);
                    self.focus = focus;
                }
                self.fit_soon |= std::mem::take(&mut self.solo.stale);
            }
        }
        if self.motion != Level::Full {
            self.solo.k = if self.solo.on.is_some() { 1.0 } else { 0.0 };
        }
        self.touch_all();
    }

    /// Setter kameraet rett på plass uten bevegelse, og ber om et nytt bilde.
    fn touch_all(&mut self) {
        self.touch();
    }

    /// Vinkelen opp og ned: fri når en del er alene, ellers fra nesten rett
    /// under til rett over.
    pub(super) fn tilt(&self, pitch: f32) -> f32 {
        if self.solo.on.is_some() { pitch } else { pitch.clamp(PITCH.0, PITCH.1) }
    }

    /// Retningen draget vrir. Opp ned går den motsatt vei, så delen følger
    /// pekeren.
    pub(super) fn turn_dir(&self) -> f32 {
        if (self.cam.pitch * DEG).cos() < 0.0 { -1.0 } else { 1.0 }
    }

    pub(super) fn zoom_limits(&self) -> (f32, f32) {
        if self.solo.on.is_some() { (ZOOM.0, NEAR) } else { ZOOM }
    }

    /// Punktene som avgrenser delen der den står.
    pub(super) fn points_of(&self, w: World, f: Target) -> Vec<Vec3> {
        if f.sub.is_some() {
            let Some(k) = w.inner else { return Vec::new() };
            let pose = self.pose(w.s, k, self.explode_goal, 1.0);
            return k.corners(pose, self.inner_goal, |p| belongs(f, p.target));
        }
        // Der delen blir stående når trinnet er spilt av.
        let t = self.guide.map(|g| g.goal);
        let mut pts = self.corners(w.s, self.explode_goal, t, |t, l| t == f || (belongs(f, t) && self.there(w.s, t.comp, l) > 0.0));
        for (_, lo, hi) in self.rope_box.iter().filter(|r| r.0 == f.comp) {
            pts.extend([*lo, *hi, Vec3::new(lo.x, hi.y, lo.z), Vec3::new(hi.x, lo.y, hi.z), Vec3::new(lo.x, lo.y, hi.z), Vec3::new(hi.x, hi.y, lo.z), Vec3::new(lo.x, hi.y, hi.z), Vec3::new(hi.x, lo.y, lo.z)]);
        }
        pts
    }

    /// Avstanden og sentrum for delen som er alene. Samme svar for alle vinkler.
    pub(super) fn solo_fit(&mut self, w: World) -> Option<(f32, Vec3)> {
        let pts = self.points_of(w, self.solo.on?);
        if pts.is_empty() {
            return None;
        }
        let (lo, hi) = pts.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(a, b), p| (a.min(*p), b.max(*p)));
        let mid = (lo + hi) / 2.0;
        let r = pts.iter().map(|p| p.distance(mid)).fold(1.0, f32::max);
        let half = (FOV / 2.0).min(((FOV / 2.0).tan() * self.aspect).atan());
        Some((r / half.sin() / 0.94, mid))
    }

    /// Synligheten til en del når `v` er den den ellers ville hatt.
    pub(super) fn solo_vis(&self, t: Target, v: f32) -> f32 {
        let k = super::smoothstep(0.0, 1.0, self.solo.k);
        match self.solo.last {
            Some(f) if k > 0.0 && t == f => v + (1.0 - v) * k,
            Some(f) if k > 0.0 && !belongs(f, t) => v * (1.0 - k),
            _ => v,
        }
    }

    /// Prosessoren står loddrett i kabinettet. Utenfor sokkelen
    /// er oversiden lokket (+z) og undersiden kontaktfeltet (−z).
    /// Åpnede komponenter er allerede lagt flatt av Inner::pose.
    fn side_angles(&self, side: &SideDef) -> (f32, f32) {
        if self.solo.on == Some(Comp::Cpu.into()) {
            match side.0 {
                "over" => return (0.0, 0.0),
                "under" => return (180.0, 0.0),
                "foran" => return (0.0, -90.0),
                "bak" => return (0.0, 90.0),
                _ => {}
            }
        }
        (side.2, side.3)
    }

    pub(super) fn set_side(&mut self, id: &str) {
        let Some(s) = SIDES.iter().find(|s| s.0 == id) else { return };
        let (yaw, pitch) = self.side_angles(s);
        self.goal.yaw = self.cam.yaw + wrap(yaw - self.cam.yaw);
        self.goal.pitch = self.cam.pitch + wrap(pitch - self.cam.pitch);
        self.vel = 0.0;
        self.touch_all();
    }

    /// Siden du ser rett på.
    pub(super) fn side(&self) -> Option<&'static str> {
        SIDES.iter().find(|s| {
            let (yaw, pitch) = self.side_angles(s);
            wrap(self.goal.yaw - yaw).abs() < 0.5 && wrap(self.goal.pitch - pitch).abs() < 0.5
        }).map(|s| s.0)
    }

    /// Tilbake til vinkelen og avstanden delen ble vist i først.
    pub(super) fn reset_solo(&mut self) {
        let Some((cam, _)) = self.solo.stash else { return };
        self.goal.yaw = self.cam.yaw + wrap(cam.yaw - self.cam.yaw);
        self.goal.pitch = self.cam.pitch + wrap(cam.pitch - self.cam.pitch);
        self.goal.zoom = 1.0;
        self.vel = 0.0;
        self.touch_all();
    }

    /// Utsnittet er regnet ut mens en del er alene. Var det på grunn av noe
    /// annet enn delen selv, må det gamle utsnittet også regnes ut på nytt.
    pub(super) fn solo_fitted(&mut self, resized: bool) {
        self.solo.stale |= resized;
    }
}

impl PcView {
    pub fn set_solo(&self, t: Option<Target>) {
        if self.view.borrow().solo.on == t {
            return;
        }
        self.with(|v| v.set_solo(t));
        self.change();
    }

    pub fn set_side(&self, id: &str) {
        self.with(|v| v.set_side(id));
        self.change();
    }

    pub fn side(&self) -> Option<&'static str> {
        self.view.borrow().side()
    }

    pub fn reset_solo(&self) {
        self.with(View::reset_solo);
        self.change();
    }
}
