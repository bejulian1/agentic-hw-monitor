//! Luftstrømmen gjennom kabinettet, som strømningslinjer for 3D og 2D.
//!
//! Linjene er skjematiske: de følger viftene, radiatoren og kjøleren i
//! brukerens oppsett, og fargen går fra kjølig inntak til varm eksos der luften
//! passerer en del som avgir varme. Appen måler ikke luften, og siden sier det.
//!
//! Hvert punkt hører til et lag, så linjene følger delene når de skilles.

use super::{Config, Mount};
use super::layout::{self, Case, FAN_T, Layer, RAD_T};
use super::model;
use glam::Vec3;

/// Et punkt på en linje: laget det følger, stedet i samlet kabinett, og hvor
/// varm luften er blitt (0 inntak, 1 eksos).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Way {
    pub layer: Layer,
    pub p: [f64; 3],
    pub warm: f64,
}

pub type Stream = Vec<Way>;

/// Avstanden mellom pilene (mm).
pub const SPACING: f32 = 52.0;
/// Farten til pilene (mm/s) ved full bevegelse.
pub const SPEED: f32 = 74.0;
/// Halve bredden på båndet pilene tegnes i (mm).
pub const HALF: f32 = 6.5;
/// Hvor langt utenfor kabinettet linjene begynner og slutter.
const OUT: f64 = 78.0;

