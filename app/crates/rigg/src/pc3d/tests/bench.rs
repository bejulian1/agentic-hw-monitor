//! Ytelsen til PC-visningen, målt (`#[ignore]`, kjøres bare når noen ber om det):
//!
//! ```text
//! RIGG_BENCH_DIR=/mappe cargo test --release -p rigg pc3d::bench -- --ignored --nocapture --test-threads=1
//! ```
//!
//! Tidene er de laveste og medianen av mange gjentak, så en travel maskin
//! gjør minst mulig utslag. GL-delen bruker en egen EGL-kontekst uten vindu,
//! teller de virkelige GL-kallene, og kan lagre bildene (`RIGG_BENCH_DIR`) og
//! sammenligne dem piksel for piksel med en tidligere kjøring
//! (`RIGG_BENCH_REF`).

use super::*;
use std::ffi::{CStr, c_char, c_void};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering::Relaxed};
use std::time::Instant;

const SIZE: (i32, i32) = (1024, 640);

// ---------------------------------------------------------------- tid

fn thread_cpu() -> f64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: gyldig peker til en lokal timespec.
    unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) };
    t.tv_sec as f64 * 1e3 + t.tv_nsec as f64 / 1e6
}

/// (laveste veggtid, median veggtid, laveste prosessortid) i ms.
fn time(n: usize, mut f: impl FnMut()) -> (f64, f64, f64) {
    let (mut wall, mut cpu) = (Vec::with_capacity(n), f64::INFINITY);
    f();
    for _ in 0..n {
        let (t, c) = (Instant::now(), thread_cpu());
        f();
        cpu = cpu.min(thread_cpu() - c);
        wall.push(t.elapsed().as_secs_f64() * 1e3);
    }
    wall.sort_by(f64::total_cmp);
    (wall[0], wall[n / 2], cpu)
}

fn row(name: &str, t: (f64, f64, f64)) {
    println!("BENCH {name:<46} min {:>9.3} ms  median {:>9.3} ms  cpu {:>9.3} ms", t.0, t.1, t.2);
}

// ---------------------------------------------------------------- oppsettene

fn found() -> Found {
    Found { gpu: Some("NVIDIA GeForce RTX 3080".into()), gpu_fans: Some(3), disks: Some([1, 2, 3]) }
}

fn labels() -> Labels {
    let d = |m: &str, s: &str| DiskLabel { model: m.into(), size: s.into() };
    Labels {
        board: "ROG STRIX X470-F".into(),
        board_vendor: "ASUS".into(),
        cpu: "AMD Ryzen 7 5800X3D".into(),
        gpu: "NVIDIA GeForce RTX 3080".into(),
        chipset: "X470".into(),
        psu: "Corsair CS650M".into(),
        psu_w: 650,
        disks: [vec![d("Samsung 980", "1 TB")], vec![d("Crucial MX500", "500 GB"), d("Samsung 860", "1 TB")], vec![d("ST4000DM004", "4 TB"), d("WD40EZRZ", "4 TB"), d("ST2000", "2 TB")]],
    }
}

fn heat() -> Heat {
    Heat { cpu: Some(58.0), gpu: Some(71.0), disks: [vec![Some(47.0)], vec![Some(31.0), None], vec![Some(36.0), Some(39.0), None]] }
}

fn cfg(patch: serde_json::Value) -> Config {
    Config::resolve(&Setup::default().merge(&patch).unwrap(), &found())
}

fn openable(c: &Config) -> Vec<Target> {
    c.comps().into_iter().map(Target::from).filter(|t| t.inside() == Some(*t)).collect()
}

fn dir() -> Option<std::path::PathBuf> {
    let d = std::path::PathBuf::from(std::env::var_os("RIGG_BENCH_DIR")?);
    std::fs::create_dir_all(&d).ok()?;
    Some(d)
}

