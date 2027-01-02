//! The game: input, the three ways of moving (free flight, circling an
//! object, autopilot), the journal and the readouts.

use super::render::{Renderer, Scene};
use super::ui::Ui;
use crate::astro;
use crate::camera::{look_rotation, ring_hit, smoothstep, Camera, Hit};
use crate::catalog::{Kind, Motion, BODIES};
use crate::format::{fmt_au, fmt_duration, fmt_num};
use crate::sim::{Sim, FIRST_DAY, LAST_DAY};
use glam::{DQuat, DVec2, DVec3};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use web_sys::Storage;

/// Time warp steps: simulated seconds per real second, and how to say it.
const WARPS: [(f64, &str); 8] = [
    (1.0, "Real time"),
    (60.0, "1 minute per second"),
    (3_600.0, "1 hour per second"),
    (21_600.0, "6 hours per second"),
    (86_400.0, "1 day per second"),
    (604_800.0, "1 week per second"),
    (2_629_800.0, "1 month per second"),
    (31_557_600.0, "1 year per second"),
];
const DEFAULT_WARP: usize = 2;
/// The warp at which the clock keeps pace with the wall clock.
const REAL_TIME: usize = 0;
/// The keys held to fly, by position (`KeyboardEvent.code`), so the cluster
/// is the same whatever the keyboard's layout; see `move_camera`. They rest
/// while the keyboard focus is in a card (see `start`).
pub const FLIGHT_KEYS: [&str; 14] = [
    "KeyW",
    "KeyA",
    "KeyS",
    "KeyD",
    "KeyR",
    "KeyF",
    "KeyQ",
    "KeyE",
    "ShiftLeft",
    "ShiftRight",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
];
/// The keys that zoom while held, by what they mean on the user's layout
/// (`KeyboardEvent.key`), each with its sense: + and = (the same key,
/// unshifted, on most layouts) in, − and _ out. Circling an object they
/// bring it nearer or stand further back, as the wheel does; in free
/// flight they set the speed. A keyboard had no way to do either: W and S
/// left the object being circled for free flight. They rest while the
/// keyboard focus is in a card, as the flight keys do (see `start`).
pub const ZOOM_KEYS: [(&str, f64); 4] = [("+", 1.0), ("=", 1.0), ("-", -1.0), ("_", -1.0)];
/// Wheel distance a second of a held zoom key stands for: a threefold
/// zoom, or three times the speed, a second.
const KEY_ZOOM_PER_SECOND: f64 = 900.0;
const JOURNAL_KEY: &str = "tss-journal-v1";
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
/// Where the flight starts, and the Home view: above the inner Solar System.
const OVERVIEW: DVec3 = DVec3::new(-38.0, 62.0, 118.0);
/// The far edge of the scene, 1,000,000 AU from the Sun: ten times the Oort
/// cloud's outer edge. The zoom stops there, and so does free flight, whose
/// speed grows with the distance to the nearest surface: left unchecked, the
/// distance grew two-and-a-half-fold a second at the default speed and
/// ninety-fold with Shift held, so a few seconds of holding W carried the
/// camera past the end of f64, where the readout said "inf AU from the Sun"
/// and nothing could be drawn.
const FARTHEST: f64 = 60_000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Select(usize),
    Fly(usize),
    Next,
    Prev,
    Close,
    Pause,
    Faster,
    Slower,
    Reverse,
    Now,
    Orbits,
    Labels,
    Journal,
    Help,
    Fullscreen,
    Tour,
    Explore,
    CloseOverlay,
    Home,
}

impl Action {
    pub fn parse(s: &str) -> Option<Action> {
        let index = |rest: &str| rest.parse::<usize>().ok().filter(|&i| i < BODIES.len());
        Some(match s {
            "next" => Action::Next,
            "prev" => Action::Prev,
            "close" => Action::Close,
            "pause" => Action::Pause,
            "faster" => Action::Faster,
            "slower" => Action::Slower,
            "reverse" => Action::Reverse,
            "now" => Action::Now,
            "orbits" => Action::Orbits,
            "labels" => Action::Labels,
            "journal" => Action::Journal,
            "help" => Action::Help,
            "fullscreen" => Action::Fullscreen,
            "tour" => Action::Tour,
            "explore" => Action::Explore,
            "close-overlay" => Action::CloseOverlay,
            "home" => Action::Home,
            _ => {
                if let Some(rest) = s.strip_prefix("select:") {
                    Action::Select(index(rest)?)
                } else {
                    Action::Fly(index(s.strip_prefix("fly:")?)?)
                }
            }
        })
    }
}

pub enum Input {
    Action(Action),
    Down {
        id: i32,
        x: f64,
        y: f64,
    },
    Move {
        id: i32,
        x: f64,
        y: f64,
    },
    /// `touch` is a finger rather than a mouse or pen, which gets a bigger
    /// target to tap.
    Up {
        id: i32,
        x: f64,
        y: f64,
        touch: bool,
    },
    /// A pointer let go without a pick: the browser took it over, or its
    /// capture was lost.
    Cancel {
        id: i32,
    },
    /// The pointer has left the scene, for a label, the panel or the page
    /// around the game.
    Leave,
    Wheel {
        dy: f64,
    },
    DoubleClick {
        x: f64,
        y: f64,
    },
    /// `key` is the key's meaning on the user's layout (`KeyboardEvent.key`),
    /// `code` its physical position (`KeyboardEvent.code`).
    Key {
        key: String,
        code: String,
        down: bool,
    },
    Blur,
    /// The game has gone full screen (true) or come back.
    Fullscreen(bool),
}

pub type Queue = Rc<RefCell<VecDeque<Input>>>;

#[derive(Clone, Copy)]
struct Travel {
    /// The body the camera ends up circling (the Sun, for regions).
    target: usize,
    /// What the trip is to (shown in the panel on arrival).
    subject: usize,
    start: DVec3,
    end: DVec3,
    from_rot: DQuat,
    t: f64,
    duration: f64,
}

#[derive(Clone, Copy)]
enum Mode {
    Free,
    Orbit { target: usize, offset: DVec3, subject: usize },
    Travel(Travel),
}

