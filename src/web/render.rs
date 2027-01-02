//! Draws a frame: sky, bodies, orbits, swarms, rings, glows and markers.

use super::gl::{self, Program, NOISE};
use crate::astro;
use crate::belts;
use crate::camera::Camera;
use crate::catalog::{Kind, Motion, OrbitSpec, Shade, Spin, BODIES};
use crate::mesh;
use crate::sim::{self, Sim};
use glam::{DVec3, Mat3, Vec3};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{HtmlImageElement, WebGl2RenderingContext as GL, WebGlBuffer, WebGlTexture, WebGlVertexArrayObject};

const NEAR: f32 = 1e-5;
const FAR: f32 = 1e6;
/// Floats per marker record: position (3), colour (3), size, shape.
const MARKER_FLOATS: usize = 8;
/// What lights the Moon in Earth's umbra, as a share of full sunlight on its
/// albedo: a dim copper, about a quarter as bright in red as the full Moon
/// and a tenth in green, which is how a total lunar eclipse photographs.
/// Sunlight at the Moon is really some ten thousand times fainter in the
/// umbra, which drawn as it is would be black.
const LUNAR_UMBRA: [f32; 3] = [0.3, 0.085, 0.035];

struct Mesh {
    vao: WebGlVertexArrayObject,
    count: i32,
}

/// An orbit drawn as a line loop. Its buffer is refilled in place as the
/// orbit drifts, so no GPU objects are created after the first build.
struct OrbitLine {
    vao: WebGlVertexArrayObject,
    buf: WebGlBuffer,
    count: i32,
    around: usize,
    /// The date the line was computed for.
    days: f64,
    /// Simulated days it may lag the date before it is recomputed: infinite
    /// for an orbit that never changes, so is never recomputed.
    refresh: f64,
    /// False for a hyperbola, drawn as an open arc.
    closed: bool,
}

/// Simulated days an orbit line may lag the date before it is recomputed.
const ORBIT_REFRESH_DAYS: f64 = 120.0;

/// How long body `i`'s orbit line stays good, in simulated days. Osculating
/// elements propagated as a fixed ellipse never change. A moon's circle
/// turns only with its node, so it is redone once the node has moved a
/// degree (Mimas's goes round in a year; one that stands still, never),
/// unless a locked or Sun-facing parent carries its moons' orbits round
/// with it. The planets' JPL elements precess, Halley changes orbit from
/// return to return, and the Moon's node regresses.
fn orbit_refresh_days(i: usize) -> f64 {
    let b = &BODIES[i];
    let pole_turns = b.parent.and_then(crate::catalog::index_of).is_some_and(|p| matches!(BODIES[p].spin, Spin::Locked | Spin::FaceSun));
    match b.motion {
        Motion::Orbit(OrbitSpec::Classical { .. }) | Motion::Craft { orbit: OrbitSpec::Classical { .. }, .. } => f64::INFINITY,
        // Infinite when the rate is zero.
        Motion::Moon { node_rate, .. } if !pole_turns => astro::DAYS_PER_YEAR / node_rate.abs(),
        _ => ORBIT_REFRESH_DAYS,
    }
}

/// Points around body `i`'s orbit as it is now (display units, relative to
/// the body it circles), which body that is, and whether the line closes.
/// An unbound orbit is drawn from where the body is at the start of the
/// game's dates to where it is at their end.
fn orbit_points(sim: &Sim, i: usize) -> Option<(Vec<DVec3>, usize, bool)> {
    let b = &BODIES[i];
    match b.motion {
        Motion::Orbit(_) | Motion::Craft { .. } => {
            let n = if b.kind == Kind::Planet { 512 } else { 1024 };
            let kepler = sim.kepler[i]?;
            let path = if kepler.is_bound() { kepler.path(sim.days, n) } else { kepler.arc(sim::FIRST_DAY, sim::LAST_DAY, n) };
            Some((path.into_iter().map(astro::to_display).collect(), 0, kepler.is_bound()))
        }
        Motion::Moon { .. } | Motion::Lunar => {
            let p = sim.parent[i]?;
            let s = &sim.states[i];
            let d = (s.pos - sim.states[p].pos).length();
            let n = s.orbit_normal;
            let e1 = n.any_orthonormal_vector();
            let e2 = n.cross(e1);
            let pts = (0..256)
                .map(|k| {
                    let t = std::f64::consts::TAU * k as f64 / 256.0;
                    (e1 * t.cos() + e2 * t.sin()) * d
                })
                .collect();
            Some((pts, p, true))
        }
        _ => None,
    }
}

pub struct Scene<'a> {
    pub cam: &'a Camera,
    pub sim: &'a Sim,
    pub width: f64,
    pub height: f64,
    pub dpr: f64,
    pub selected: Option<usize>,
    pub show_orbits: bool,
    pub seconds: f64,
}