/// Linjene for et oppsett, fra inntak til eksos.
pub fn streams(c: &Case, cfg: &Config) -> Vec<Stream> {
    let w = |layer: Layer, x: f64, y: f64, z: f64, warm: f64| Way { layer, p: [x, y, z], warm };
    let (front, back, top) = (c.l / 2.0, -c.l / 2.0, c.h / 2.0);
    let front_rad = cfg.mount == Mount::Front;
    // Inntakene, nederst først: viftene foran, eller radiatoren der den står.
    let intake: Vec<(f64, f64)> = if front_rad {
        let r = layout::radiator(cfg.radiator);
        let m = layout::rad_place(c, cfg).m;
        (0..r.fans)
            .map(|i| {
                let p = m.transform_point3(Vec3::new((r.fan * (i as f64 - (r.fans as f64 - 1.0) / 2.0)) as f32, 0.0, 0.0));
                (f64::from(p.y), f64::from(p.z))
            })
            .collect()
    } else {
        model::front_fans(c, cfg.form).into_iter().map(|(y, _)| (y, 10.0)).collect()
    };
    // Luften inn gjennom fronten. En radiator der varmer den med en gang.
    let enter = |(y, z): (f64, f64)| -> Stream {
        let mut v = vec![w(Layer::Front, front + OUT, y, z, 0.0), w(Layer::Front, front + 22.0, y, z, 0.0)];
        if front_rad {
            let x = f64::from(layout::rad_place(c, cfg).m.w_axis.x);
            v.push(w(Layer::Push, x + (RAD_T + FAN_T) / 2.0, y, z, 0.0));
            v.push(w(Layer::Rad, x, y, z, 0.25));
            v.push(w(if cfg.push_pull { Layer::Pull } else { Layer::Rad }, x - (RAD_T + FAN_T) / 2.0, y, z, 0.42));
        } else {
            v.push(w(Layer::FanFront, front - layout::WALL - FAN_T / 2.0, y, z, 0.0));
        }
        v
    };
    let base = if front_rad { 0.42 } else { 0.0 };
    let sock = c.socket();
    let rf = c.rear_mount(cfg);
    // Ut bak, litt over eller under midten av vifta.
    let leave = |v: &mut Stream, dy: f64, warm: f64| {
        if cfg.mount == Mount::Rear {
            // Kabinett → push → radiator → eventuell pull → ut bak.
            let rad = layout::rad_place(c, cfg);
            let (x, y, z) = (f64::from(rad.m.w_axis.x), rf[1] + dy, rf[2]);
            v.push(w(Layer::Push, x - rad.push, y, z, warm));
            v.push(w(Layer::Rad, x, y, z, warm.max(0.8)));
            let outer = if cfg.push_pull {
                v.push(w(Layer::Pull, x - rad.pull, y, z, 0.95));
                Layer::Pull
            } else {
                Layer::Rad
            };
            v.push(w(outer, back - OUT, y, z, 1.0));
            return;
        }
        v.push(w(Layer::FanRear, rf[0] + 34.0, rf[1] + dy, rf[2], warm));
        v.push(w(Layer::FanRear, rf[0], rf[1] + dy, rf[2], warm));
        v.push(w(Layer::FanRear, back - OUT, rf[1] + dy * 1.4, rf[2], (warm + 0.12).min(1.0)));
    };
    let mut out = Vec::new();
    // Radiatoren i toppen: midten av hver vifte, bakerst først.
    let columns: Vec<(f64, f64)> = if cfg.aio && cfg.mount == Mount::Top {
        let r = layout::radiator(cfg.radiator);
        let m = layout::rad_place(c, cfg).m;
        (0..r.fans)
            .map(|i| {
                let p = m.transform_point3(Vec3::new((r.fan * (i as f64 - (r.fans as f64 - 1.0) / 2.0)) as f32, 0.0, 0.0));
                (f64::from(p.x), f64::from(p.y))
            })
            .collect()
    } else {
        Vec::new()
    };
    let rise = |v: &mut Stream, (x, y): (f64, f64), warm: f64| {
        let gap = (RAD_T + FAN_T) / 2.0;
        v.push(w(Layer::Push, x, y - gap, 18.0, warm));
        v.push(w(Layer::Rad, x, y, 18.0, (warm.max(0.4) + 0.2).min(0.9)));
        v.push(w(if cfg.push_pull { Layer::Pull } else { Layer::Rad }, x, y + gap, 18.0, 0.9));
        v.push(w(Layer::Top, x, top + OUT, 18.0, 1.0));
    };

    // 1. Nederst: under skjermkortet, gjennom det, og opp langs kanten.
    if let Some(&low) = intake.first() {
        if cfg.gpu_fans > 0 {
            let g = layout::gpu_center(c, cfg);
            let s = layout::gpu_size(cfg.gpu_fans);
            let lanes: &[f64] = if cfg.gpu_fans >= 3 { &[0.27, -0.27] } else { &[0.22, -0.24] };
            for (i, k) in lanes.iter().enumerate() {
                let x = g[0] + s[0] * k;
                let mut v = enter((low.0 - if i == 0 { 0.0 } else { 26.0 }, low.1 + if i == 0 { 8.0 } else { 26.0 }));
                // Viftene på kortet suger luften opp nedenfra.
                let under = (g[1] - s[2] / 2.0 - 30.0).max(c.shroud_y + 9.0);
                v.push(w(Layer::Gpu, x + 52.0, under, g[2] + 14.0, base));
                v.push(w(Layer::Gpu, x + 12.0, g[1] - s[2] / 2.0 - 3.0, g[2] + 22.0, base + 0.05));
                v.push(w(Layer::Gpu, x, g[1], g[2] + s[1] / 2.0 - 4.0, 0.62));
                v.push(w(Layer::Gpu, x - 14.0, g[1] + s[2] / 2.0 + 20.0, g[2] + s[1] / 2.0 + 10.0, 0.82));
                // Den fremste delen går opp til radiatoren, den bakerste ut bak.
                match columns.iter().min_by(|a, b| (a.0 - x).abs().total_cmp(&(b.0 - x).abs())).filter(|_| i == 0) {
                    Some(col) => rise(&mut v, *col, 0.82),
                    None => leave(&mut v, if i == 0 { -14.0 } else { -40.0 }, 0.88),
                }
                out.push(v);
            }
        } else {
            let mut v = enter(low);
            v.push(w(Layer::Frame, 0.0, low.0, 40.0, base));
            leave(&mut v, -34.0, base + 0.1);
            out.push(v);
        }
    }
    // 2. Midt på: forbi prosessoren og ut bak. En luftkjøler får luften
    //    gjennom lamellene.
    let mid = intake.get(intake.len() / 2).copied().unwrap_or((sock[1], 10.0));
    let lanes: &[f64] = if cfg.aio { &[12.0] } else { &[26.0, -26.0] };
    for dy in lanes {
        let mut v = enter((mid.0 + dy * 0.5, mid.1 + 6.0));
        if cfg.aio {
            v.push(w(Layer::Frame, sock[0] + 104.0, sock[1] + dy, 40.0, base));
            v.push(w(Layer::Cooler, sock[0], sock[1] + dy + 14.0, sock[2] + 78.0, base + 0.16));
        } else {
            let z = sock[2] + 91.0;
            v.push(w(Layer::Cooler, sock[0] + 72.0, sock[1] + dy, z, base));
            v.push(w(Layer::Cooler, sock[0] + 26.0, sock[1] + dy, z, base + 0.05));
            v.push(w(Layer::Cooler, sock[0] - 26.0, sock[1] + dy, z, 0.72));
        }
        leave(&mut v, if cfg.aio { 18.0 } else { dy * 0.8 }, if cfg.aio { base + 0.3 } else { 0.85 });
        out.push(v);
    }
    // 3. Øverst: opp gjennom radiatoren i toppen, ellers over kjøleren og ut.
    if let Some(&high) = intake.last().filter(|_| intake.len() > 1) {
        if let Some((back_most, front_most)) = columns.first().zip(columns.last()) {
            let mut v = enter((high.0, high.1 + 8.0));
            v.push(w(Layer::Frame, front_most.0 + 34.0, high.0 + 6.0, 18.0, base));
            rise(&mut v, *front_most, base + 0.05);
            out.push(v);
            // Litt av den midterste luften trekkes opp bakerst.
            let mut v = enter((mid.0 - 24.0, mid.1 + 30.0));
            v.push(w(Layer::Frame, (sock[0] + 92.0).max(back_most.0 + 84.0), sock[1] - 24.0, 58.0, base + 0.05));
            v.push(w(Layer::Frame, back_most.0 + 20.0, sock[1] + 26.0, 56.0, base + 0.25));
            rise(&mut v, *back_most, base + 0.3);
            out.push(v);
        } else {
            let mut v = enter((high.0 + 8.0, high.1 - 4.0));
            v.push(w(Layer::Frame, sock[0] + 60.0, (high.0 + 12.0).min(top - 34.0), 22.0, base));
            leave(&mut v, 44.0, base + 0.2);
            out.push(v);
        }
    }
    // 4. Rommet nederst: strømforsyningen trekker luften ned ovenfra og blåser
    //    den ut bak.
    let p = layout::psu_center(c);
    let y = p[1] + layout::PSU[1] / 2.0;
    let roof = if cfg.shroud { c.shroud_y - 5.0 } else { y + 34.0 };
    let z = p[2] + layout::PSU[2] / 2.0 - 24.0;
    out.push(vec![
        w(Layer::Front, front + OUT, y - 6.0, z + 34.0, 0.0),
        w(Layer::Front, front + 22.0, y - 6.0, z + 34.0, 0.0),
        w(Layer::Frame, front - 96.0, roof, z + 22.0, 0.0),
        w(Layer::Psu, p[0] + 62.0, roof, z, 0.05),
        w(Layer::Psu, p[0] + 18.0, y - 12.0, z, 0.15),
        w(Layer::Psu, p[0] - 34.0, p[1], z, 0.42),
        w(Layer::Psu, back - 6.0, p[1], z, 0.5),
        w(Layer::Psu, back - OUT, p[1], z, 0.55),
    ]);
    out
}