pub struct App {
    sim: Sim,
    cam: Camera,
    mode: Mode,
    renderer: Renderer,
    pub ui: Ui,
    queue: Queue,
    days: f64,
    warp: usize,
    paused: bool,
    /// Time runs backwards at the current warp.
    reverse: bool,
    /// Keys held down, by position (`KeyboardEvent.code`).
    keys: HashSet<String>,
    /// The zoom keys held, by position, each with its sense: 1 in, −1 out.
    /// Held by position, a key let go is found again whatever Shift has
    /// done to its meaning meanwhile (= pressed, + released).
    zoom_keys: HashMap<String, f64>,
    pointers: Vec<(i32, f64, f64)>,
    press: Option<(f64, f64, f64)>,
    dragged: f64,
    pinch: Option<f64>,
    /// Where a pointer that is not held was last seen over the scene, for
    /// the cursor to say whether a click there would pick something.
    hover: Option<(f64, f64)>,
    selected: Option<usize>,
    throttle: f64,
    show_orbits: bool,
    show_labels: bool,
    visited: Vec<bool>,
    tour: Option<usize>,
    last_ms: Option<f64>,
    hud_ms: f64,
    reduced_motion: bool,
    storage: Option<Storage>,
    width: f64,
    height: f64,
    dpr: f64,
    now_ms: f64,
    /// Circling high above the Sun (the start and the Home view) rather
    /// than visiting it.
    overview: bool,
    obstacles: Vec<(f64, f64, f64, f64)>,
    /// Where the visited object should sit on screen (lens shift) and how
    /// much further back to stand, so that an open panel does not cover it.
    frame_goal: (DVec2, f64),
    frame_k: f64,
    /// The direction of the sunlight on the circled object last frame
    /// (`Sim::light_dir`): the view turns with it, so its lit face stays in
    /// sight as time runs.
    sun_dir: Option<DVec3>,
    /// Where a trip ended and what was charted this frame, said together
    /// at its end (see `announce`).
    arrived: Option<String>,
    charted: Vec<usize>,
}

/// Which way a zoom key zooms: 1 in, −1 out; None for any other key.
fn zoom_sense(key: &str) -> Option<f64> {
    ZOOM_KEYS.iter().find(|(k, _)| *k == key).map(|&(_, sense)| sense)
}

fn ease(s: f64) -> f64 {
    if s < 0.5 {
        4.0 * s * s * s
    } else {
        1.0 - (-2.0 * s + 2.0).powi(3) / 2.0
    }
}

impl App {
    pub fn new(renderer: Renderer, ui: Ui, queue: Queue, now_ms: f64, reduced_motion: bool, storage: Option<Storage>) -> App {
        let days = astro::days_from_unix_ms(now_ms).clamp(FIRST_DAY, LAST_DAY);
        let sim = Sim::new(astro::tt_from_utc(days));
        let cam = Camera { pos: OVERVIEW, rot: look_rotation(-OVERVIEW, DVec3::Y), fov: 55f64.to_radians(), shift: DVec2::ZERO };
        let mut visited = vec![false; BODIES.len()];
        if let Some(saved) = storage.as_ref().and_then(|s| s.get_item(JOURNAL_KEY).ok().flatten()) {
            for id in saved.split(',') {
                if let Some(i) = crate::catalog::index_of(id) {
                    visited[i] = true;
                }
            }
        }
        let app = App {
            sim,
            cam,
            mode: Mode::Orbit { target: 0, offset: OVERVIEW, subject: 0 },
            renderer,
            ui,
            queue,
            days,
            warp: DEFAULT_WARP,
            paused: false,
            reverse: false,
            keys: HashSet::new(),
            zoom_keys: HashMap::new(),
            pointers: Vec::new(),
            press: None,
            dragged: 0.0,
            pinch: None,
            hover: None,
            selected: None,
            throttle: 1.0,
            show_orbits: true,
            show_labels: true,
            visited,
            tour: None,
            last_ms: None,
            hud_ms: 0.0,
            reduced_motion,
            storage,
            width: 1.0,
            height: 1.0,
            dpr: 1.0,
            now_ms,
            overview: true,
            obstacles: Vec::new(),
            frame_goal: (DVec2::ZERO, 1.0),
            frame_k: 1.0,
            sun_dir: None,
            arrived: None,
            charted: Vec::new(),
        };
        app.ui.update_journal(&app.visited);
        app.ui.set_toggles(true, true);
        app
    }

    pub fn load_textures(&self, url_for: impl Fn(&str) -> String) {
        self.renderer.load_textures(url_for);
    }

    /// The WebGL context is gone (a GPU reset, a phone evicting a background
    /// tab). The frame loop stops, so the notice stays up until
    /// `context_restored`.
    pub fn context_lost(&mut self) {
        self.ui.toast("Graphics were interrupted. Waiting for the browser to restore them.", self.now_ms);
    }

    /// The browser has given the context back: the scene is drawn with a
    /// fresh renderer from the next frame.
    pub fn context_restored(&mut self, renderer: Renderer, now_ms: f64) {
        self.renderer = renderer;
        self.ui.toast("Graphics restored.", now_ms);
    }