pub struct Renderer {
    gl: GL,
    planet: Program,
    halo: Program,
    ring: Program,
    sky: Program,
    stars: Program,
    belt: Program,
    line: Program,
    marker: Program,
    glow: Program,
    shell: Program,
    /// Three spheres, from 16k triangles down to 1k: a body gets the finest
    /// one its size on screen can show.
    sphere: Mesh,
    sphere_lo: Mesh,
    sphere_xs: Mesh,
    annulus: Mesh,
    empty: WebGlVertexArrayObject,
    star_points: Mesh,
    inner: Mesh,
    outer: Mesh,
    oort: Mesh,
    termination_shock: Mesh,
    heliopause: Mesh,
    orbits: Vec<Option<OrbitLine>>,
    /// False until every orbit line has been built once (all in one frame);
    /// after that one line a frame is checked and, if it has drifted, redone.
    orbits_ready: bool,
    orbit_cursor: usize,
    markers_vao: WebGlVertexArrayObject,
    markers_buf: WebGlBuffer,
    marker_data: Vec<f32>,
    children: Vec<Vec<usize>>,
    textures: HashMap<&'static str, WebGlTexture>,
    white: WebGlTexture,
    black: WebGlTexture,
    pending: Rc<RefCell<Vec<(&'static str, HtmlImageElement)>>>,
    anisotropy: f32,
}

/// The error when a GL object cannot be created, usually because the context
/// has just been lost.
const NO_GL: &str = "cannot create WebGL objects";

fn indexed(gl: &GL, verts: &[f32], idx: &[u16], layout: &[(u32, i32)]) -> Result<Mesh, String> {
    Ok(Mesh { vao: gl::vertex_array(gl, verts, layout, Some(idx)).ok_or(NO_GL)?, count: idx.len() as i32 })
}

fn points(gl: &GL, data: &[f32], layout: &[(u32, i32)]) -> Result<Mesh, String> {
    let stride: i32 = layout.iter().map(|&(_, n)| n).sum();
    Ok(Mesh { vao: gl::vertex_array(gl, data, layout, None).ok_or(NO_GL)?, count: data.len() as i32 / stride })
}

impl Renderer {
    pub fn new(gl: GL) -> Result<Renderer, String> {
        let planet_vs = [NOISE, include_str!("shaders/planet.vert")];
        let p = |name, vs: &[&str], fs: &[&str]| Program::new(&gl, name, vs, fs);
        let planet = p("planet", &planet_vs, &[NOISE, include_str!("shaders/planet.frag")])?;
        let halo = p("halo", &planet_vs, &[include_str!("shaders/halo.frag")])?;
        let ring = p("ring", &[include_str!("shaders/ring.vert")], &[include_str!("shaders/ring.frag")])?;
        let sky = p("sky", &[include_str!("shaders/sky.vert")], &[include_str!("shaders/sky.frag")])?;
        let stars = p("stars", &[include_str!("shaders/stars.vert")], &[include_str!("shaders/stars.frag")])?;
        let belt = p("belt", &[include_str!("shaders/belt.vert")], &[include_str!("shaders/points.frag")])?;
        let line = p("line", &[include_str!("shaders/line.vert")], &[include_str!("shaders/line.frag")])?;
        let marker = p("marker", &[include_str!("shaders/marker.vert")], &[include_str!("shaders/marker.frag")])?;
        let glow = p("glow", &[include_str!("shaders/glow.vert")], &[include_str!("shaders/glow.frag")])?;
        let shell = p("shell", &[include_str!("shaders/shell.vert")], &[include_str!("shaders/shell.frag")])?;

        let (sv, si) = mesh::sphere(128, 64);
        let sphere = indexed(&gl, &sv, &si, &[(0, 3), (1, 2)])?;
        let (sv, si) = mesh::sphere(64, 32);
        let sphere_lo = indexed(&gl, &sv, &si, &[(0, 3), (1, 2)])?;
        let (sv, si) = mesh::sphere(32, 16);
        let sphere_xs = indexed(&gl, &sv, &si, &[(0, 3), (1, 2)])?;
        let ann = mesh::annulus(256);
        let annulus = Mesh { vao: gl::vertex_array(&gl, &ann, &[(0, 3)], None).ok_or(NO_GL)?, count: ann.len() as i32 / 3 };
        let empty = gl.create_vertex_array().ok_or(NO_GL)?;
        // The background stars, and the real ones of the Milky Way map, drawn
        // as points rather than painted in the map (see `mesh::milky_way_stars`).
        let star_points = points(&gl, &[mesh::stars(9_000), mesh::milky_way_stars()].concat(), &[(0, 3), (1, 1), (2, 3)])?;
        let belt_layout = [(0, 4), (1, 2), (2, 3)];
        let inner = points(&gl, &belts::inner_belts(), &belt_layout)?;
        let outer = points(&gl, &belts::outer_belts(), &belt_layout)?;
        let oort = points(&gl, &belts::oort_cloud(), &belt_layout)?;
        let (hv, hi) = mesh::heliosphere(mesh::TERMINATION_SHOCK, 96, 48);
        let termination_shock = indexed(&gl, &hv, &hi, &[(0, 3), (1, 3)])?;
        let (hv, hi) = mesh::heliosphere(mesh::HELIOPAUSE, 96, 48);
        let heliopause = indexed(&gl, &hv, &hi, &[(0, 3), (1, 3)])?;

        let markers_vao = gl.create_vertex_array().ok_or(NO_GL)?;
        gl.bind_vertex_array(Some(&markers_vao));
        // Room for every body's dot and selection ring; refilled in place each frame.
        let markers_buf = gl::array_buffer(&gl, &vec![0.0; BODIES.len() * 2 * MARKER_FLOATS], GL::DYNAMIC_DRAW).ok_or(NO_GL)?;
        for (loc, n, off) in [(0u32, 3, 0), (1, 4, 12), (2, 1, 28)] {
            gl.enable_vertex_attrib_array(loc);
            gl.vertex_attrib_pointer_with_i32(loc, n, GL::FLOAT, false, 32, off);
            gl.vertex_attrib_divisor(loc, 1); // one record per marker (instance)
        }
        gl.bind_vertex_array(None);

        // Texture units never change, so the samplers are set once.
        planet.bind(&gl);
        for (unit, name) in ["u_tex0", "u_tex1", "u_tex2", "u_ringTex"].into_iter().enumerate() {
            planet.i1(&gl, name, unit as i32);
        }
        ring.bind(&gl);
        ring.i1(&gl, "u_ringTex", 0);
        sky.bind(&gl);
        sky.i1(&gl, "u_tex", 0);

        let mut children = vec![Vec::new(); BODIES.len()];
        for (i, b) in BODIES.iter().enumerate() {
            if matches!(b.motion, Motion::Moon { .. } | Motion::Lunar) {
                if let Some(p) = b.parent.and_then(crate::catalog::index_of) {
                    children[p].push(i);
                }
            }
        }
        for c in &mut children {
            c.sort_by(|&a, &b| BODIES[b].radius_km.total_cmp(&BODIES[a].radius_km));
            c.truncate(4);
        }

        // EXT_texture_filter_anisotropic: asking for more than the GPU's
        // MAX_TEXTURE_MAX_ANISOTROPY_EXT (0x84FF) is an error that leaves
        // the texture isotropic, so the limit is read and kept to.
        let anisotropy = if gl.get_extension("EXT_texture_filter_anisotropic").ok().flatten().is_some() {
            gl.get_parameter(0x84FF).ok().and_then(|v| v.as_f64()).map_or(1.0, |m| m.min(8.0) as f32)
        } else {
            1.0
        };
        let white = gl::solid_texture(&gl, [255, 255, 255, 255]).ok_or(NO_GL)?;
        let black = gl::solid_texture(&gl, [0, 0, 0, 255]).ok_or(NO_GL)?;
        Ok(Renderer {
            planet,
            halo,
            ring,
            sky,
            stars,
            belt,
            line,
            marker,
            glow,
            shell,
            sphere,
            sphere_lo,
            sphere_xs,
            annulus,
            empty,
            star_points,
            inner,
            outer,
            oort,
            termination_shock,
            heliopause,
            orbits: (0..BODIES.len()).map(|_| None).collect(),
            orbits_ready: false,
            orbit_cursor: 0,
            markers_vao,
            markers_buf,
            marker_data: Vec::new(),
            children,
            textures: HashMap::new(),
            white,
            black,
            pending: Rc::new(RefCell::new(Vec::new())),
            anisotropy,
            gl,
        })
    }