/// Lagrer bildet, og sammenligner det med det fra en tidligere kjøring.
fn keep(name: &str, w: i32, h: i32, rgba: &[u8]) {
    if let Some(d) = dir() {
        let mut out = format!("P7\nWIDTH {w}\nHEIGHT {h}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n").into_bytes();
        out.extend_from_slice(rgba);
        std::fs::write(d.join(format!("{name}.pam")), out).unwrap();
    }
    let Some(old) = std::env::var_os("RIGG_BENCH_REF").and_then(|r| std::fs::read(std::path::Path::new(&r).join(format!("{name}.pam"))).ok()) else { return };
    let old = &old[old.len() - rgba.len()..];
    let (mut max, mut over, mut any) = (0u8, 0usize, 0usize);
    for (a, b) in rgba.chunks_exact(4).zip(old.chunks_exact(4)) {
        let d = a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0);
        max = max.max(d);
        any += usize::from(d > 0);
        over += usize::from(d > 4);
    }
    println!("DIFF  {name:<46} ulike {any:>7}  over 4: {over:>6}  største {max:>3}  av {}", rgba.len() / 4);
}

// ---------------------------------------------------------------- bygging

#[test]
#[ignore = "måling"]
fn bygging_og_teksturer() {
    let c = cfg(serde_json::json!({}));
    let l = labels();
    row("modell: hele PC-en", time(15, || drop(std::hint::black_box(model::build(&c)))));
    let list = openable(&c);
    for t in &list {
        let k = inside::plan(*t, &c, &l);
        row(&format!("innside: {:?}", t.comp), time(9, || drop(std::hint::black_box(inside::shape::build(&k, &c)))));
    }
    row("innside: alle", time(7, || {
        for t in &list {
            let k = inside::plan(*t, &c, &l);
            drop(std::hint::black_box(inside::shape::build(&k, &c)));
        }
    }));
    let case = layout::case(c.form);
    row("slanger og kabler", time(40, || drop(std::hint::black_box(model::ropes(&case, &c, 0.5)))));
    row("teksturer: alle", time(9, || drop(std::hint::black_box(textures::all(&c, &case.board, &l)))));
    row("tekstur: pumpeskjermen", time(40, || drop(std::hint::black_box(textures::lcd(Some("54 °C"), [0.5; 3])))));
    row("2D: kretskortet 5 px/mm", time(9, || drop(std::hint::black_box(textures::board_surface(&case.board, c.green, &l, 5.0)))));
    for i in textures::all(&c, &case.board, &l).iter().chain(textures::lcd(Some("54 °C"), [0.5; 3]).iter()) {
        keep(&format!("tex-{:?}", i.tex), i.w, i.h, &i.rgba);
    }
}

// ---------------------------------------------------------------- 2D

#[test]
#[ignore = "måling"]
fn flat_tegning() {
    let (w, h) = (1000.0, 640.0);
    let c = cfg(serde_json::json!({}));
    let air = cfg(serde_json::json!({"cooler": "air", "pcb": "green"}));
    let hdd: Target = Comp::Hdd.into();
    let psu: Target = Comp::Psu.into();
    let board: Target = Comp::Board.into();
    let gpu: Target = Comp::Gpu.into();
    for (name, c, e, open, sel) in [
        ("samlet", &c, 0.0, None, None),
        ("eksplodert", &c, 1.0, None, Some(hdd)),
        ("luft", &air, 0.0, None, None),
        ("psu", &c, 1.0, Some(psu), None),
        ("hovedkort", &c, 1.0, Some(board), None),
        ("gpu", &c, 1.0, Some(gpu), None),
        ("termisk", &c, 0.0, None, None),
        ("termisk-eksplodert", &c, 1.0, None, None),
        ("termisk-luft", &air, 0.0, None, None),
        ("termisk-gpu", &c, 1.0, Some(gpu), None),
    ] {
        let mut s = flat::bench_state(c, &labels(), e, open, sel);
        if name.starts_with("termisk") {
            flat::bench_thermal(&mut s, heat());
        }
        let paint = |s: &mut flat::State| {
            let surf = gtk::cairo::ImageSurface::create(gtk::cairo::Format::ARgb32, w as i32, h as i32).unwrap();
            let cr = gtk::cairo::Context::new(&surf).unwrap();
            flat::paint(s, &cr, w, h, Some(1.0));
            drop(cr);
            surf
        };
        // Alt tegnes, som når innholdet eller utsnittet er endret.
        row(&format!("2D: {name}"), time(30, || {
            flat::forget(&mut s);
            drop(std::hint::black_box(paint(&mut s)));
        }));
        // Som når glideren dras: utsnittet er nytt i hvert bilde.
        for (what, rough) in [("nytt utsnitt, ferdig", false), ("nytt utsnitt, i bevegelse", true)] {
            flat::set_rough(&mut s, rough);
            let mut f = 0.98;
            row(&format!("2D: {name}, {what}"), time(30, || {
                f += 1e-4;
                flat::nudge(&mut s, f, w, h);
                drop(std::hint::black_box(paint(&mut s)));
            }));
        }
        flat::set_rough(&mut s, false);
        flat::nudge(&mut s, 1.0, w, h);
        // Bare markeringen er endret.
        row(&format!("2D: {name}, peker over"), time(30, || drop(std::hint::black_box(paint(&mut s)))));
        let img = textures::finish_for_bench(paint(&mut s));
        keep(&format!("flat-{name}"), img.0, img.1, &img.2);
    }
}