/// Et punkt på en ferdig kurve: stedet, varmen og avstanden fra starten.
#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub p: Vec3,
    pub warm: f32,
    pub along: f32,
}

/// En jevn kurve gjennom punktene (sentripetal Catmull-Rom, som aldri lager
/// sløyfer), med omtrent `step` mm mellom punktene.
pub fn curve(pts: &[(Vec3, f64)], step: f32) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::new();
    if pts.len() < 2 {
        return out;
    }
    let at = |i: isize| -> Vec3 {
        let n = pts.len() as isize;
        if i < 0 {
            pts[0].0 * 2.0 - pts[1].0
        } else if i >= n {
            pts[(n - 1) as usize].0 * 2.0 - pts[(n - 2) as usize].0
        } else {
            pts[i as usize].0
        }
    };
    let mut push = |p: Vec3, warm: f32| {
        let along = out.last().map_or(0.0, |q| q.along + q.p.distance(p));
        if out.last().is_none_or(|q| q.p.distance_squared(p) > 1e-4) {
            out.push(Point { p, warm, along });
        }
    };
    for i in 0..pts.len() - 1 {
        let (p0, p1, p2, p3) = (at(i as isize - 1), at(i as isize), at(i as isize + 1), at(i as isize + 2));
        let gap = |a: Vec3, b: Vec3| a.distance(b).sqrt().max(1e-3);
        let (t0, t1) = (0.0, gap(p0, p1));
        let t2 = t1 + gap(p1, p2);
        let t3 = t2 + gap(p2, p3);
        let n = (p1.distance(p2) * 1.25 / step).ceil().max(1.0) as usize;
        for k in 0..n {
            let u = k as f32 / n as f32;
            let t = t1 + (t2 - t1) * u;
            let mix = |a: Vec3, b: Vec3, ta: f32, tb: f32| a * ((tb - t) / (tb - ta)) + b * ((t - ta) / (tb - ta));
            let (a1, a2, a3) = (mix(p0, p1, t0, t1), mix(p1, p2, t1, t2), mix(p2, p3, t2, t3));
            let (b1, b2) = (mix(a1, a2, t0, t2), mix(a2, a3, t1, t3));
            push(mix(b1, b2, t1, t2), (pts[i].1 + (pts[i + 1].1 - pts[i].1) * f64::from(u)) as f32);
        }
    }
    push(pts[pts.len() - 1].0, pts[pts.len() - 1].1 as f32);
    out
}