    /// Starts downloading the texture maps; each appears once it has arrived
    /// and been decoded. Decoding happens off the main thread, so no frame
    /// pays for unpacking a 2048 × 1024 map.
    pub fn load_textures(&self, url_for: impl Fn(&str) -> String) {
        for name in crate::catalog::texture_names() {
            let Ok(img) = HtmlImageElement::new() else { continue };
            let pending = self.pending.clone();
            let loaded = img.clone();
            // One closure settles the decode either way, and frees itself as
            // it runs: a one-shot closure is freed only by being called, so
            // with a rejection handler of its own, a map that could not be
            // fetched or decoded left its closure, its image and its hold on
            // the pending list behind. Such a map is simply never uploaded
            // (a broken image has no width), and the body keeps its
            // procedural surface.
            let settled = Closure::once_into_js(move |_: JsValue| {
                if loaded.natural_width() > 0 {
                    pending.borrow_mut().push((name, loaded));
                }
            });
            img.set_src(&url_for(name));
            then(&img.decode(), &settled, &settled);
        }
    }

    /// Uploads one decoded texture a frame: each upload with its mipmaps
    /// takes a few milliseconds, and most maps arrive within the same second.
    fn upload_textures(&mut self) {
        let Some((name, img)) = self.pending.borrow_mut().pop() else { return };
        let wrap = if name.contains("ring") { GL::CLAMP_TO_EDGE } else { GL::REPEAT };
        // A texture that cannot be made (the context is lost) is dropped;
        // every texture is fetched again when the context comes back.
        if let Some(tex) = gl::image_texture(&self.gl, &img, wrap, self.anisotropy) {
            self.textures.insert(name, tex);
        }
    }

    fn tex<'a>(&'a self, name: Option<&str>, fallback: &'a WebGlTexture) -> (bool, &'a WebGlTexture) {
        match name.and_then(|n| self.textures.get(n)) {
            Some(t) => (true, t),
            None => (false, fallback),
        }
    }