// ---------------------------------------------------------------- GL uten vindu

macro_rules! counted {
    ($($f:ident $gl:literal ($($a:ident: $t:ty),*) $c:ident;)*) => {
        $(
            #[allow(non_snake_case)]
            mod $f {
                use super::*;
                pub static REAL: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
                pub unsafe extern "system" fn call($($a: $t),*) {
                    $c.fetch_add(1, Relaxed);
                    // SAFETY: REAL er funksjonen driveren ga for samme navn og signatur.
                    unsafe { std::mem::transmute::<*mut c_void, unsafe extern "system" fn($($t),*)>(REAL.load(Relaxed))($($a),*) }
                }
            }
        )*
        fn wrap_gl(name: &CStr, real: *const c_void) -> *const c_void {
            $(
                if name.to_bytes() == $gl.as_bytes() && !real.is_null() {
                    $f::REAL.store(real.cast_mut(), Relaxed);
                    return $f::call as *const c_void;
                }
            )*
            real
        }
    };
}

static DRAWS: AtomicU64 = AtomicU64::new(0);
static STATE: AtomicU64 = AtomicU64::new(0);

counted! {
    draw_elements "glDrawElements" (a: u32, b: i32, c: u32, d: *const c_void) DRAWS;
    draw_arrays "glDrawArrays" (a: u32, b: i32, c: i32) DRAWS;
    draw_inst "glDrawElementsInstanced" (a: u32, b: i32, c: u32, d: *const c_void, e: i32) DRAWS;
    draw_range "glDrawRangeElements" (a: u32, b: u32, c: u32, d: i32, e: u32, f: *const c_void) DRAWS;
    use_program "glUseProgram" (a: u32) STATE;
    bind_vao "glBindVertexArray" (a: u32) STATE;
    bind_tex "glBindTexture" (a: u32, b: u32) STATE;
    active_tex "glActiveTexture" (a: u32) STATE;
    bind_buf "glBindBuffer" (a: u32, b: u32) STATE;
    bind_range "glBindBufferRange" (a: u32, b: u32, c: u32, d: isize, e: isize) STATE;
    bind_base "glBindBufferBase" (a: u32, b: u32, c: u32) STATE;
    buf_data "glBufferData" (a: u32, b: isize, c: *const c_void, d: u32) STATE;
    buf_sub "glBufferSubData" (a: u32, b: isize, c: isize, d: *const c_void) STATE;
    u1f "glUniform1f" (a: i32, b: f32) STATE;
    u1i "glUniform1i" (a: i32, b: i32) STATE;
    u1ui "glUniform1ui" (a: i32, b: u32) STATE;
    u2fv "glUniform2fv" (a: i32, b: i32, c: *const f32) STATE;
    u3fv "glUniform3fv" (a: i32, b: i32, c: *const f32) STATE;
    u4fv "glUniform4fv" (a: i32, b: i32, c: *const f32) STATE;
    um3 "glUniformMatrix3fv" (a: i32, b: i32, c: u8, d: *const f32) STATE;
    um4 "glUniformMatrix4fv" (a: i32, b: i32, c: u8, d: *const f32) STATE;
    enable "glEnable" (a: u32) STATE;
    disable "glDisable" (a: u32) STATE;
    bind_fbo "glBindFramebuffer" (a: u32, b: u32) STATE;
}