/// Linjene i 3D når glideren står på `e`.
pub fn lines(c: &Case, cfg: &Config, e: f64) -> Vec<Vec<Point>> {
    streams(c, cfg)
        .into_iter()
        .map(|s| {
            let pts: Vec<(Vec3, f64)> = s.iter().map(|w| (layout::layer_matrix(w.layer, cfg, c, e).transform_point3(Vec3::new(w.p[0] as f32, w.p[1] as f32, w.p[2] as f32)), w.warm)).collect();
            curve(&pts, 7.0)
        })
        .collect()
}

/// Tall per hjørne i [`ribbons`].
pub const STRIDE: usize = 10;

/// Båndene pilene tegnes i. Hvert punkt blir to hjørner som skyggeleggeren
/// skyver til hver sin side, mot kameraet: sted, retning, side, avstand langs
/// linjen, avstand til enden, og hvor varm luften er.
pub fn ribbons(lines: &[Vec<Point>]) -> (Vec<f32>, Vec<u32>) {
    let (mut v, mut idx) = (Vec::new(), Vec::new());
    for l in lines.iter().filter(|l| l.len() > 1) {
        let end = l[l.len() - 1].along;
        for (i, p) in l.iter().enumerate() {
            let t = (l[(i + 1).min(l.len() - 1)].p - l[i.saturating_sub(1)].p).normalize_or(Vec3::X);
            let base = (v.len() / STRIDE) as u32;
            for side in [-1.0f32, 1.0] {
                v.extend_from_slice(&[p.p.x, p.p.y, p.p.z, t.x, t.y, t.z, side, p.along, end - p.along, p.warm]);
            }
            if i > 0 {
                idx.extend_from_slice(&[base - 2, base - 1, base, base - 1, base + 1, base]);
            }
        }
    }
    (v, idx)
}

#[cfg(test)]
mod tests {
    use super::super::{Found, Setup};
    use super::*;

    fn setups() -> Vec<Config> {
        let mut v = Vec::new();
        for form in ["atx", "matx", "itx"] {
            for cooler in ["aio-push-pull", "aio-single", "air"] {
                for place in ["top", "front", "rear"] {
                    for radiator in [120, 240, 280, 360] {
                        if place == "rear" && radiator != 120 { continue; }
                        for gpu in ["none", "2", "3"] {
                            for shroud in [true, false] {
                                v.push(Config::resolve(&Setup { form: form.into(), cooler: cooler.into(), placement: place.into(), radiator, gpu: gpu.into(), shroud, ..Default::default() }, &Found::default()));
                            }
                        }
                    }
                }
            }
        }
        v
    }

    fn has(s: &Stream, l: Layer) -> bool {
        s.iter().any(|w| w.layer == l)
    }

    #[test]
    fn luften_gaar_inn_foran_og_ut_bak_eller_i_toppen() {
        for cfg in setups() {
            let c = layout::case(cfg.form);
            let all = streams(&c, &cfg);
            assert!((3..=8).contains(&all.len()), "{cfg:?}: {} linjer", all.len());
            for s in &all {
                let (a, b) = (s[0], s[s.len() - 1]);
                assert!(a.p[0] > c.l / 2.0 + 40.0 && a.warm == 0.0, "{cfg:?}: inntaket står foran og er kjølig");
                assert!(b.p[0] < -c.l / 2.0 - 40.0 || b.p[1] > c.h / 2.0 + 40.0, "{cfg:?}: eksosen går ut bak eller opp");
                assert!(s.windows(2).all(|w| w[1].warm >= w[0].warm - 1e-9), "{cfg:?}: luften kjøles ikke på veien: {s:?}");
                assert!(s.iter().all(|w| (0.0..=1.0).contains(&w.warm)));
            }
            assert_eq!(all.iter().any(|s| has(s, Layer::FanRear)), cfg.mount != Mount::Rear);
            if cfg.mount == Mount::Rear {
                for line in all.iter().filter(|s| !has(s, Layer::Psu)) {
                    let pos = line.iter().position(|p| p.layer == Layer::Push).unwrap();
                    assert_eq!(line[pos + 1].layer, Layer::Rad);
                    assert_eq!(has(line, Layer::Pull), cfg.push_pull);
                    assert!(line[pos..].windows(2).all(|w| w[0].p[0] > w[1].p[0]));
                }
            }
            assert!(all.iter().any(|s| has(s, Layer::Psu)));
        }
    }