    /// Recomputes body `i`'s orbit line for the current date (planets'
    /// orbits precess, the Moon's node regresses), reusing its buffer.
    fn update_orbit(&mut self, i: usize, sim: &Sim) {
        let gl = &self.gl;
        let Some((pts, around, closed)) = orbit_points(sim, i) else { return };
        let flat: Vec<f32> = pts.iter().flat_map(|p| [p.x as f32, p.y as f32, p.z as f32]).collect();
        let count = pts.len() as i32;
        match &mut self.orbits[i] {
            Some(line) if line.count == count => {
                gl.bind_buffer(GL::ARRAY_BUFFER, Some(&line.buf));
                gl.buffer_sub_data_with_i32_and_array_buffer_view(GL::ARRAY_BUFFER, 0, &js_sys::Float32Array::from(flat.as_slice()));
                line.around = around;
                line.days = sim.days;
            }
            slot => {
                // Without a context nothing can be made; the line is tried
                // again when its turn comes round.
                let Some(vao) = gl.create_vertex_array() else { return };
                gl.bind_vertex_array(Some(&vao));
                let Some(buf) = gl::array_buffer(gl, &flat, GL::DYNAMIC_DRAW) else { return };
                gl.enable_vertex_attrib_array(0);
                gl.vertex_attrib_pointer_with_i32(0, 3, GL::FLOAT, false, 12, 0);
                gl.bind_vertex_array(None);
                *slot = Some(OrbitLine { vao, buf, count, around, days: sim.days, refresh: orbit_refresh_days(i), closed });
            }
        }
    }

    /// Keeps the orbit lines current. The first frame builds them all; after
    /// that one body a frame is checked and redrawn if its orbit has moved
    /// on, so a refresh never lands on a single frame at high time warp.
    fn update_orbits(&mut self, sim: &Sim) {
        if !self.orbits_ready {
            for i in 0..BODIES.len() {
                self.update_orbit(i, sim);
            }
            self.orbits_ready = true;
            return;
        }
        let i = self.orbit_cursor;
        self.orbit_cursor = (i + 1) % BODIES.len();
        let stale = match &self.orbits[i] {
            Some(line) => (sim.days - line.days).abs() >= line.refresh,
            None => true,
        };
        if stale {
            self.update_orbit(i, sim);
        }
    }