    pub fn frame(&mut self, now_ms: f64, width: f64, height: f64, dpr: f64) {
        // A frame that comes late (a tab left in the background, where no
        // frames come at all, or a slow machine) moves the camera by a
        // tenth of a second at most, or a held key would carry it a long
        // way in one step.
        let elapsed = self.last_ms.map_or(0.0, |t| ((now_ms - t) / 1000.0).max(0.0));
        let dt = elapsed.min(0.1);
        self.last_ms = Some(now_ms);
        self.now_ms = now_ms;
        self.width = width.max(1.0);
        self.height = height.max(1.0);
        self.dpr = dpr;

        let inputs: Vec<Input> = self.queue.borrow_mut().drain(..).collect();
        for input in inputs {
            self.handle(input);
        }
        if !self.paused {
            let rate = WARPS[self.warp].0 * if self.reverse { -1.0 } else { 1.0 };
            // At real time the clock takes the whole of a late frame's gap,
            // so that it comes back from a hidden tab still telling the
            // time, as the readout says it does: capped like the camera's
            // step, it fell behind the wall clock by all but a tenth of a
            // second of every such gap, and stayed behind. At a faster warp
            // the gap is capped, so that an hour away at a year a second
            // does not come back in 2050.
            let step = if self.warp == REAL_TIME { elapsed } else { dt };
            let days = self.days + step * rate / 86_400.0;
            self.days = days.clamp(FIRST_DAY, LAST_DAY);
            // The orbital elements cover 1800 to 2050. At either end the
            // clock stops and says so, rather than standing still under a
            // readout that still claims a year per second.
            if days != self.days {
                self.paused = true;
                self.ui.set_paused(true);
                let text = if days > LAST_DAY {
                    "Time has reached the end of the orbital data (31 December 2050) and stopped. Press T for the present, or Reverse to run it back."
                } else {
                    "Time has reached the start of the orbital data (1 January 1800) and stopped. Press T for the present, or Reverse to run it forwards again."
                };
                self.ui.toast(text, now_ms);
            }
        }
        // The clock is civil time; the models count Terrestrial Time,
        // some 69 s ahead of it today, which is 0.7° of Jupiter's spin.
        self.sim.update(astro::tt_from_utc(self.days));
        self.move_camera(dt);
        self.check_journal();
        self.announce();

        // The readout is written ten times a second. The controls, panel
        // and notice the labels keep clear of are measured then too, and
        // at once when the panel or notice has appeared, gone or changed
        // this frame: measured only on the tick, labels sat under a newly
        // opened panel for up to six frames before they moved. The panel
        // makes way for the control bar below it first, the readout for a
        // panel beside it, and the notice is placed around the readout as
        // it then is.
        let tick = now_ms - self.hud_ms > 100.0;
        if tick {
            self.hud_ms = now_ms;
            self.update_hud();
        }
        if tick || self.ui.take_change() {
            self.ui.measure_labels();
            self.ui.fit_panel();
            self.ui.fit_hud();
            self.ui.place_toast();
            self.obstacles = self.ui.obstacles();
            self.frame_goal = self.framing_goal();
        }

        self.renderer.draw(&Scene {
            cam: &self.cam,
            sim: &self.sim,
            width: self.width,
            height: self.height,
            dpr,
            selected: self.selected,
            show_orbits: self.show_orbits,
            seconds: now_ms / 1000.0,
        });
        self.place_labels();
        // The cursor over the scene says whether a click there would pick
        // something: a pointing hand over a body or a planet's rings, the
        // grab hand of the drag elsewhere.
        let over = self.hover.is_some_and(|(x, y)| self.pick(x, y, false).is_some());
        self.ui.set_pointer_over(over);
        self.ui.tick(now_ms);
    }

    // --- input ----------------------------------------------------------------

    fn handle(&mut self, input: Input) {
        match input {
            Input::Action(a) => self.act(a),
            Input::Down { id, x, y } => {
                self.pointers.retain(|p| p.0 != id);
                self.pointers.push((id, x, y));
                if self.pointers.len() == 1 {
                    self.press = Some((x, y, self.now_ms));
                    self.dragged = 0.0;
                } else {
                    self.press = None;
                    self.pinch = self.pinch_distance();
                }
            }
            Input::Move { id, x, y } => {
                let Some(k) = self.pointers.iter().position(|p| p.0 == id) else {
                    self.hover = Some((x, y));
                    return;
                };
                let (_, px, py) = self.pointers[k];
                self.pointers[k] = (id, x, y);
                if self.pointers.len() == 1 {
                    let (dx, dy) = (x - px, y - py);
                    self.dragged += dx.abs() + dy.abs();
                    self.drag(dx, dy);
                } else if let (Some(before), Some(now)) = (self.pinch, self.pinch_distance()) {
                    self.zoom((before / now).ln() * 600.0);
                    self.pinch = Some(now);
                }
            }
            Input::Up { id, x, y, touch } => {
                self.pointers.retain(|p| p.0 != id);
                if self.pointers.len() < 2 {
                    self.pinch = None;
                }
                // A mouse let go stays where it is; a finger lifted is gone.
                self.hover = if touch { None } else { Some((x, y)) };
                if let Some((_, _, t)) = self.press.take() {
                    if self.dragged < 6.0 && self.now_ms - t < 500.0 {
                        if let Some(i) = self.pick(x, y, touch) {
                            self.act(Action::Select(i));
                        }
                    }
                }
            }
            Input::Cancel { id } => {
                self.pointers.retain(|p| p.0 != id);
                if self.pointers.len() < 2 {
                    self.pinch = None;
                }
                if self.pointers.is_empty() {
                    self.press = None;
                }
            }
            Input::Leave => self.hover = None,
            Input::Wheel { dy } => self.zoom(dy),
            Input::DoubleClick { x, y } => {
                if let Some(i) = self.pick(x, y, false) {
                    self.act(Action::Fly(i));
                }
            }
            Input::Key { key, code, down } => {
                // Held keys are tracked by position, so a key is released by
                // the same entry whatever Shift did to its meaning meanwhile.
                // A flight key only flies: on a Dvorak keyboard the W key
                // is marked "," and the R key "P", and flying has no button
                // to fall back on, whereas every shortcut has.
                if down {
                    if let Some(sense) = zoom_sense(&key) {
                        self.zoom_keys.insert(code.clone(), sense);
                    }
                    if self.keys.insert(code.clone()) && !FLIGHT_KEYS.contains(&code.as_str()) {
                        self.key_press(&key);
                    }
                } else {
                    self.zoom_keys.remove(&code);
                    self.keys.remove(&code);
                }
            }
            Input::Blur => {
                self.keys.clear();
                self.zoom_keys.clear();
                self.pointers.clear();
                self.press = None;
                self.pinch = None;
                self.hover = None;
            }
            Input::Fullscreen(on) => self.ui.set_fullscreen(on),
        }
    }

    fn pinch_distance(&self) -> Option<f64> {
        if self.pointers.len() < 2 {
            return None;
        }
        let (_, ax, ay) = self.pointers[0];
        let (_, bx, by) = self.pointers[1];
        Some(((ax - bx).powi(2) + (ay - by).powi(2)).sqrt().max(1.0))
    }