    #[test]
    fn linjene_foelger_kjoeleren_og_plasseringen() {
        for cfg in setups() {
            let c = layout::case(cfg.form);
            let all = streams(&c, &cfg);
            let up = all.iter().filter(|s| has(s, Layer::Top)).count();
            let through = |l: Layer| all.iter().filter(|s| has(s, l)).count();
            assert_eq!(through(Layer::Gpu) > 0, cfg.gpu_fans > 0, "{cfg:?}");
            if cfg.aio && cfg.mount == Mount::Top {
                assert!(up >= 2, "{cfg:?}: varm luft går opp gjennom radiatoren");
                assert_eq!(through(Layer::Pull) > 0, cfg.push_pull, "{cfg:?}: bare push-pull har vifter over");
                assert!(all.iter().filter(|s| has(s, Layer::Top)).all(|s| s[s.len() - 1].warm > 0.9));
            } else {
                assert_eq!(up, 0, "{cfg:?}: ingenting blåser opp uten vifter der");
            }
            if cfg.mount != Mount::Top {
                let rad = all.iter().filter(|s| has(s, Layer::Rad)).count();
                assert_eq!(rad, all.len() - 1, "{cfg:?}: alt utenom strømforsyningen går gjennom radiatoren");
            }
            if !cfg.aio {
                let s = all.iter().find(|s| has(s, Layer::Cooler)).expect("tårnet får luft");
                let k = s.iter().filter(|w| w.layer == Layer::Cooler).collect::<Vec<_>>();
                assert!(k[k.len() - 1].warm - k[0].warm > 0.4 && k[0].p[0] > k[k.len() - 1].p[0], "{cfg:?}: luften varmes gjennom lamellene, bakover");
            }
        }
    }

    #[test]
    fn linjene_holder_seg_i_kabinettet_mellom_inntak_og_eksos() {
        let mut bad = Vec::new();
        for cfg in setups() {
            let c = layout::case(cfg.form);
            for l in lines(&c, &cfg, 0.0) {
                assert!(l.windows(2).all(|w| w[1].along > w[0].along && w[0].p.distance(w[1].p) < 12.0));
                for p in &l {
                    assert!(p.p.is_finite() && p.p.z.abs() < c.w as f32 / 2.0 - 4.0, "{cfg:?}: {p:?} er utenfor sidene");
                    assert!(p.p.y > -c.h as f32 / 2.0 + 4.0, "{cfg:?}: {p:?} går gjennom bunnen");
                }
                // Ingen brå knekk: retningen snur aldri mer enn 45° mellom to punkter.
                for w in l.windows(3) {
                    let (a, b) = ((w[1].p - w[0].p).normalize(), (w[2].p - w[1].p).normalize());
                    if a.dot(b) < 0.7 {
                        bad.push(format!("{:?} {} aio {} topp {} gpu {} deksel {}: {:?} {:.2}", cfg.form, cfg.radiator, cfg.aio, cfg.mount == Mount::Top, cfg.gpu_fans, cfg.shroud, w[1].p, a.dot(b)));
                    }
                }
            }
        }
        bad.dedup();
        assert!(bad.is_empty(), "knekk: {bad:#?}");
    }

    #[test]
    fn linjene_foelger_lagene_naar_delene_skilles() {
        let cfg = Config::default();
        let c = layout::case(cfg.form);
        let (a, b) = (lines(&c, &cfg, 0.0), lines(&c, &cfg, 1.0));
        assert_eq!(a.len(), b.len());
        let top = |l: &[Vec<Point>]| l.iter().flatten().map(|p| p.p.y).fold(f32::MIN, f32::max);
        assert!(top(&b) > top(&a) + 100.0, "eksosen følger toppen opp");
    }

    #[test]
    fn baandene_har_to_hjoerner_per_punkt() {
        let cfg = Config::default();
        let l = lines(&layout::case(cfg.form), &cfg, 0.0);
        let (v, idx) = ribbons(&l);
        let n: usize = l.iter().map(Vec::len).sum();
        assert_eq!(v.len(), n * 2 * STRIDE);
        assert_eq!(idx.len(), (n - l.len()) * 6);
        assert!(idx.iter().all(|i| (*i as usize) < n * 2) && v.iter().all(|x| x.is_finite()));
        assert!(ribbons(&[]).1.is_empty());
    }
}