    pub fn draw(&mut self, s: &Scene) {
        self.upload_textures();
        self.update_orbits(s.sim);
        let gl = self.gl.clone();
        let gl = &gl;
        let (w, h) = ((s.width * s.dpr).round() as i32, (s.height * s.dpr).round() as i32);
        gl.viewport(0, 0, w, h);
        gl.clear_color(0.0, 0.0, 0.0, 1.0);
        gl.depth_mask(true);
        gl.clear(GL::COLOR_BUFFER_BIT | GL::DEPTH_BUFFER_BIT);

        let cam = s.cam;
        let proj = cam.projection(s.width / s.height, NEAR, FAR);
        let view = cam.view_rotation();
        let vp = proj * view;
        // The sky's view rays come from inverting a projection with an
        // ordinary depth range: with the scene's own near and far planes the
        // f32 inverse degenerates (its last row rounds to exactly zero) and
        // the Milky Way is lost. The rays do not depend on the depth range.
        let sky_vp = cam.projection(s.width / s.height, 0.1, 10.0) * view;
        let logf = 1.0 / (FAR + 1.0).log2();
        let rel = |p: DVec3| (p - cam.pos).as_vec3();
        let px_per_unit = cam.pixels_per_unit(1.0, s.height); // CSS px at distance 1
        let sun_rel = rel(DVec3::ZERO);
        let cam_au = Sim::au_from_sun(cam.pos);

        // --- the sky ---------------------------------------------------------
        gl.disable(GL::DEPTH_TEST);
        gl.depth_mask(false);
        gl.disable(GL::CULL_FACE);
        gl.disable(GL::BLEND);
        if let Some(t) = self.textures.get("stars_milky_way") {
            let to_gal = |v: DVec3| astro::equatorial_to_galactic(astro::ecliptic_to_equatorial(astro::render_to_ecl(v))).as_vec3();
            self.sky.bind(gl);
            self.sky.m4(gl, "u_invViewProj", sky_vp.inverse());
            self.sky.m3(gl, "u_toGalactic", Mat3::from_cols(to_gal(DVec3::X), to_gal(DVec3::Y), to_gal(DVec3::Z)));
            gl.active_texture(GL::TEXTURE0);
            gl.bind_texture(GL::TEXTURE_2D, Some(t));
            gl.bind_vertex_array(Some(&self.empty));
            gl.draw_arrays(GL::TRIANGLES, 0, 3);
        }
        gl.enable(GL::BLEND);
        gl.blend_func(GL::ONE, GL::ONE);
        self.stars.bind(gl);
        self.stars.m4(gl, "u_viewProj", vp);
        self.stars.f1(gl, "u_pointScale", s.dpr as f32);
        gl.bind_vertex_array(Some(&self.star_points.vao));
        gl.draw_arrays(GL::POINTS, 0, self.star_points.count);

        // --- solid bodies ------------------------------------------------------
        gl.enable(GL::DEPTH_TEST);
        gl.depth_func(GL::LEQUAL);
        gl.depth_mask(true);
        gl.disable(GL::BLEND);
        gl.enable(GL::CULL_FACE);
        gl.cull_face(GL::BACK);
        let pr = &self.planet;
        pr.bind(gl);
        pr.m4(gl, "u_viewProj", vp);
        pr.f1(gl, "u_logF", logf);
        let forward = cam.forward();
        let mut ghosts = Vec::new();
        for (i, b) in BODIES.iter().enumerate() {
            let st = &s.sim.states[i];
            if !st.exists || st.radius <= 0.0 || b.look.shade == Shade::None {
                continue;
            }
            let c = st.pos - cam.pos;
            let depth = c.dot(forward);
            // Under a pixel across, a body is its marker dot alone.
            if depth < -st.radius * 2.5 || st.radius * px_per_unit / c.length().max(1e-9) < 1.0 {
                continue;
            }
            if b.look.shade == Shade::Ghost {
                ghosts.push(i);
                continue;
            }
            self.draw_body(s, i, rel(st.pos), &rel);
        }

        // --- orbits --------------------------------------------------------
        gl.disable(GL::CULL_FACE);
        gl.enable(GL::BLEND);
        gl.depth_mask(false);
        if s.show_orbits {
            gl.blend_func(GL::SRC_ALPHA, GL::ONE_MINUS_SRC_ALPHA);
            self.line.bind(gl);
            self.line.m4(gl, "u_viewProj", vp);
            self.line.f1(gl, "u_logF", logf);
            for (i, line) in self.orbits.iter().enumerate() {
                let Some(line) = line else { continue };
                // A spacecraft's orbit is nothing before its launch.
                if !s.sim.states[i].exists {
                    continue;
                }
                let b = &BODIES[i];
                let around = s.sim.states[line.around].pos;
                let mut color = match b.kind {
                    Kind::Planet => [0.42, 0.58, 0.85, 0.4],
                    Kind::Moon => [0.6, 0.62, 0.72, 0.3],
                    Kind::Comet => [0.45, 0.85, 1.0, 0.22],
                    _ => [0.8, 0.62, 0.45, 0.17],
                };
                // A moon's orbit fades as the camera draws away from its
                // planet, so that from afar the moons' circles do not crowd
                // the planet's dot. The selected moon's is kept, as a selected
                // planet's is: it is the one orbit the player asked to see,
                // and its marker stays too. Faded with the rest, it was
                // skipped once the fade ran out, while the highlight below
                // replaced the faded colour until then: a ring 30 px across
                // about Jupiter's dot went out in a step, two zoom steps out
                // from the overview with Io selected.
                if b.kind == Kind::Moon && s.selected != Some(i) {
                    let near = s.sim.view_distance(line.around) * 10.0;
                    let d = (cam.pos - around).length();
                    color[3] *= (1.0 - ((d - near) / (near * 2.0)).clamp(0.0, 1.0)) as f32;
                    if color[3] <= 0.01 {
                        continue;
                    }
                }
                if s.selected == Some(i) {
                    color = [0.75, 0.9, 0.75, 0.85];
                }
                self.line.v3(gl, "u_origin", rel(around));
                self.line.f4(gl, "u_color", color);
                gl.bind_vertex_array(Some(&line.vao));
                gl.draw_arrays(if line.closed { GL::LINE_LOOP } else { GL::LINE_STRIP }, 0, line.count);
            }
        }

        // --- asteroid belt, Kuiper belt, Oort cloud -----------------------------
        gl.blend_func(GL::ONE, GL::ONE);
        self.belt.bind(gl);
        self.belt.m4(gl, "u_viewProj", vp);
        self.belt.f1(gl, "u_logF", logf);
        self.belt.v3(gl, "u_cam", cam.pos.as_vec3());
        self.belt.f1(gl, "u_days", s.sim.days as f32);
        self.belt.f1(gl, "u_scale", astro::DISTANCE_SCALE as f32);
        self.belt.f1(gl, "u_pxPerUnit", (px_per_unit * s.dpr) as f32);
        let smooth = |a: f64, b: f64, x: f64| crate::camera::smoothstep((x - a) / (b - a));
        for (mesh, size, alpha) in [
            (&self.inner, 0.05, 0.85 * (1.0 - smooth(400.0, 3000.0, cam_au))),
            (&self.outer, 0.5, 0.85 * (1.0 - smooth(5_000.0, 40_000.0, cam_au))),
            (&self.oort, 40.0, 0.9 * smooth(300.0, 2_500.0, cam_au)),
        ] {
            if alpha > 0.005 {
                self.belt.f1(gl, "u_size", size);
                self.belt.f1(gl, "u_alpha", alpha as f32);
                gl.bind_vertex_array(Some(&mesh.vao));
                gl.draw_arrays(GL::POINTS, 0, mesh.count);
            }
        }

        // --- rings ---------------------------------------------------------
        gl.blend_func(GL::SRC_ALPHA, GL::ONE_MINUS_SRC_ALPHA);
        self.ring.bind(gl);
        self.ring.m4(gl, "u_viewProj", vp);
        self.ring.f1(gl, "u_logF", logf);
        self.ring.v3(gl, "u_sun", sun_rel);
        gl.bind_vertex_array(Some(&self.annulus.vao));
        for (i, b) in BODIES.iter().enumerate() {
            let Some(rings) = b.look.rings else { continue };
            let st = &s.sim.states[i];
            let c = st.pos - cam.pos;
            let r_eq = st.radius * b.look.shape[0] as f64;
            if r_eq * rings.outer as f64 * px_per_unit / c.length() < 1.0 {
                continue;
            }
            let (has, tex) = self.tex(rings.tex, &self.white);
            gl.active_texture(GL::TEXTURE0);
            gl.bind_texture(GL::TEXTURE_2D, Some(tex));
            self.ring.i1(gl, "u_hasTex", has as i32);
            self.ring.v3(gl, "u_center", rel(st.pos));
            self.ring.m3(gl, "u_basis", basis(st));
            self.ring.f1(gl, "u_radius", r_eq as f32);
            self.ring.f2(gl, "u_radii", rings.inner, rings.outer);
            self.ring.rgb(gl, "u_color", rings.color);
            self.ring.f1(gl, "u_opacity", rings.opacity);
            self.ring.f1(gl, "u_planetR", r_eq as f32);
            self.ring.f1(gl, "u_flattening", b.look.shape[1] / b.look.shape[0]);
            self.ring.v3(gl, "u_normal", st.frame.y.as_vec3());
            gl.draw_arrays(GL::TRIANGLE_STRIP, 0, self.annulus.count);
        }

        // --- atmospheres seen edge-on ------------------------------------------
        gl.blend_func(GL::ONE, GL::ONE);
        gl.enable(GL::CULL_FACE);
        gl.cull_face(GL::FRONT);
        self.halo.bind(gl);
        self.halo.m4(gl, "u_viewProj", vp);
        self.halo.f1(gl, "u_logF", logf);
        self.halo.f1(gl, "u_bumpy", 0.0);
        self.halo.v3(gl, "u_offset", Vec3::ZERO);
        gl.bind_vertex_array(Some(&self.sphere_lo.vao));
        for (i, b) in BODIES.iter().enumerate() {
            let atmo = b.look.atmosphere;
            let st = &s.sim.states[i];
            if atmo[3] <= 0.0 || !st.exists {
                continue;
            }
            let c = st.pos - cam.pos;
            if st.radius * px_per_unit / c.length() < 3.0 || c.dot(forward) < -st.radius * 2.0 {
                continue;
            }
            let thick = st.radius * (0.04 + 0.08 * (atmo[3] as f64).min(1.2));
            let shell = (st.radius + thick) as f32;
            self.halo.v3(gl, "u_center", rel(st.pos));
            self.halo.v3(gl, "u_sun", rel(s.sim.light_source(i)));
            self.halo.m3(gl, "u_basis", basis(st));
            // The shell is the planet's own spheroid, a little larger, and
            // the shader measures the glow from that spheroid: a sphere of
            // the equatorial radius stood a tenth of Saturn's radius off
            // its poles, with black between.
            self.halo.v3(gl, "u_scale", Vec3::from(b.look.shape) * shell);
            self.halo.v3(gl, "u_normal", st.frame.y.as_vec3());
            self.halo.f1(gl, "u_flattening", b.look.shape[1] / b.look.shape[0]);
            self.halo.f1(gl, "u_radius", (st.radius * f64::from(b.look.shape[0])) as f32);
            self.halo.f1(gl, "u_thick", thick as f32);
            self.halo.f4(gl, "u_atmo", atmo);
            gl.draw_elements_with_i32(GL::TRIANGLES, self.sphere_lo.count, GL::UNSIGNED_SHORT, 0);
        }

        // --- hypothetical worlds ------------------------------------------------
        gl.cull_face(GL::BACK);
        gl.blend_func(GL::SRC_ALPHA, GL::ONE_MINUS_SRC_ALPHA);
        if !ghosts.is_empty() {
            self.planet.bind(gl);
            for &i in &ghosts {
                let st = &s.sim.states[i];
                self.draw_body(s, i, rel(st.pos), &rel);
            }
        }
        gl.disable(GL::CULL_FACE);

        // --- the heliosphere --------------------------------------------------
        let shell_alpha = smooth(12.0, 70.0, cam_au) * (1.0 - smooth(8_000.0, 60_000.0, cam_au));
        if shell_alpha > 0.005 {
            gl.blend_func(GL::ONE, GL::ONE);
            self.shell.bind(gl);
            self.shell.m4(gl, "u_viewProj", vp);
            self.shell.f1(gl, "u_logF", logf);
            self.shell.v3(gl, "u_origin", sun_rel);
            for (mesh, color, a) in [(&self.termination_shock, [0.3, 0.55, 1.0], 0.3), (&self.heliopause, [1.0, 0.62, 0.32], 0.45)] {
                self.shell.rgb(gl, "u_color", color);
                self.shell.f1(gl, "u_alpha", (a * shell_alpha) as f32);
                gl.bind_vertex_array(Some(&mesh.vao));
                gl.draw_elements_with_i32(GL::TRIANGLES, mesh.count, GL::UNSIGNED_SHORT, 0);
            }
        }

        // --- glows: the Sun, comets ------------------------------------------
        gl.blend_func(GL::ONE, GL::ONE);
        self.glow.bind(gl);
        self.glow.m4(gl, "u_proj", proj);
        self.glow.f1(gl, "u_logF", logf);
        gl.bind_vertex_array(Some(&self.empty));
        let to_view = |v: Vec3| (view * v.extend(0.0)).truncate();
        for (i, b) in BODIES.iter().enumerate() {
            if b.kind != Kind::Comet {
                continue;
            }
            let st = &s.sim.states[i];
            let r = st.au.length();
            let activity = ((5.0 - r) / 4.4).clamp(0.0, 1.0).powf(1.5);
            if activity <= 0.0 {
                continue;
            }
            let away = st.au.normalize();
            let tip = astro::to_display(st.au + away * (0.35 * activity / r.max(0.5).sqrt()));
            let tail = tip - st.pos;
            let len = tail.length().max(1e-6);
            let center_view = to_view(rel(st.pos + tail * 0.5));
            let axis_x = to_view((tail * 0.5).as_vec3());
            let axis_y = axis_x.cross(center_view).normalize_or_zero() * (len * 0.16) as f32;
            self.glow.v3(gl, "u_centerView", center_view);
            self.glow.v3(gl, "u_axisX", axis_x);
            self.glow.v3(gl, "u_axisY", axis_y);
            self.glow.i1(gl, "u_mode", 1);
            self.glow.rgb(gl, "u_color", [0.55, 0.8, 1.0]);
            self.glow.f1(gl, "u_strength", activity as f32 * 0.9);
            gl.draw_arrays(GL::TRIANGLE_STRIP, 0, 4);
            let coma = (len * 0.12) as f32;
            self.glow.v3(gl, "u_centerView", to_view(rel(st.pos)));
            self.glow.v3(gl, "u_axisX", Vec3::new(coma, 0.0, 0.0));
            self.glow.v3(gl, "u_axisY", Vec3::new(0.0, coma, 0.0));
            self.glow.i1(gl, "u_mode", 2);
            self.glow.rgb(gl, "u_color", [0.75, 0.95, 1.0]);
            gl.draw_arrays(GL::TRIANGLE_STRIP, 0, 4);
        }
        let sun_dist = cam.pos.length().max(1e-6);
        let glare = (astro::SUN_DISPLAY_RADIUS * 7.0).max(70.0 / (px_per_unit / sun_dist)) as f32;
        self.glow.v3(gl, "u_centerView", to_view(sun_rel));
        self.glow.v3(gl, "u_axisX", Vec3::new(glare, 0.0, 0.0));
        self.glow.v3(gl, "u_axisY", Vec3::new(0.0, glare, 0.0));
        self.glow.i1(gl, "u_mode", 0);
        self.glow.rgb(gl, "u_color", [1.0, 0.82, 0.55]);
        self.glow.f1(gl, "u_strength", 1.0);
        gl.draw_arrays(GL::TRIANGLE_STRIP, 0, 4);

        // --- markers ---------------------------------------------------------
        self.marker_data.clear();
        for (i, b) in BODIES.iter().enumerate() {
            let st = &s.sim.states[i];
            if !st.exists || b.is_region() {
                continue;
            }
            let c = st.pos - cam.pos;
            let dist = c.length();
            if c.dot(forward) <= 0.0 {
                continue;
            }
            let px = st.radius * px_per_unit / dist;
            let toward = (c - c / dist * (st.radius * 1.05)).as_vec3();
            let (size, shape) = match b.kind {
                Kind::Spacecraft if px < 8.0 => (11.0, 1.0),
                Kind::Hypothetical => ((px * 2.4).max(18.0), 2.0),
                _ if px < 2.0 => (
                    match b.kind {
                        Kind::Star => 8.0,
                        Kind::Planet => 5.0,
                        Kind::DwarfPlanet => 4.0,
                        _ => 3.0,
                    },
                    0.0,
                ),
                _ => (0.0, 0.0),
            };
            if size > 0.0 {
                let d = b.look.dot;
                self.marker_data.extend([toward.x, toward.y, toward.z, d[0], d[1], d[2], (size * s.dpr) as f32, shape]);
            }
            if s.selected == Some(i) && px < 60.0 {
                let size = ((px * 2.6 + 14.0).max(26.0) * s.dpr).min(120.0 * s.dpr) as f32;
                self.marker_data.extend([toward.x, toward.y, toward.z, 0.75, 0.92, 0.75, size, 3.0]);
            }
        }
        if !self.marker_data.is_empty() {
            gl.blend_func(GL::ONE, GL::ONE_MINUS_SRC_ALPHA);
            self.marker.bind(gl);
            self.marker.m4(gl, "u_viewProj", vp);
            self.marker.f1(gl, "u_logF", logf);
            self.marker.f2(gl, "u_viewport", w as f32, h as f32);
            gl.bind_vertex_array(Some(&self.markers_vao));
            gl.bind_buffer(GL::ARRAY_BUFFER, Some(&self.markers_buf));
            gl.buffer_sub_data_with_i32_and_array_buffer_view(
                GL::ARRAY_BUFFER,
                0,
                &js_sys::Float32Array::from(self.marker_data.as_slice()),
            );
            gl.draw_arrays_instanced(GL::TRIANGLE_STRIP, 0, 4, (self.marker_data.len() / MARKER_FLOATS) as i32);
        }
        gl.bind_vertex_array(None);
        gl.depth_mask(true);
    }