    /// The one-shot shortcuts, by what the key means on the user's layout
    /// (so T is the key marked T on a Dvorak or AZERTY keyboard too); the
    /// flight keys that are held go by position, in `move_camera`.
    fn key_press(&mut self, key: &str) {
        let action = match key.to_ascii_lowercase().as_str() {
            " " => Action::Pause,
            "," => Action::Slower,
            "." => Action::Faster,
            "b" => Action::Reverse,
            "t" => Action::Now,
            "o" => Action::Orbits,
            "l" => Action::Labels,
            "j" => Action::Journal,
            "h" | "/" | "?" => Action::Help,
            "]" | "n" => Action::Next,
            "[" | "p" => Action::Prev,
            "home" | "0" => Action::Home,
            "g" | "enter" => match self.selected {
                Some(i) => Action::Fly(i),
                None => return,
            },
            "escape" => {
                if self.ui.help_open() || self.ui.journal_open() {
                    Action::CloseOverlay
                } else if self.ui.intro_open() {
                    Action::Explore
                } else if self.ui.panel_open() {
                    Action::Close
                } else {
                    self.go_free();
                    return;
                }
            }
            _ => return,
        };
        self.act(action);
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Select(i) => {
                self.selected = Some(i);
                self.tour = Some(i);
                let parent = self.sim.parent[i].map(|p| &BODIES[p]);
                self.ui.show_panel(i, parent, self.visited[i]);
                self.update_live();
            }
            Action::Fly(i) => {
                self.ui.hide_intro();
                self.ui.close_overlays();
                self.act(Action::Select(i));
                self.start_travel(i);
            }
            Action::Next | Action::Prev => {
                let n = BODIES.len();
                let next = match (self.tour, action) {
                    (None, _) => 0,
                    (Some(t), Action::Next) => (t + 1) % n,
                    (Some(t), _) => (t + n - 1) % n,
                };
                self.act(Action::Fly(next));
            }
            Action::Close => {
                self.selected = None;
                self.ui.hide_panel();
            }
            Action::Pause => {
                self.paused = !self.paused;
                self.ui.set_paused(self.paused);
            }
            Action::Faster | Action::Slower => {
                if self.paused {
                    self.paused = false;
                    self.ui.set_paused(false);
                }
                self.warp = if action == Action::Faster { (self.warp + 1).min(WARPS.len() - 1) } else { self.warp.saturating_sub(1) };
            }
            Action::Reverse => {
                self.reverse = !self.reverse;
                self.ui.set_reverse(self.reverse);
                if self.paused {
                    self.paused = false;
                    self.ui.set_paused(false);
                }
            }
            Action::Now => {
                // A clock stopped at the end of its data runs again from the
                // present, as the notice there offers; a pause the user chose
                // is kept.
                if self.paused && (self.days <= FIRST_DAY || self.days >= LAST_DAY) {
                    self.paused = false;
                    self.ui.set_paused(false);
                }
                self.days = astro::days_from_unix_ms(js_sys::Date::now()).clamp(FIRST_DAY, LAST_DAY);
                self.warp = DEFAULT_WARP;
                self.reverse = false;
                self.ui.set_reverse(false);
                self.ui.toast("Back to the present moment.", self.now_ms);
            }
            Action::Orbits => {
                self.show_orbits = !self.show_orbits;
                self.ui.set_toggles(self.show_orbits, self.show_labels);
            }
            Action::Labels => {
                self.show_labels = !self.show_labels;
                self.ui.set_toggles(self.show_orbits, self.show_labels);
            }
            Action::Journal => {
                let open = !self.ui.journal_open();
                self.ui.show_journal(open, &self.visited);
            }
            Action::Help => self.ui.show_help(!self.ui.help_open()),
            Action::CloseOverlay => self.ui.close_overlays(),
            Action::Fullscreen => {
                let doc = web_sys::window().and_then(|w| w.document());
                if let Some(doc) = doc {
                    if doc.fullscreen_element().is_some() {
                        doc.exit_fullscreen();
                    } else if self.ui.root.request_fullscreen().is_err() {
                        self.ui.toast("Full screen is not available in this browser.", self.now_ms);
                    }
                }
            }
            Action::Tour => {
                self.ui.hide_intro();
                self.act(Action::Fly(0));
            }
            Action::Explore => {
                self.ui.hide_intro();
                self.ui.toast("Free flight: drag to look, W A S D to move, scroll to change speed.", self.now_ms);
                self.go_free();
            }
            Action::Home => {
                self.ui.hide_intro();
                self.travel_to(0, 0, OVERVIEW);
                self.overview = true;
            }
        }
    }

    fn go_free(&mut self) {
        self.mode = Mode::Free;
        self.overview = false;
        self.sun_dir = None;
    }

    /// The body under a screen point (`camera::pick`): the one whose disc,
    /// or for tiny ones a 14 px target (22 px for a finger), the point lies
    /// most centrally in, unless a nearer disc hides it there; or the
    /// planet whose rings it lies on.
    fn pick(&self, x: f64, y: f64, touch: bool) -> Option<usize> {
        let least = if touch { 22.0 } else { 14.0 };
        let ray = self.cam.ray(x, y, self.width, self.height);
        let hits: Vec<Hit> = BODIES
            .iter()
            .enumerate()
            .filter(|(i, b)| self.sim.states[*i].exists && !b.is_region())
            .filter_map(|(i, b)| {
                let st = &self.sim.states[i];
                let rel = st.pos - self.cam.pos;
                let (sx, sy, depth) = self.cam.project(rel, self.width, self.height)?;
                let disc = st.radius * self.cam.pixels_per_unit(depth, self.height);
                // A world drawn as an outline hides nothing behind it.
                let solid = if b.look.shade == crate::catalog::Shade::Ghost { 0.0 } else { disc };
                let offset = ((sx - x).powi(2) + (sy - y).powi(2)).sqrt();
                // The rings as they are drawn: a flat annulus in the
                // equatorial plane, in equatorial radii (Renderer::draw).
                let ring = b.look.rings.is_some_and(|rings| {
                    let r_eq = st.radius * f64::from(b.look.shape[0]);
                    ring_hit(ray, rel, st.frame.y, f64::from(rings.inner) * r_eq, f64::from(rings.outer) * r_eq).is_some()
                });
                Some(Hit { index: i, offset, disc: solid, target: disc.max(least), depth, ring })
            })
            .collect();
        crate::camera::pick(&hits)
    }

    // --- moving -----------------------------------------------------------------

    fn drag(&mut self, dx: f64, dy: f64) {
        let k = self.cam.fov / self.height;
        match &mut self.mode {
            Mode::Free => {
                let q = DQuat::from_axis_angle(self.cam.up(), dx * k) * DQuat::from_axis_angle(self.cam.right(), dy * k);
                self.cam.rot = (q * self.cam.rot).normalize();
            }
            Mode::Orbit { offset, .. } => {
                let k = k * 1.6;
                let q = DQuat::from_axis_angle(self.cam.up(), -dx * k) * DQuat::from_axis_angle(self.cam.right(), -dy * k);
                *offset = q * *offset;
                self.cam.rot = (q * self.cam.rot).normalize();
            }
            Mode::Travel(_) => {}
        }
    }

    fn zoom(&mut self, dy: f64) {
        match &mut self.mode {
            Mode::Orbit { target, offset, .. } => {
                let st = &self.sim.states[*target];
                let min = (st.radius * 1.12).max(0.01);
                let len = (offset.length() * (dy * 0.0012).exp()).clamp(min, FARTHEST);
                *offset = offset.normalize() * len;
            }
            Mode::Free => {
                self.throttle = (self.throttle * (-dy * 0.0012).exp()).clamp(0.02, 50.0);
                // A zoom key held changes the speed every frame: the notice
                // is written, and the labels moved off it, as its figure
                // changes, not sixty times a second.
                let text = format!("Speed × {}", fmt_num(self.throttle, if self.throttle < 1.0 { 2 } else { 1 }));
                if !self.ui.toast_says(&text) {
                    self.ui.toast(&text, self.now_ms);
                }
            }
            Mode::Travel(_) => {}
        }
    }

    fn start_travel(&mut self, subject: usize) {
        let (target, end) = self.sim.vantage(subject);
        self.travel_to(subject, target, end);
    }

    fn travel_to(&mut self, subject: usize, target: usize, end: DVec3) {
        let tp = self.sim.states[target].pos;
        let mut start = self.cam.pos - tp;
        if start.length() < 1e-9 {
            start = end * 2.0;
        }
        let ratio = (start.length() / end.length()).max(end.length() / start.length());
        let turn = start.normalize().angle_between(end.normalize());
        self.overview = false;
        self.sun_dir = None;
        let duration = if self.reduced_motion { 0.0 } else { (1.4 + 0.7 * ratio.ln() + 0.5 * turn).clamp(1.4, 8.0) };
        self.mode = Mode::Travel(Travel { target, subject, start, end, from_rot: self.cam.rot, t: 0.0, duration });
    }

    /// Keep the visited object clear of the panel: centred in the space
    /// above a bottom sheet (phones) or beside a side panel that reaches the
    /// middle of the screen, and a little further away if that space is small.
    fn framing_goal(&self) -> (DVec2, f64) {
        let none = (DVec2::ZERO, 1.0);
        if self.overview || matches!(self.mode, Mode::Free) {
            return none;
        }
        let Some((left, top, _, _)) = self.ui.panel_rect() else { return none };
        let (w, h) = (self.width, self.height);
        // How big a planet looks from its usual viewing distance, as a share of the height.
        let size = 0.25 * h;
        if top > h * 0.25 && left < w * 0.2 {
            let above = self.ui.hud_bottom().clamp(0.0, top * 0.4);
            let free = (top - above).max(h * 0.15);
            let cy = above + free / 2.0;
            (DVec2::new(0.0, 1.0 - 2.0 * cy / h), (size / (0.4 * free)).clamp(1.0, 3.0))
        } else if left > w * 0.3 && left < w * 0.62 {
            (DVec2::new(left / w - 1.0, 0.0), (size / (0.4 * left)).clamp(1.0, 3.0))
        } else {
            none
        }
    }

    fn move_camera(&mut self, dt: f64) {
        let ease_in = 1.0 - (-dt * 5.0).exp();
        self.cam.shift += (self.frame_goal.0 - self.cam.shift) * ease_in;
        self.frame_k += (self.frame_goal.1 - self.frame_k) * ease_in;
        let k = self.frame_k;
        let held = |app: &App, codes: &[&str]| codes.iter().any(|c| app.keys.contains(*c));
        let mut thrust = DVec3::ZERO;
        for (codes, dir) in [
            (&["KeyW"][..], DVec3::NEG_Z),
            (&["KeyS"][..], DVec3::Z),
            (&["KeyA"][..], DVec3::NEG_X),
            (&["KeyD"][..], DVec3::X),
            (&["KeyR"][..], DVec3::Y),
            (&["KeyF"][..], DVec3::NEG_Y),
        ] {
            if held(self, codes) {
                thrust += dir;
            }
        }
        if thrust != DVec3::ZERO && !matches!(self.mode, Mode::Free) {
            self.go_free();
        }
        let turn_x = (held(self, &["ArrowLeft"]) as i32 - held(self, &["ArrowRight"]) as i32) as f64;
        let turn_y = (held(self, &["ArrowUp"]) as i32 - held(self, &["ArrowDown"]) as i32) as f64;
        let roll = (held(self, &["KeyQ"]) as i32 - held(self, &["KeyE"]) as i32) as f64;
        // + and − held zoom steadily, as the arrows turn steadily; a wheel
        // notch away from the user zooms in, so in is the negative way.
        // (Zero's signum is 1, so the sum is tested before it is signed.)
        let zoom = self.zoom_keys.values().sum::<f64>();
        if zoom != 0.0 {
            self.zoom(-zoom.signum() * KEY_ZOOM_PER_SECOND * dt);
        }

        match self.mode {
            Mode::Free => {
                let rate = 1.1 * dt;
                let q = DQuat::from_axis_angle(self.cam.up(), turn_x * rate)
                    * DQuat::from_axis_angle(self.cam.right(), turn_y * rate)
                    * DQuat::from_axis_angle(self.cam.forward(), -roll * rate);
                self.cam.rot = (q * self.cam.rot).normalize();
                if thrust != DVec3::ZERO {
                    let boost = if held(self, &["ShiftLeft", "ShiftRight"]) { 5.0 } else { 1.0 };
                    let speed = self.throttle * boost * self.nearest_surface().0.max(0.004) * 0.9;
                    self.cam.pos += (self.cam.rot * thrust.normalize()) * speed * dt;
                    // The scene ends where the zoom does; pushing on past the
                    // edge only keeps the notice up.
                    let r = self.cam.pos.length();
                    if r > FARTHEST {
                        self.cam.pos *= FARTHEST / r;
                        self.ui
                            .toast("The edge of the scene: 1,000,000 AU from the Sun, ten times the Oort cloud's outer edge.", self.now_ms);
                    }
                }
            }
            Mode::Orbit { target, mut offset, subject } => {
                // A moon's light comes from its planet's direction, not its
                // own drawn one, which swings up to about 10° each orbit:
                // following that shook the view at a fast time warp.
                if let Some(d) = self.sim.light_dir(target) {
                    if let Some(prev) = self.sun_dir {
                        let q = DQuat::from_rotation_arc(prev, d);
                        offset = q * offset;
                        self.cam.rot = (q * self.cam.rot).normalize();
                        self.mode = Mode::Orbit { target, offset, subject };
                    }
                    self.sun_dir = Some(d);
                }
                if turn_x != 0.0 || turn_y != 0.0 {
                    let a = 1.2 * dt;
                    let q = DQuat::from_axis_angle(self.cam.up(), -turn_x * a) * DQuat::from_axis_angle(self.cam.right(), turn_y * a);
                    self.mode = Mode::Orbit { target, offset: q * offset, subject };
                    self.cam.rot = (q * self.cam.rot).normalize();
                }
                if let Mode::Orbit { target, offset, .. } = self.mode {
                    self.cam.pos = self.sim.states[target].pos + offset * k;
                }
            }
            Mode::Travel(mut t) => {
                t.t += dt;
                let s = if t.duration > 0.0 { (t.t / t.duration).min(1.0) } else { 1.0 };
                let e = ease(s);
                let d = (t.start.length().ln() * (1.0 - e) + (t.end.length() * k).ln() * e).exp();
                let arc = DQuat::from_rotation_arc(t.start.normalize(), t.end.normalize());
                let dir = DQuat::IDENTITY.slerp(arc, e) * t.start.normalize();
                let tp = self.sim.states[t.target].pos;
                self.cam.pos = tp + dir * d;
                self.keep_outside_bodies(Some(t.target));
                // Arrive with ecliptic north up, whatever way you were rolled.
                let level = |f: DVec3, up: DVec3| if f.normalize().dot(DVec3::Y).abs() < 0.97 { DVec3::Y } else { up };
                let look = look_rotation(tp - self.cam.pos, level(tp - self.cam.pos, self.cam.up()));
                self.cam.rot = t.from_rot.slerp(look, smoothstep(s / 0.35)).normalize();
                if s >= 1.0 {
                    self.cam.pos = tp + t.end * k;
                    self.cam.rot = look_rotation(-t.end, level(-t.end, self.cam.up()));
                    self.mode = Mode::Orbit { target: t.target, offset: t.end, subject: t.subject };
                    self.arrive(t.subject);
                } else {
                    self.mode = Mode::Travel(t);
                }
                return;
            }
        }
        self.keep_outside_bodies(None);
    }

    /// Never fly inside a planet: push the camera back out to just above
    /// the surface.
    fn keep_outside_bodies(&mut self, except: Option<usize>) {
        for (i, st) in self.sim.states.iter().enumerate() {
            if Some(i) == except || st.radius <= 0.0 || !st.exists || BODIES[i].look.shade == crate::catalog::Shade::Ghost {
                continue;
            }
            let shape = BODIES[i].look.shape;
            let r = st.radius * shape[0].max(shape[1]).max(shape[2]) as f64 * 1.06;
            let d = self.cam.pos - st.pos;
            if d.length() < r {
                self.cam.pos = st.pos + d.normalize_or(DVec3::Y) * r;
                if let Mode::Orbit { target, offset, subject } = self.mode {
                    if target == i {
                        self.mode = Mode::Orbit { target, offset: offset.normalize() * r, subject };
                    }
                }
            }
        }
    }

    /// Distance to the nearest surface (display units) and whose it is.
    fn nearest_surface(&self) -> (f64, usize) {
        let mut best = (f64::MAX, 0);
        for (i, st) in self.sim.states.iter().enumerate() {
            if !st.exists || BODIES[i].is_region() {
                continue;
            }
            let d = ((self.cam.pos - st.pos).length() - st.radius).max(0.0);
            if d < best.0 {
                best = (d, i);
            }
        }
        best
    }

    fn arrive(&mut self, subject: usize) {
        if self.overview {
            self.arrived = Some("Above the planets. Click anything to read about it.".to_string());
            return;
        }
        let b = &BODIES[subject];
        // A spacecraft not yet launched on this date is nothing to chart; it
        // goes into the journal once time reaches its launch with you beside
        // it (see check_journal).
        if self.sim.states[subject].exists {
            self.visit(subject);
        }
        if self.selected != Some(subject) {
            self.act(Action::Select(subject));
        }
        // Mid-sentence, the Sun and the Moon lose their capital: the "The"
        // of their names is the article, as the panel's "Moon of Earth" and
        // its "In Earth's shadow" take it.
        let name = b.name.strip_prefix("The ").map_or_else(|| b.name.to_string(), |rest| format!("the {rest}"));
        self.arrived = Some(match b.kind {
            Kind::Region => format!("Arrived: {}", b.name),
            _ => format!("Arrived at {name}"),
        });
    }

    /// Says in one notice where a trip ended and what was charted this
    /// frame. Notices raised one after another in a frame replace each
    /// other before any is drawn: arriving in a region hid its journal
    /// entry, and charting the heliosphere on arrival at Voyager 1 hid the
    /// arrival.
    fn announce(&mut self) {
        let arrived = self.arrived.take();
        let charted = std::mem::take(&mut self.charted);
        let n = self.visited.iter().filter(|&&v| v).count();
        let names: Vec<&str> = charted.iter().map(|&i| BODIES[i].name).collect();
        let journal = match names.len() {
            0 => None,
            _ if n == BODIES.len() => Some("Journal complete: you have charted the whole Solar System.".to_string()),
            1 => Some(format!("New journal entry: {} ({n}/{})", names[0], BODIES.len())),
            _ => Some(format!("New journal entries: {} ({n}/{})", names.join(", "), BODIES.len())),
        };
        let text = match (arrived, journal) {
            (Some(a), Some(j)) => format!("{}. {j}", a.trim_end_matches('.')),
            (Some(text), None) | (None, Some(text)) => text,
            (None, None) => return,
        };
        self.ui.toast(&text, self.now_ms);
    }

    // --- the journal ---------------------------------------------------------

    /// Charts body `i`, if it is not in the journal yet; `announce` says so.
    fn visit(&mut self, i: usize) {
        if self.visited[i] {
            return;
        }
        self.visited[i] = true;
        if self.selected == Some(i) {
            self.ui.mark_charted();
        }
        if let Some(storage) = &self.storage {
            let ids: Vec<&str> = BODIES.iter().zip(&self.visited).filter(|(_, &v)| v).map(|(b, _)| b.id).collect();
            storage.set_item(JOURNAL_KEY, &ids.join(",")).ok();
        }
        self.ui.update_journal(&self.visited);
        self.charted.push(i);
    }

    fn check_journal(&mut self) {
        // Nothing is charted while the title card is up.
        if self.ui.intro_open() {
            return;
        }
        let at = self.standpoint();
        let au = self.sun_distance(at);
        // Regions count when you stop in them, not when the autopilot
        // carries you through on the way somewhere else. A trip's own
        // subject is charted when it arrives, so that the arrival notice
        // can say so; charted on the final approach, its notice was cut
        // short by the arrival's a moment later.
        let passing = matches!(self.mode, Mode::Travel(_));
        let heading = match self.mode {
            Mode::Travel(t) if !self.overview => Some(t.subject),
            _ => None,
        };
        for (i, b) in BODIES.iter().enumerate() {
            if self.visited[i] || !self.sim.states[i].exists || (passing && b.is_region()) || heading == Some(i) {
                continue;
            }
            let near = match b.id {
                "asteroid-belt" => (2.1..3.3).contains(&au),
                "kuiper-belt" => (30.0..50.0).contains(&au),
                "heliosphere" => au > 110.0,
                "oort-cloud" => au > 2_000.0,
                _ if b.is_region() => false,
                _ => (at - self.sim.states[i].pos).length() < self.sim.view_distance(i) * 2.0,
            };
            if near {
                self.visit(i);
            }
        }
    }

    /// Where you stand: the camera, or while circling an object the place
    /// before the step back that keeps the object clear of an open panel.
    /// That step depends on the screen, and on a phone it would put a
    /// visitor to the Sun out in the asteroid belt and one to the
    /// heliosphere out in the Oort cloud. The journal and the readout both
    /// go by this.
    fn standpoint(&self) -> DVec3 {
        match self.mode {
            Mode::Orbit { target, offset, .. } => self.sim.states[target].pos + offset,
            _ => self.cam.pos,
        }
    }

    /// How far from the Sun a point of view at `at` really is, in AU. Visiting
    /// an object, it is beside that object (`Sim::visitor_au`), so the readout
    /// gives the distance the panel does; anywhere else (free flight, the
    /// overview, a region's vantage point) it is where it stands in the
    /// squeezed scene.
    fn sun_distance(&self, at: DVec3) -> f64 {
        match self.mode {
            Mode::Orbit { target, subject, .. } if target == subject && !self.overview => self.sim.visitor_au(target, at).length(),
            _ => Sim::au_from_sun(at),
        }
    }

    // --- readouts ---------------------------------------------------------------

    fn place_labels(&mut self) {
        let cam_au = Sim::au_from_sun(self.cam.pos);
        let selected = self.selected;
        let rank = |i: usize| -> i32 {
            if Some(i) == selected {
                return -1;
            }
            match BODIES[i].kind {
                Kind::Star => 0,
                Kind::Planet => 1,
                Kind::DwarfPlanet | Kind::Region | Kind::Hypothetical => 2,
                Kind::Moon => 4,
                _ => 3,
            }
        };
        let (w, h) = (self.width, self.height);
        let project = |i: usize| -> Option<(f64, f64, f64, f64)> {
            let st = &self.sim.states[i];
            if !st.exists {
                return None;
            }
            let (x, y, depth) = self.cam.project(st.pos - self.cam.pos, w, h)?;
            Some((x, y, st.radius * self.cam.pixels_per_unit(depth, h), (st.pos - self.cam.pos).length()))
        };
        let on_screen = |p: Option<(f64, f64, f64, f64)>| p.is_some_and(|(x, y, _, _)| x > 0.0 && x < w && y > 0.0 && y < h);
        let screen: Vec<Option<(f64, f64, f64, f64)>> = (0..BODIES.len()).map(project).collect();
        // Discs big enough to hide what is behind them.
        let discs: Vec<(usize, f64, f64, f64, f64)> = screen
            .iter()
            .enumerate()
            .filter(|&(i, _)| !BODIES[i].is_region() && BODIES[i].look.shade != crate::catalog::Shade::Ghost)
            .filter_map(|(i, p)| p.filter(|p| p.2 > 3.0).map(|(x, y, r, d)| (i, x, y, r, d)))
            .collect();
        let sun = screen[0];

        let mut order: Vec<usize> = (0..BODIES.len()).collect();
        order.sort_by_key(|&i| rank(i));
        let mut placed = self.obstacles.clone();
        let reserved = placed.len();
        let mut shown = vec![false; BODIES.len()];
        for i in order {
            let b = &BODIES[i];
            let is_selected = Some(i) == selected;
            // Far-flung things are labelled once you are far enough out to care.
            let relevant = is_selected
                || match b.motion {
                    Motion::Region { at: (_, _, au), .. } => cam_au > au * 0.2,
                    Motion::Probe { .. } => cam_au > 8.0,
                    Motion::Fixed { .. } => cam_au > 15.0,
                    _ => true,
                };
            let mut at = None;
            if let (true, true, Some((x, y, r, dist))) = (self.show_labels || is_selected, relevant, screen[i]) {
                let r = r.min(h);
                let mut visible = r < h * 0.9;
                // Hidden behind a nearer planet or moon.
                visible &= !discs.iter().any(|&(j, dx, dy, dr, dd)| j != i && dd < dist && (x - dx).powi(2) + (y - dy).powi(2) < dr * dr);
                if !is_selected {
                    match (b.kind, self.sim.parent[i]) {
                        // A moon (or Webb, at Earth's L2) is labelled once it
                        // separates from its planet, and alongside the planet's
                        // own label when that is in view.
                        (Kind::Moon | Kind::Spacecraft, Some(p)) if p != 0 => {
                            let sep = (self.sim.states[i].pos - self.sim.states[p].pos).length() * self.cam.pixels_per_unit(dist, h);
                            visible &= sep > 28.0 && (shown[p] || !on_screen(screen[p]));
                        }
                        // From far out, the inner planets crowd the Sun.
                        (Kind::Star | Kind::Region, _) => {}
                        (_, None | Some(0)) => {
                            if let Some((sx, sy, _, _)) = sun {
                                visible &= (x - sx).powi(2) + (y - sy).powi(2) > 24.0 * 24.0 || r > 6.0;
                            }
                        }
                        _ => {}
                    }
                }
                let (lw, lh) = self.ui.label_size(i);
                let candidates = [
                    (x, y + r + 6.0),
                    (x, y - r - 6.0 - lh),
                    (x + r + 8.0 + lw / 2.0, y - lh / 2.0),
                    (x - r - 8.0 - lw / 2.0, y - lh / 2.0),
                ];
                if visible {
                    for (lx, ly) in candidates {
                        let rect = (lx - lw / 2.0, ly, lx + lw / 2.0, ly + lh);
                        // Whole on screen: the layer clips a label that
                        // crosses an edge to its last letters.
                        let fits = rect.0 >= 0.0 && rect.2 <= w && rect.1 >= 0.0 && rect.3 <= h;
                        let hits = |list: &[(f64, f64, f64, f64)]| {
                            list.iter().any(|p| rect.0 < p.2 && rect.2 > p.0 && rect.1 < p.3 && rect.3 > p.1)
                        };
                        // The selected label may overlap other labels, but not the controls.
                        let clear = !hits(&placed[..reserved]) && (is_selected || !hits(&placed[reserved..]));
                        // Nor over the disc of anything nearer than the object it names.
                        let behind = discs.iter().any(|&(j, dx, dy, dr, dd)| {
                            let (nx, ny) = (dx.clamp(rect.0, rect.2), dy.clamp(rect.1, rect.3));
                            j != i && dd < dist && (nx - dx).powi(2) + (ny - dy).powi(2) < dr * dr
                        });
                        let clear = clear && !behind;
                        if fits && clear {
                            placed.push(rect);
                            at = Some((lx, ly));
                            break;
                        }
                    }
                }
            }
            shown[i] = at.is_some();
            self.ui.place_label(i, at, is_selected);
        }
    }

    fn update_hud(&mut self) {
        let (y, m, d, hh, mm) = astro::civil_from_days(self.days);
        let date = format!("{d} {} {y}, {hh:02}:{mm:02} UTC", MONTHS[(m - 1) as usize]);
        let warp = match (self.paused, self.reverse) {
            (true, _) => "Time paused".to_string(),
            (false, true) => format!("{} backwards", WARPS[self.warp].1),
            (false, false) => WARPS[self.warp].1.to_string(),
        };
        let r = self.sun_distance(self.standpoint());
        let where_ = format!("{} from the Sun · sunlight here is {} old", fmt_au(r), fmt_duration(r * astro::LIGHT_SECONDS_PER_AU));
        let near = match self.mode {
            Mode::Orbit { .. } if self.overview => "Overview: above the planets".to_string(),
            Mode::Travel(_) if self.overview => "Flying to the overview".to_string(),
            Mode::Orbit { subject, .. } | Mode::Travel(Travel { subject, .. }) => {
                let verb = if matches!(self.mode, Mode::Travel(_)) { "Flying to" } else { "Visiting" };
                format!("{verb}: {}", BODIES[subject].name)
            }
            Mode::Free => format!("Free flight · nearest: {}", BODIES[self.nearest_surface().1].name),
        };
        self.ui.set_hud(date, warp, where_, near);
        self.update_live();
    }

    fn update_live(&mut self) {
        let Some(i) = self.selected else { return };
        let b = &BODIES[i];
        let earth = self.sim.states[crate::catalog::index_of("earth").unwrap_or(3)].au;
        let au = self.sim.states[i].au;
        let text = match (b.id, &b.motion) {
            (_, Motion::Region { .. }) => String::new(),
            ("earth", _) => format!("Right now: {} from the Sun.", fmt_au(au.length())),
            ("sun", _) => format!(
                "Right now: {} from Earth; its light takes {} to arrive.",
                fmt_au(earth.length()),
                fmt_duration(earth.length() * astro::LIGHT_SECONDS_PER_AU)
            ),
            ("planet-nine", _) => "Its true position, if it exists, is unknown.".to_string(),
            (_, Motion::Probe { launched, .. } | Motion::Craft { launched, .. } | Motion::Lagrange { launched, .. })
                if !self.sim.states[i].exists =>
            {
                format!("Not launched yet on this date (launch {}).", launched.floor())
            }
            _ => {
                let de = (au - earth).length();
                let what = if b.kind == Kind::Spacecraft { "radio signals take" } else { "light takes" };
                // A moon with more than half the Sun hidden behind its planet
                // is drawn all but black (the Moon in copper), which could
                // pass for a fault: the panel says what is happening.
                let shadow = match (b.motion, self.sim.parent[i]) {
                    (Motion::Moon { .. } | Motion::Lunar, Some(p)) if self.sim.states[i].sunlight < 0.5 => {
                        let planet = BODIES[p].name.trim_start_matches("The ");
                        let event = if matches!(b.motion, Motion::Lunar) { ": a lunar eclipse" } else { "" };
                        format!(" In {planet}'s shadow{event}.")
                    }
                    _ => String::new(),
                };
                format!(
                    "Right now: {} from the Sun · {} from Earth · {what} {} to reach Earth.{shadow}",
                    fmt_au(au.length()),
                    fmt_au(de),
                    fmt_duration(de * astro::LIGHT_SECONDS_PER_AU)
                )
            }
        };
        self.ui.set_live(text);
    }
}