type Proc = unsafe extern "C" fn();

/// En GLES 3-kontekst uten flate på det første EGL-kortet.
pub(crate) struct Egl {
    get: unsafe extern "C" fn(*const c_char) -> Option<Proc>,
}

impl Egl {
    fn sym(&self, n: &CStr) -> *const c_void {
        // SAFETY: navnet er en gyldig C-streng.
        unsafe { (self.get)(n.as_ptr()) }.map_or(std::ptr::null(), |f| f as *const c_void)
    }

    pub(crate) fn new() -> Option<Egl> {
        type Ptr = *mut c_void;
        // SAFETY: signaturene er de fra EGL 1.5; pekerne er lokale og gyldige.
        unsafe {
            let lib = libc::dlopen(c"libEGL.so.1".as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL);
            if lib.is_null() {
                return None;
            }
            let get = libc::dlsym(lib, c"eglGetProcAddress".as_ptr());
            let e = Egl { get: std::mem::transmute::<Ptr, unsafe extern "C" fn(*const c_char) -> Option<Proc>>(get) };
            let f = |n: &CStr| {
                let p = libc::dlsym(lib, n.as_ptr());
                if p.is_null() { e.sym(n).cast_mut() } else { p }
            };
            let devices: unsafe extern "C" fn(i32, *mut Ptr, *mut i32) -> u32 = std::mem::transmute(f(c"eglQueryDevicesEXT"));
            let display: unsafe extern "C" fn(u32, Ptr, *const i32) -> Ptr = std::mem::transmute(f(c"eglGetPlatformDisplayEXT"));
            let init: unsafe extern "C" fn(Ptr, *mut i32, *mut i32) -> u32 = std::mem::transmute(f(c"eglInitialize"));
            let bind: unsafe extern "C" fn(u32) -> u32 = std::mem::transmute(f(c"eglBindAPI"));
            let choose: unsafe extern "C" fn(Ptr, *const i32, *mut Ptr, i32, *mut i32) -> u32 = std::mem::transmute(f(c"eglChooseConfig"));
            let create: unsafe extern "C" fn(Ptr, Ptr, Ptr, *const i32) -> Ptr = std::mem::transmute(f(c"eglCreateContext"));
            let current: unsafe extern "C" fn(Ptr, Ptr, Ptr, Ptr) -> u32 = std::mem::transmute(f(c"eglMakeCurrent"));
            let (mut list, mut n) = ([std::ptr::null_mut(); 8], 0);
            devices(8, list.as_mut_ptr(), &mut n);
            for d in &list[..n.max(0) as usize] {
                let dpy = display(0x313F, *d, std::ptr::null());
                let (mut a, mut b) = (0, 0);
                if dpy.is_null() || init(dpy, &mut a, &mut b) == 0 {
                    continue;
                }
                bind(0x30A0);
                let (mut conf, mut m) = (std::ptr::null_mut(), 0);
                choose(dpy, [0x3040, 0x40, 0x3033, 1, 0x3038].as_ptr(), &mut conf, 1, &mut m);
                let ctx = create(dpy, conf, std::ptr::null_mut(), [0x3098, 3, 0x3038].as_ptr());
                if !ctx.is_null() && current(dpy, std::ptr::null_mut(), std::ptr::null_mut(), ctx) != 0 {
                    return Some(e);
                }
            }
            None
        }
    }

    pub(crate) fn context(&self, count: bool) -> glow::Context {
        // SAFETY: konteksten er gjeldende i denne tråden.
        unsafe { glow::Context::from_loader_function_cstr(|n| if count { wrap_gl(n, self.sym(n)) } else { self.sym(n) }) }
    }
}