    fn draw_body(&self, s: &Scene, i: usize, center: Vec3, rel: &dyn Fn(DVec3) -> Vec3) {
        let gl = &self.gl;
        let pr = &self.planet;
        let b = &BODIES[i];
        let st = &s.sim.states[i];
        let look = &b.look;
        let shade = match look.shade {
            Shade::Sun => 0,
            Shade::Rock => 1,
            Shade::Gas => 2,
            Shade::Earth => 3,
            _ => 4,
        };
        let (has0, t0) = self.tex(look.tex, &self.white);
        let (_, t1) = self.tex(look.night, &self.black);
        let (_, t2) = self.tex(look.clouds, &self.black);
        for (unit, t) in [t0, t1, t2].into_iter().enumerate() {
            gl.active_texture(GL::TEXTURE0 + unit as u32);
            gl.bind_texture(GL::TEXTURE_2D, Some(t));
        }
        pr.i1(gl, "u_shade", shade);
        pr.i1(gl, "u_feature", look.feature);
        pr.i1(gl, "u_hasTex", has0 as i32);
        pr.rgb(gl, "u_color", look.color);
        pr.rgb(gl, "u_color2", look.color2);
        pr.f1(gl, "u_craters", look.craters);
        // The body's radius on screen in CSS px: a small disc skips its finest
        // noise, and is drawn with a coarser sphere than its outline can show.
        let px = st.radius * s.cam.pixels_per_unit(1.0, s.height) / (center.length() as f64).max(1e-9);
        pr.f1(gl, "u_detail", (px / 160.0).clamp(0.0, 1.0) as f32);
        let mesh = if px < 8.0 {
            &self.sphere_xs
        } else if px < 48.0 {
            &self.sphere_lo
        } else {
            &self.sphere
        };
        gl.bind_vertex_array(Some(&mesh.vao));
        pr.f1(gl, "u_bumpy", look.bumpy);
        pr.f1(gl, "u_seed", i as f32 * 7.13);
        pr.f4(gl, "u_atmo", look.atmosphere);
        let time = if shade == 0 { (s.seconds % 10_000.0) as f32 } else { s.sim.days as f32 };
        pr.f1(gl, "u_time", time);
        pr.v3(gl, "u_center", center);
        pr.m3(gl, "u_basis", basis(st));
        pr.v3(gl, "u_sun", rel(s.sim.light_source(i)));
        // The Sun's true angular radius from the body sets the penumbra's width.
        pr.f1(gl, "u_sunAngular", (astro::SUN_RADIUS_AU / st.au.length().max(astro::SUN_RADIUS_AU)) as f32);
        pr.f1(gl, "u_sunlight", st.sunlight as f32);
        // Earth's atmosphere bends sunset-red sunlight across the whole of its
        // shadow at the Moon's distance, so the eclipsed Moon glows copper
        // rather than going black. The giant planets' shadows are far too wide
        // at their moons for their air to light more than the edge, and the
        // other planets with moons have next to none.
        let umbra = if matches!(b.motion, Motion::Lunar) { LUNAR_UMBRA } else { [0.0; 3] };
        pr.rgb(gl, "u_umbra", umbra);

        // Shadow casters tested per fragment: a planet's largest moons, where
        // they really are and as big as they really are for the planet as
        // drawn (`Sim::shadow_caster`), not where they are drawn. A moon's
        // own planet is not among them: at the drawn scale it would eclipse
        // the moon at every full moon, so that shadow comes from the true
        // geometry too (`State::sunlight`).
        let mut occ = [0f32; 16];
        let mut n = 0;
        let casters: &[usize] = if matches!(b.motion, Motion::Moon { .. } | Motion::Lunar) { &[] } else { &self.children[i] };
        for &c in casters.iter().take(4) {
            let Some((offset, radius)) = s.sim.shadow_caster(c) else { continue };
            let at = center + offset.as_vec3();
            occ[n * 4..n * 4 + 4].copy_from_slice(&[at.x, at.y, at.z, radius as f32]);
            n += 1;
        }
        pr.f4v(gl, "u_occ", &occ);
        pr.i1(gl, "u_occN", n as i32);

        if let Some(rings) = look.rings {
            let r_eq = (st.radius * look.shape[0] as f64) as f32;
            let (has, t) = self.tex(rings.tex, &self.white);
            gl.active_texture(GL::TEXTURE3);
            gl.bind_texture(GL::TEXTURE_2D, Some(t));
            pr.f4(gl, "u_ring", [rings.inner * r_eq, rings.outer * r_eq, rings.opacity, has as i32 as f32]);
            pr.v3(gl, "u_ringNormal", st.frame.y.as_vec3());
        } else {
            pr.f4(gl, "u_ring", [0.0; 4]);
        }

        let r = st.radius as f32;
        let shape = Vec3::from(look.shape) * r;
        if look.lobes.is_empty() {
            pr.v3(gl, "u_scale", shape);
            pr.v3(gl, "u_offset", Vec3::ZERO);
            gl.draw_elements_with_i32(GL::TRIANGLES, mesh.count, GL::UNSIGNED_SHORT, 0);
        } else {
            for lobe in look.lobes {
                pr.v3(gl, "u_scale", Vec3::from(lobe.scale) * r);
                pr.v3(gl, "u_offset", Vec3::from(lobe.offset) * r);
                gl.draw_elements_with_i32(GL::TRIANGLES, mesh.count, GL::UNSIGNED_SHORT, 0);
            }
        }
    }
}

/// `promise.then(ok, failed)` with plain JavaScript functions, such as the
/// self-freeing ones `Closure::once_into_js` makes; js-sys's own `then`
/// takes only closures that must be kept alive by hand.
fn then(promise: &js_sys::Promise, ok: &JsValue, failed: &JsValue) {
    if let Ok(then) = js_sys::Reflect::get(promise, &"then".into()) {
        then.unchecked_ref::<js_sys::Function>().call2(promise, ok, failed).ok();
    }
}

fn basis(st: &crate::sim::State) -> Mat3 {
    Mat3::from_cols(st.frame.x.as_vec3(), st.frame.y.as_vec3(), st.frame.z.as_vec3())
}