/// Alt som trengs for å tegne ett oppsett, slik `PcView` gjør det.
struct Rig {
    r: Renderer,
    s: Scene,
    inner: Option<Inner>,
    v: View,
    ropes: Vec<Comp>,
}

impl Rig {
    fn new(egl: &Egl, c: &Config, open: Option<Target>, explode: f64, hide: Hide) -> Rig {
        let mut r = Renderer::new(egl.context(true)).unwrap();
        let m = model::build(c);
        let l = labels();
        r.set_model(&batch_of(&m, 0), &model::palette(c)).unwrap();
        for i in textures::all(c, &m.case.board, &l) {
            r.set_texture(&i).unwrap();
        }
        r.set_texture(&textures::lcd(Some("54 °C"), [0.55, 0.57, 0.6]).unwrap()).unwrap();
        let s = Scene::new(c, &m);
        let mut v = View::new();
        v.motion = Level::Off;
        v.aspect = SIZE.0 as f32 / SIZE.1 as f32;
        v.led = [0.5, 0.52, 0.55];
        v.set_hide(hide);
        v.set_explode(explode, true);
        let inner = open.map(|t| {
            let plan = inside::plan(t, c, &l);
            let m = inside::shape::build(&plan, c);
            let k = Inner::new(c, plan, &m);
            r.set_inner(&batch_of(&m, batch::INNER)).unwrap();
            v.open = Some(t);
            v.enter(&k);
            v.inner_e = v.inner_goal;
            k
        });
        let mut rig = Rig { r, s, inner, v, ropes: Vec::new() };
        rig.sync_ropes();
        rig.v.fit(World { s: &rig.s, inner: rig.inner.as_ref() });
        rig.v.cam = rig.v.goal;
        rig
    }

    fn thermal(&mut self) {
        let v = &mut self.v;
        (v.thermal, v.airflow, v.heat_in, v.flow_in) = (true, true, 1.0, 1.0);
        v.heat = heat();
        let (verts, idx) = flow::ribbons(&flow::lines(&self.s.case, &self.s.cfg, v.explode));
        self.r.set_flow(&verts, &idx);
        self.v.fit(World { s: &self.s, inner: self.inner.as_ref() });
        self.v.cam = self.v.goal;
    }

    fn sync_ropes(&mut self) {
        let (comps, b) = ropes_of(&self.s, self.v.explode);
        self.r.set_ropes(&b).unwrap();
        self.ropes = comps;
    }

    fn frame(&self) -> (Frame, Vec<Target>) {
        self.v.frame(World { s: &self.s, inner: self.inner.as_ref() }, &self.ropes, SIZE.0, SIZE.1, 1.0)
    }
}

/// Vifter som regnes som gjemt, skal ikke synes når de går.
#[test]
#[ignore = "måling"]
fn gjemte_vifter() {
    use glow::HasContext;
    let Some(egl) = Egl::new() else { return };
    let gl = egl.context(false);
    // SAFETY: konteksten er gjeldende; ressursene lever ut testen.
    unsafe {
        let fbo = gl.create_framebuffer().ok();
        gl.bind_framebuffer(glow::FRAMEBUFFER, fbo);
        let rb = gl.create_renderbuffer().unwrap();
        gl.bind_renderbuffer(glow::RENDERBUFFER, Some(rb));
        gl.renderbuffer_storage(glow::RENDERBUFFER, glow::RGBA8, SIZE.0, SIZE.1);
        gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::RENDERBUFFER, Some(rb));
    }
    let c = cfg(serde_json::json!({}));
    for e in [0.0, 1.0] {
        let mut k = Rig::new(&egl, &c, None, e, Hide::Glass);
        for (yaw, pitch) in [(33.0, 15.0), (0.0, 3.0), (82.0, 8.0), (16.0, 66.0), (-62.0, 14.0), (120.0, 30.0), (180.0, 5.0), (33.0, -5.0), (0.0, -20.0), (120.0, -40.0)] {
            (k.v.cam.yaw, k.v.cam.pitch) = (yaw, pitch);
            let shown = k.v.wheels_shown(World { s: &k.s, inner: None });
            let mut shot = |a: f32, only: bool| {
                k.v.wheels.angle = std::array::from_fn(|i| if shown[i] != only { a } else { 0.0 });
                k.r.render(&k.v.frame(World { s: &k.s, inner: None }, &k.ropes, SIZE.0, SIZE.1, 1.0).0, SIZE.0, SIZE.1);
                let mut px = vec![0u8; (SIZE.0 * SIZE.1 * 4) as usize];
                // SAFETY: bufferen er stor nok, og konteksten er gjeldende.
                unsafe { gl.read_pixels(0, 0, SIZE.0, SIZE.1, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut px))) };
                px
            };
            let base = shot(0.0, true);
            let mut n = |only: bool| shot(0.3, only).chunks_exact(4).zip(base.chunks_exact(4)).filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) > 4)).count();
            println!("SYN   e {e} yaw {yaw} pitch {pitch} {shown:?}: gjemte {} piksler, synlige {}", n(true), n(false));
        }
    }
}

#[test]
#[ignore = "måling"]
fn tredje_dimensjon() {
    use glow::HasContext;
    let Some(egl) = Egl::new() else {
        println!("BENCH ingen EGL-kontekst uten vindu her");
        return;
    };
    let gl = egl.context(false);
    // SAFETY: konteksten er gjeldende; ressursene lever ut testen.
    let fbo = unsafe {
        println!("BENCH tegnet av {}", gl.get_parameter_string(glow::RENDERER));
        let fbo = gl.create_framebuffer().ok();
        gl.bind_framebuffer(glow::FRAMEBUFFER, fbo);
        let rb = gl.create_renderbuffer().unwrap();
        gl.bind_renderbuffer(glow::RENDERBUFFER, Some(rb));
        gl.renderbuffer_storage(glow::RENDERBUFFER, glow::RGBA8, SIZE.0, SIZE.1);
        gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::RENDERBUFFER, Some(rb));
        fbo
    };
    let std = cfg(serde_json::json!({}));
    let front = cfg(serde_json::json!({"placement": "front", "color": "white", "pcb": "green"}));
    let air = cfg(serde_json::json!({"cooler": "air", "form": "itx", "gpu": "2"}));
    let full = Config::resolve(&Setup::default(), &Found { disks: Some([4, 6, 6]), ..found() });
    let t = |c: Comp| Some(Target::from(c));
    type Scenario<'a> = (&'a str, &'a Config, Option<Target>, f64, Hide, Option<Target>);
    let list: [Scenario; 18] = [
        ("samlet", &std, None, 0.0, Hide::None, None),
        ("apent", &std, None, 0.0, Hide::Glass, None),
        ("eksplodert", &std, None, 1.0, Hide::None, None),
        ("valgt", &std, None, 1.0, Hide::None, t(Comp::Psu)),
        ("fullt", &full, None, 0.5, Hide::None, None),
        ("front", &front, None, 0.0, Hide::Glass, None),
        ("luft-itx", &air, None, 1.0, Hide::None, t(Comp::AirCooler)),
        ("inne-psu", &std, t(Comp::Psu), 1.0, Hide::None, None),
        ("inne-hovedkort", &std, t(Comp::Board), 1.0, Hide::None, None),
        ("inne-gpu", &std, t(Comp::Gpu), 1.0, Hide::None, None),
        ("inne-hdd", &std, t(Comp::Hdd), 1.0, Hide::None, None),
        ("inne-ssd", &std, t(Comp::Ssd), 1.0, Hide::None, None),
        ("inne-nvme", &std, t(Comp::Nvme), 1.0, Hide::None, None),
        ("inne-pumpe", &std, t(Comp::Pump), 1.0, Hide::None, None),
        ("termisk", &std, None, 0.0, Hide::Glass, None),
        ("termisk-eksplodert", &std, None, 1.0, Hide::None, None),
        ("termisk-front", &front, None, 0.0, Hide::Glass, None),
        ("termisk-luft", &air, None, 0.0, Hide::Glass, None),
    ];
    let only = std::env::var("RIGG_BENCH_SCENE").ok();
    for (name, c, open, e, hide, sel) in list {
        if only.as_deref().is_some_and(|o| o != name) {
            continue;
        }
        let mut k = Rig::new(&egl, c, open, e, hide);
        k.v.selected = sel;
        if name.starts_with("termisk") {
            k.thermal();
        }
        // SAFETY: konteksten er gjeldende.
        let done = || unsafe { gl.finish() };
        let f = k.frame();
        k.r.render(&f.0, SIZE.0, SIZE.1);
        done();
        let mut px = vec![0u8; (SIZE.0 * SIZE.1 * 4) as usize];
        // SAFETY: bufferen er stor nok, og konteksten er gjeldende.
        unsafe { gl.read_pixels(0, 0, SIZE.0, SIZE.1, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut px))) };
        let rows: Vec<u8> = px.chunks_exact(SIZE.0 as usize * 4).rev().flatten().copied().collect();
        keep(&format!("gl-{name}"), SIZE.0, SIZE.1, &rows);
        let mut line = String::new();
        for (what, step) in [("med skygge", 0.5), ("uten skygge", 0.0)] {
            k.v.cam.yaw += step;
            let f = k.frame();
            DRAWS.store(0, Relaxed);
            STATE.store(0, Relaxed);
            k.r.render(&f.0, SIZE.0, SIZE.1);
            let _ = write!(line, "{what}: {} tegnekall, {} tilstandskall. ", DRAWS.load(Relaxed), STATE.load(Relaxed));
        }
        println!("COUNT {name:<20} {line}");
        done();
        row(&format!("3D {name}: ramme (CPU)"), time(60, || drop(std::hint::black_box(k.frame()))));
        // Kameraet dreies litt hver gang, som når brukeren drar.
        for (what, step) in [("dreies", 0.5f32), ("står, viftene går", 0.0)] {
            row(&format!("3D {name}: {what}"), time(60, || {
                k.v.cam.yaw += step;
                k.v.wheels.angle.iter_mut().for_each(|a| *a += 0.1);
                let f = k.frame();
                k.r.render(&f.0, SIZE.0, SIZE.1);
                done();
            }));
        }
        row(&format!("3D {name}: zoom og vipp"), time(60, || {
            k.v.cam.pitch += 0.05;
            let f = k.frame();
            k.r.render(&f.0, SIZE.0, SIZE.1);
            done();
        }));
        if open.is_none() && e > 0.0 {
            row(&format!("3D {name}: eksploderes"), time(40, || {
                k.v.explode = if k.v.explode > 0.5 { 0.4 } else { 0.6 };
                k.sync_ropes();
                let f = k.frame();
                k.r.render(&f.0, SIZE.0, SIZE.1);
                done();
            }));
        }
        // Hele veien til GTK når vinduet tegnes med cairo: tegnet, lest tilbake
        // og delt i ruter.
        let mut tiles = screen::Tiles::default();
        let mut last: Option<Frame> = None;
        for (what, step, fan) in [("vist, dreies", 0.5f32, 0.1f32), ("vist, viftene går", 0.0, 0.1), ("vist, ingenting endret", 0.0, 0.0)] {
            let mut n = 0;
            row(&format!("3D {name}: {what}"), time(40, || {
                k.v.cam.yaw += step;
                k.v.wheels.angle.iter_mut().for_each(|a| *a += fan);
                let f = k.frame().0;
                n = tiles.update(&mut k.r, &f, last.as_ref(), SIZE, false).unwrap();
                last = Some(f);
            }));
            println!("COUNT {name:<20} {what}: {n} ruter byttet");
        }
        // SAFETY: konteksten er gjeldende.
        unsafe { gl.bind_framebuffer(glow::FRAMEBUFFER, fbo) };
        let f = k.frame();
        row(&format!("3D {name}: plukking"), time(60, || {
            std::hint::black_box(k.r.pick(&f.0, 500, 320, SIZE.0, SIZE.1));
        }));
        k.r.destroy();
    }
}
