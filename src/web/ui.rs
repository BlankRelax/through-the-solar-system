//! The HTML around the canvas: labels on objects, the readout, the controls,
//! the information panel, the journal and the help card.
//!
//! The fixed parts are a template written here; everything that comes from
//! the catalogue is set with `textContent`, never parsed as HTML.

use crate::catalog::{Body, Kind, BODIES};
use std::cell::Cell;
use wasm_bindgen::JsCast;
use web_sys::{Document, Element, FocusOptions, HtmlCanvasElement, HtmlElement};

const TEMPLATE: &str = r#"
<canvas class="tss-canvas" role="img" aria-label="A 3D view of the Solar System. Use the object labels, the panel and the controls below to explore it."></canvas>
<div class="tss-labels"></div>
<div class="tss-hud">
  <p class="tss-title">Through the Solar System</p>
  <p><span class="tss-date"></span><span class="tss-warp" aria-live="polite"></span></p>
  <p class="tss-where"></p>
  <p class="tss-near"></p>
</div>
<div class="tss-bar" role="group" aria-label="Controls">
  <div class="tss-group">
    <button type="button" data-action="home" aria-keyshortcuts="Home 0" title="Overview (Home or 0)">Overview</button>
    <button type="button" data-action="prev" aria-label="Previous stop" aria-keyshortcuts="[ P" title="Previous stop ([ or P)">&#8249;</button>
    <button type="button" data-action="next" class="tss-primary" aria-keyshortcuts="] N" title="Next stop (] or N)">Next stop &#8250;</button>
  </div>
  <div class="tss-group tss-time" role="group" aria-label="Time">
    <button type="button" data-action="slower" aria-label="Slow time down" aria-keyshortcuts="," title="Slower ( , )">&#171;</button>
    <button type="button" data-action="pause" class="tss-pause" aria-label="Pause time" aria-keyshortcuts="Space" title="Pause (Space)">&#10074;&#10074;</button>
    <button type="button" data-action="faster" aria-label="Speed time up" aria-keyshortcuts="." title="Faster ( . )">&#187;</button>
    <button type="button" data-action="reverse" aria-pressed="false" aria-keyshortcuts="B" title="Run time backwards (B)">Reverse</button>
    <button type="button" data-action="now" aria-keyshortcuts="T" title="Back to the present (T)">Now</button>
  </div>
  <div class="tss-group">
    <button type="button" data-action="orbits" aria-pressed="true" aria-keyshortcuts="O" title="Orbits (O)">Orbits</button>
    <button type="button" data-action="labels" aria-pressed="true" aria-keyshortcuts="L" title="Labels (L)">Labels</button>
    <button type="button" data-action="journal" class="tss-journal-button" aria-keyshortcuts="J" title="Journal (J)">Journal</button>
    <button type="button" data-action="help" aria-label="Help, scale and credits" aria-keyshortcuts="H ?" title="Help (H or ?)">?</button>
    <button type="button" data-action="fullscreen" aria-label="Full screen" title="Full screen">&#x26F6;</button>
  </div>
</div>
<aside class="tss-panel" hidden aria-label="About the selected object"><div class="tss-panel-scroll"></div></aside>
<div class="tss-toast" role="status" aria-live="polite"></div>
<div class="tss-overlay tss-intro">
  <div class="tss-card" role="dialog" aria-modal="true" aria-labelledby="tss-intro-title" tabindex="-1">
    <p class="tss-kicker">An annotated flight</p>
    <h2 id="tss-intro-title">Through the Solar System</h2>
    <p>You are a point of view, free to drift from the Sun out to the Oort cloud. Every object is annotated with <strong>verified facts</strong>, each with its source, and <strong>hypotheses</strong>, each labelled with how settled it is.</p>
    <p>The planets are where they really are right now, worked out from NASA/JPL orbital elements, and time runs at one hour per second. Distances and sizes are squeezed so it all fits &mdash; see Help for the true scale.</p>
    <div class="tss-actions">
      <button type="button" data-action="tour" class="tss-primary">Begin the grand tour</button>
      <button type="button" data-action="explore" aria-keyshortcuts="Escape">Fly freely</button>
    </div>
    <p class="tss-small">Drag to look around &middot; W A S D to fly &middot; click any object to read about it &middot; H for help</p>
  </div>
</div>
<div class="tss-overlay tss-help" hidden>
  <div class="tss-card tss-card--wide" role="dialog" aria-modal="true" aria-label="Help" tabindex="-1">
    <h2>How to fly</h2>
    <dl class="tss-keys">
      <div><dt>Drag</dt><dd>Look around, or circle the object you are visiting</dd></div>
      <div><dt>Scroll / pinch, + / &minus;</dt><dd>Zoom in and out, or change speed in free flight</dd></div>
      <div><dt>W A S D</dt><dd>Fly forward, back, left and right</dd></div>
      <div><dt>R / F</dt><dd>Up / down</dd></div>
      <div><dt>Q / E</dt><dd>Roll</dd></div>
      <div><dt>Arrow keys</dt><dd>Turn (or circle the object you are visiting)</dd></div>
      <div><dt>Shift</dt><dd>Fly five times faster</dd></div>
      <div><dt>Click</dt><dd>Select an object and read about it</dd></div>
      <div><dt>Double-click, G, Enter</dt><dd>Fly to the selected object, or to the label that has keyboard focus</dd></div>
      <div><dt>[ / ], P / N</dt><dd>Previous and next stop on the grand tour</dd></div>
      <div><dt>Home or 0</dt><dd>Back to the overview above the planets</dd></div>
      <div><dt>Space</dt><dd>Pause or resume time</dd></div>
      <div><dt>, and .</dt><dd>Slow time down or speed it up</dd></div>
      <div><dt>B</dt><dd>Run time backwards, or forwards again</dd></div>
      <div><dt>T</dt><dd>Back to the present moment</dd></div>
      <div><dt>O, L, J, H or ?</dt><dd>Orbits, labels, journal, this help</dd></div>
      <div><dt>Esc</dt><dd>Close a panel, or stop and fly freely</dd></div>
    </dl>
    <h2>About the scale</h2>
    <p>Space is almost entirely empty. If the Sun were a beach ball 70 cm wide, Earth would be a peppercorn 75 m away, Neptune would be 2.3 km away, Voyager 1 about 13 km away &mdash; and the nearest star, Proxima Centauri, a grapefruit-sized red dwarf some 20,000 km away.</p>
    <p>So that everything fits, this view squeezes distances from the Sun (drawn in proportion to the square root of the real distance) and enlarges sizes. <strong>Directions are true</strong>: each planet, dwarf planet and comet sits in its real direction from the Sun for the date shown, computed from NASA/JPL orbital elements, and Earth and the Moon turn to show the right side to the Sun. The other moons sit at squeezed distances from their planets, but most within a few degrees of their true directions from them; spacecraft positions are approximate. Every number in the panels is the real value.</p>
    <h2>Reading the annotations</h2>
    <ul class="tss-legend">
      <li><span class="tss-badge tss-badge--fact">Verified fact</span> Established by measurement or observation; the source is named.</li>
      <li><span class="tss-badge tss-badge--leading">Leading hypothesis</span> The explanation most researchers favour, not yet proven.</li>
      <li><span class="tss-badge tss-badge--supported">Supported by evidence</span> Backed by direct evidence, but not beyond doubt.</li>
      <li><span class="tss-badge tss-badge--debated">Debated</span> Serious competing explanations.</li>
      <li><span class="tss-badge tss-badge--open">Open question</span> No accepted answer yet.</li>
      <li><span class="tss-badge tss-badge--disputed">Disputed</span> A claim later work has challenged.</li>
      <li><span class="tss-badge tss-badge--speculative">Speculative</span> An idea with little or no direct evidence.</li>
    </ul>
    <h2>Credits</h2>
    <p class="tss-small">Planet, Sun, Moon, ring and Milky Way maps: <a href="https://www.solarsystemscope.com/textures/" target="_blank" rel="noopener">Solar System Scope</a> (CC BY 4.0), based on NASA mission data. Orbits: NASA/JPL approximate planetary elements (E. M. Standish) and published elements for smaller bodies. Rotation: IAU Working Group on Cartographic Coordinates and Rotational Elements. Other surfaces are drawn procedurally as approximations. Written in Rust, drawn with WebGL2.</p>
    <div class="tss-actions"><button type="button" data-action="close-overlay" class="tss-primary" aria-keyshortcuts="Escape">Back to the flight</button></div>
  </div>
</div>
<div class="tss-overlay tss-journal" hidden>
  <div class="tss-card tss-card--wide" role="dialog" aria-modal="true" aria-label="Journal" tabindex="-1">
    <h2>Journal</h2>
    <p class="tss-journal-count"></p>
    <ul class="tss-journal-list"></ul>
    <div class="tss-actions"><button type="button" data-action="close-overlay" class="tss-primary" aria-keyshortcuts="Escape">Back to the flight</button></div>
  </div>
</div>
"#;

/// A button's tooltip names its key for a mouse user; aria-keyshortcuts
/// names it to assistive technology, which cannot hover (the buttons in
/// the template carry both, and the panel's are given theirs as they are
/// made). A shortcut needing Shift is written as the character it types.
const FLY_KEYS: &str = "G Enter";

/// Added to the panel's kind line once its object is in the journal.
const IN_JOURNAL: &str = " · in your journal";

thread_local! {
    /// How many games this page has made. Each numbers the ids of its two
    /// headings, which name its title card and its panel (aria-labelledby):
    /// with one id for every game, two games on a page, which `start`
    /// allows, both named their panels after the first game's heading.
    static GAMES_MADE: Cell<u32> = const { Cell::new(0) };
}

/// Where the notice sits when nothing is in its way: this far from the top,
/// centred (the stylesheet's defaults for `--tss-toast-top` and
/// `--tss-toast-left`), and this clear of the readout, a panel and the edges.
const TOAST_TOP: f64 = 12.0;
const TOAST_GAP: f64 = 8.0;
/// The least room the notice is held to beside a panel: narrower, a word
/// would no longer fit on a line.
const TOAST_MIN: f64 = 160.0;

pub struct Ui {
    doc: Document,
    pub root: HtmlElement,
    pub canvas: HtmlCanvasElement,
    labels_layer: HtmlElement,
    labels: Vec<Option<HtmlElement>>,
    label_shown: Vec<Option<(i32, i32)>>,
    /// Each label's size on screen (width, height, CSS px), measured once
    /// the browser has laid the labels out; see `measure_labels`.
    label_size: Vec<(f64, f64)>,
    labels_measured: bool,
    /// The canvas carries `is-over` while a click would pick something.
    pointer_over: bool,
    hud: HtmlElement,
    /// The room the readout is held to beside an open panel, in CSS px,
    /// as last given to the stylesheet; see `fit_hud`.
    hud_max: Option<i32>,
    /// How far up from the game's bottom edge the control bar reaches, and
    /// how far down from its top edge the readout does, in CSS px, as last
    /// given to the stylesheet; see `fit_panel`.
    panel_room: Option<(i32, i32)>,
    bar: HtmlElement,
    date: HtmlElement,
    where_: HtmlElement,
    near: HtmlElement,
    warp: HtmlElement,
    pause: HtmlElement,
    reverse: HtmlElement,
    orbits: HtmlElement,
    labels_button: HtmlElement,
    journal_button: HtmlElement,
    fullscreen: HtmlElement,
    panel: HtmlElement,
    panel_scroll: HtmlElement,
    /// The id of the panel's heading, which names the panel; this game's own.
    panel_title: String,
    live: Option<HtmlElement>,
    toast: HtmlElement,
    toast_until: f64,
    /// The room the notice is held to beside an open panel, in CSS px, as
    /// last given to the stylesheet; see `place_toast`.
    toast_max: Option<i32>,
    intro: HtmlElement,
    help: HtmlElement,
    journal: HtmlElement,
    journal_count: HtmlElement,
    journal_items: Vec<HtmlElement>,
    /// Where keyboard focus goes back to when the open card closes: the
    /// button that opened it, or the game itself.
    returns: Option<HtmlElement>,
    texts: [String; 5],
    /// The panel or the notice has appeared, gone or changed since the
    /// labels last made way for them; see `take_change`.
    changed: bool,
}

fn find(root: &HtmlElement, sel: &str) -> HtmlElement {
    root.query_selector(sel).ok().flatten().and_then(|e| e.dyn_into().ok()).unwrap_or_else(|| panic!("missing {sel}"))
}

/// Moves keyboard focus to `el` without scrolling it into view: the game
/// may sit part-way down a page, and a click on it or a closed card must
/// not make that page jump.
pub fn focus_quietly(el: &HtmlElement) {
    let opts = FocusOptions::new();
    opts.set_prevent_scroll(true);
    el.focus_with_options(&opts).ok();
}

/// A label's size before it has been measured: 7.2 px a character of 12 px
/// monospace, 16 px of padding, 24 px tall.
fn estimated_label_size(b: &Body) -> (f64, f64) {
    (b.name.chars().count() as f64 * 7.2 + 16.0, 24.0)
}

fn set_text(el: &HtmlElement, last: &mut String, text: String) {
    if *last != text {
        el.set_text_content(Some(&text));
        *last = text;
    }
}

impl Ui {
    pub fn new(doc: &Document, root: HtmlElement) -> Ui {
        root.class_list().add_1("tss").ok();
        root.set_tab_index(0);
        let game = GAMES_MADE.with(|made| {
            made.set(made.get() + 1);
            made.get()
        });
        root.set_inner_html(&TEMPLATE.replace("tss-intro-title", &format!("tss-{game}-intro-title")));
        let canvas: HtmlCanvasElement = find(&root, ".tss-canvas").unchecked_into();
        let layer = find(&root, ".tss-labels");
        let labels = BODIES
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let el: HtmlElement = doc.create_element("button").ok()?.dyn_into().ok()?;
                el.set_class_name(&format!("tss-label tss-label--{}", b.kind.css()));
                el.set_attribute("type", "button").ok();
                el.set_attribute("data-action", &format!("select:{i}")).ok();
                el.set_attribute("aria-label", &format!("{} ({})", b.name, b.kind.label())).ok();
                el.set_text_content(Some(b.name));
                el.set_hidden(true);
                layer.append_child(&el).ok();
                Some(el)
            })
            .collect();
        let journal_list = find(&root, ".tss-journal-list");
        let journal_items = BODIES
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let li = doc.create_element("li").unwrap();
                let button: HtmlElement = doc.create_element("button").unwrap().unchecked_into();
                button.set_attribute("type", "button").ok();
                button.set_attribute("data-action", &format!("fly:{i}")).ok();
                let mark = doc.create_element("span").unwrap();
                mark.set_class_name("tss-check");
                mark.set_attribute("aria-hidden", "true").ok();
                let name = doc.create_element("span").unwrap();
                name.set_text_content(Some(b.name));
                let kind = doc.create_element("span").unwrap();
                kind.set_class_name("tss-kind-small");
                kind.set_text_content(Some(b.kind.label()));
                button.append_child(&mark).ok();
                button.append_child(&name).ok();
                button.append_child(&kind).ok();
                li.append_child(&button).ok();
                journal_list.append_child(&li).ok();
                button
            })
            .collect();
        // A browser that cannot show an element full screen (Safari on an
        // iPhone) gets no button for it.
        let fullscreen = find(&root, "[data-action=fullscreen]");
        fullscreen.set_hidden(!doc.fullscreen_enabled());
        let mut ui = Ui {
            doc: doc.clone(),
            canvas,
            labels_layer: layer,
            labels,
            label_shown: vec![None; BODIES.len()],
            label_size: BODIES.iter().map(estimated_label_size).collect(),
            labels_measured: false,
            pointer_over: false,
            hud: find(&root, ".tss-hud"),
            hud_max: None,
            panel_room: None,
            bar: find(&root, ".tss-bar"),
            date: find(&root, ".tss-date"),
            where_: find(&root, ".tss-where"),
            near: find(&root, ".tss-near"),
            warp: find(&root, ".tss-warp"),
            pause: find(&root, ".tss-pause"),
            reverse: find(&root, "[data-action=reverse]"),
            orbits: find(&root, "[data-action=orbits]"),
            labels_button: find(&root, "[data-action=labels]"),
            journal_button: find(&root, ".tss-journal-button"),
            fullscreen,
            panel: find(&root, ".tss-panel"),
            panel_scroll: find(&root, ".tss-panel-scroll"),
            panel_title: format!("tss-{game}-panel-title"),
            live: None,
            toast: find(&root, ".tss-toast"),
            toast_until: 0.0,
            toast_max: None,
            intro: find(&root, ".tss-intro"),
            help: find(&root, ".tss-help"),
            journal: find(&root, ".tss-journal"),
            journal_count: find(&root, ".tss-journal-count"),
            journal_items,
            returns: None,
            texts: Default::default(),
            changed: true,
            root,
        };
        ui.update_inert(); // the title card is up
        ui.measure_labels();
        ui
    }

    // --- readout --------------------------------------------------------------

    pub fn set_hud(&mut self, date: String, warp: String, where_: String, near: String) {
        let [d, w, wh, n, _] = &mut self.texts;
        set_text(&self.date, d, date);
        set_text(&self.warp, w, warp);
        set_text(&self.where_, wh, where_);
        set_text(&self.near, n, near);
    }

    pub fn set_paused(&self, paused: bool) {
        // The button's name changes, so its pressed state does not: "Resume
        // time, pressed" would say two things at once.
        self.pause.class_list().toggle_with_force("is-paused", paused).ok();
        self.pause.set_attribute("aria-label", if paused { "Resume time" } else { "Pause time" }).ok();
        self.pause.set_attribute("title", if paused { "Resume (Space)" } else { "Pause (Space)" }).ok();
        self.pause.set_inner_html(if paused { "&#9654;" } else { "&#10074;&#10074;" });
    }

    pub fn set_reverse(&self, on: bool) {
        self.reverse.set_attribute("aria-pressed", if on { "true" } else { "false" }).ok();
    }

    /// The full-screen button says which way it will go next.
    pub fn set_fullscreen(&self, on: bool) {
        let text = if on { "Exit full screen" } else { "Full screen" };
        self.fullscreen.set_attribute("aria-label", text).ok();
        self.fullscreen.set_attribute("title", text).ok();
    }

    pub fn set_toggles(&self, orbits: bool, labels: bool) {
        self.orbits.set_attribute("aria-pressed", if orbits { "true" } else { "false" }).ok();
        self.labels_button.set_attribute("aria-pressed", if labels { "true" } else { "false" }).ok();
    }

    /// Whether a click where the pointer is would pick something: the
    /// stylesheet shows a pointing hand for it, and the grab hand otherwise.
    pub fn set_pointer_over(&mut self, on: bool) {
        if on != self.pointer_over {
            self.canvas.class_list().toggle_with_force("is-over", on).ok();
            self.pointer_over = on;
        }
    }

    // --- labels ---------------------------------------------------------------

    /// The open panel's rectangle (left, top, right, bottom) relative to
    /// the game's corner.
    pub fn panel_rect(&self) -> Option<(f64, f64, f64, f64)> {
        if self.panel.hidden() {
            return None;
        }
        let o = self.root.get_bounding_client_rect();
        let r = self.panel.get_bounding_client_rect();
        Some((r.left() - o.left(), r.top() - o.top(), r.right() - o.left(), r.bottom() - o.top()))
    }

    pub fn hud_bottom(&self) -> f64 {
        self.hud.get_bounding_client_rect().bottom() - self.root.get_bounding_client_rect().top()
    }

    /// Keeps the readout short of a panel open beside it. The readout's
    /// longest line, "0.98 AU from the Sun · sunlight here is 8 min 11 s
    /// old", runs some 410 px from the left edge, and the panel starts
    /// 400 px from the right: on a screen between 640 and 810 px wide, a
    /// tablet held upright, the panel lay over the line's last words. The
    /// room the readout has goes to the stylesheet through a custom
    /// property, set through the CSSOM like the notice's position, so that
    /// the line wraps short of the panel; it is lifted again when the panel
    /// closes or lies below the readout, as a phone's bottom sheet does.
    pub fn fit_hud(&mut self) {
        let hud = self.hud.get_bounding_client_rect();
        let beside = (!self.panel.hidden())
            .then(|| self.panel.get_bounding_client_rect())
            .filter(|p| p.top() < hud.bottom() && p.bottom() > hud.top() && p.left() > hud.left());
        // Never so narrow that a date no longer fits on a line.
        let max = beside.map(|p| (p.left() - hud.left() - TOAST_GAP).max(200.0).round() as i32);
        if max == self.hud_max {
            return;
        }
        let style = self.hud.style();
        match max {
            Some(px) => style.set_property("--tss-hud-max", &format!("{px}px")).ok(),
            None => style.remove_property("--tss-hud-max").map(|_| ()).ok(),
        };
        self.hud_max = max;
    }

    /// Keeps the panel clear of the control bar below it. The bar wraps
    /// into two rows on a screen under about 775 px wide and three on a
    /// phone, and the stylesheet's figures for the panel's bottom allowed
    /// for one row on a short screen: on a phone held sideways (667 × 375)
    /// the panel lay 36 px over the bar's top row, covering Next stop and
    /// the time controls. How far up from the bottom edge the bar reaches
    /// is measured instead and handed to the stylesheet through a custom
    /// property, --tss-bar-clear, to which the panel's bottom adds its gap.
    /// How far down from the top edge the readout reaches goes with it, as
    /// --tss-hud-clear: a phone's bottom sheet, which lies over the bar by
    /// design when the phone is upright but stands on it when the phone is
    /// held sideways, is held to the room between the two there, where on
    /// a screen 320 px tall its fixed share of the height ran into the
    /// readout. Nothing is written while the figures are unchanged, nor
    /// before the game is laid out, when the bar has no height and the
    /// stylesheet's own figures stand.
    pub fn fit_panel(&mut self) {
        let (root, bar, hud) =
            (self.root.get_bounding_client_rect(), self.bar.get_bounding_client_rect(), self.hud.get_bounding_client_rect());
        if bar.height() <= 0.0 {
            return;
        }
        let room = ((root.bottom() - bar.top()).round() as i32, (hud.bottom() - root.top()).round() as i32);
        if Some(room) == self.panel_room {
            return;
        }
        let style = self.panel.style();
        style.set_property("--tss-bar-clear", &format!("{}px", room.0)).ok();
        style.set_property("--tss-hud-clear", &format!("{}px", room.1)).ok();
        self.panel_room = Some(room);
    }

    /// Screen areas labels should keep clear of (left, top, right, bottom,
    /// in CSS pixels from the game's corner): the readout, the control bar,
    /// an open panel and the toast.
    pub fn obstacles(&self) -> Vec<(f64, f64, f64, f64)> {
        let origin = self.root.get_bounding_client_rect();
        [&self.hud, &self.bar, &self.panel, &self.toast]
            .into_iter()
            .filter(|e| !e.hidden() && (!e.class_list().contains("tss-toast") || e.class_list().contains("is-on")))
            .map(|e| e.get_bounding_client_rect())
            .filter(|r| r.width() > 0.0 && r.height() > 0.0)
            .map(|r| (r.left() - origin.left(), r.top() - origin.top(), r.right() - origin.left(), r.bottom() - origin.top()))
            .collect()
    }

    /// The size (width, height) of body `i`'s label in CSS pixels.
    pub fn label_size(&self, i: usize) -> (f64, f64) {
        self.label_size[i]
    }

    /// Measures the labels as the browser lays them out. The estimate they
    /// were placed by (`estimated_label_size`) was 2 px short in height and,
    /// for a planet, whose label is set larger, up to 2.4 px in width, so
    /// labels placed edge to edge overlapped by that much; on a touch
    /// screen, where a label is 28 px tall to give a finger something to
    /// land on, by 6 px. The font differs from one machine to the next too.
    /// Nothing has a size until the game is laid out (a container that is
    /// `display: none` when the game starts), so this is tried again each
    /// tick until it succeeds.
    pub fn measure_labels(&mut self) {
        if self.labels_measured {
            return;
        }
        // Every hidden label is shown, all are measured in one layout, and
        // those are hidden again before anything is painted.
        let hidden: Vec<bool> = self.labels.iter().map(|l| l.as_ref().is_none_or(|l| l.hidden())).collect();
        let show = |labels: &[Option<HtmlElement>], on: bool| {
            for (el, &was_hidden) in labels.iter().zip(&hidden) {
                if let (Some(el), true) = (el, was_hidden) {
                    el.set_hidden(!on);
                }
            }
        };
        show(&self.labels, true);
        let sizes: Vec<(f64, f64)> = self
            .labels
            .iter()
            .map(|l| {
                l.as_ref().map_or((0.0, 0.0), |l| {
                    let r = l.get_bounding_client_rect();
                    (r.width(), r.height())
                })
            })
            .collect();
        show(&self.labels, false);
        if sizes.iter().all(|&(w, h)| w > 0.0 && h > 0.0) {
            self.label_size = sizes;
            self.labels_measured = true;
        }
    }

    /// Show the label of body `i` at (x, y) CSS pixels, or hide it.
    pub fn place_label(&mut self, i: usize, at: Option<(f64, f64)>, selected: bool) {
        let Some(el) = &self.labels[i] else { return };
        let at = at.map(|(x, y)| (x.round() as i32, y.round() as i32));
        if self.label_shown[i] == at {
            return;
        }
        match at {
            Some((x, y)) => {
                el.style().set_property("transform", &format!("translate({x}px, {y}px)")).ok();
                if self.label_shown[i].is_none() {
                    el.set_hidden(false);
                }
            }
            None => {
                // Hidden with keyboard focus on it, a label would drop the
                // focus to the page body, where no key reaches the game (not
                // even L to bring the labels back); the game keeps it.
                let focused = self.doc.active_element().is_some_and(|a| a.is_same_node(Some(el.as_ref())));
                el.set_hidden(true);
                if focused {
                    focus_quietly(&self.root);
                }
            }
        }
        el.class_list().toggle_with_force("is-selected", selected).ok();
        self.label_shown[i] = at;
    }

    pub fn mark_selected_label(&self, selected: Option<usize>) {
        for (i, el) in self.labels.iter().enumerate() {
            if let Some(el) = el {
                let on = Some(i) == selected;
                el.class_list().toggle_with_force("is-selected", on).ok();
                if on {
                    el.set_attribute("aria-current", "true").ok();
                } else {
                    el.remove_attribute("aria-current").ok();
                }
            }
        }
    }

    // --- the information panel ------------------------------------------------

    pub fn show_panel(&mut self, i: usize, parent: Option<&Body>, visited: bool) {
        let b = &BODIES[i];
        let doc = &self.doc;
        let el = |tag: &str, class: &str, text: Option<&str>| -> HtmlElement {
            let e: HtmlElement = doc.create_element(tag).unwrap().unchecked_into();
            if !class.is_empty() {
                e.set_class_name(class);
            }
            if let Some(t) = text {
                e.set_text_content(Some(t));
            }
            e
        };
        let add = |to: &Element, child: &Element| {
            to.append_child(child).ok();
        };
        // The panel is rebuilt, so focus on one of its buttons (Fly here,
        // Next) would fall to the page body; it goes back to the game.
        let refocus = self.doc.active_element().is_some_and(|a| self.panel.contains(Some(a.as_ref())));
        let scroll = &self.panel_scroll;
        scroll.set_text_content(None);

        let head = el("header", "tss-panel-head", None);
        let kind_line = match (b.kind, parent) {
            (Kind::Moon, Some(p)) => format!("Moon of {}", p.name.trim_start_matches("The ")),
            (Kind::Star, _) => "Our star".to_string(),
            _ => b.kind.label().to_string(),
        };
        let kind_line = if visited { format!("{kind_line}{IN_JOURNAL}") } else { kind_line };
        add(&head, &el("p", "tss-kind", Some(&kind_line)));
        let h = el("h2", "", Some(b.name));
        h.set_id(&self.panel_title);
        add(&head, &h);
        let close = el("button", "tss-close", Some("×"));
        close.set_attribute("type", "button").ok();
        close.set_attribute("data-action", "close").ok();
        close.set_attribute("aria-label", "Close panel").ok();
        close.set_attribute("aria-keyshortcuts", "Escape").ok();
        add(&head, &close);
        add(scroll, &head);
        add(scroll, &el("p", "tss-tagline", Some(b.tagline)));

        let actions = el("div", "tss-actions", None);
        for (label, action, class, keys) in [
            ("Fly here", format!("fly:{i}"), "tss-primary", FLY_KEYS),
            ("‹ Previous", "prev".to_string(), "", "[ P"),
            ("Next ›", "next".to_string(), "", "] N"),
        ] {
            let button = el("button", class, Some(label));
            button.set_attribute("type", "button").ok();
            button.set_attribute("data-action", &action).ok();
            button.set_attribute("aria-keyshortcuts", keys).ok();
            add(&actions, &button);
        }
        add(scroll, &actions);

        let live = el("p", "tss-live", None);
        add(scroll, &live);
        self.live = Some(live);
        self.texts[4].clear();

        let stats = el("dl", "tss-stats", None);
        for (k, v) in b.stats {
            let row = el("div", "", None);
            add(&row, &el("dt", "", Some(k)));
            add(&row, &el("dd", "", Some(v)));
            add(&stats, &row);
        }
        add(scroll, &stats);

        add(scroll, &el("h3", "", Some("Verified facts")));
        let facts = el("ul", "tss-facts", None);
        for f in b.facts {
            let li = el("li", "", None);
            add(&li, &el("p", "", Some(f.text)));
            add(&li, &el("p", "tss-source", Some(&format!("Source: {}", f.source))));
            add(&facts, &li);
        }
        add(scroll, &facts);

        add(scroll, &el("h3", "", Some("Hypotheses and open questions")));
        let ideas = el("ul", "tss-ideas", None);
        for idea in b.ideas {
            let li = el("li", "", None);
            add(&li, &el("span", &format!("tss-badge tss-badge--{}", idea.status.css()), Some(idea.status.label())));
            add(&li, &el("p", "", Some(idea.text)));
            if let Some(source) = idea.source {
                add(&li, &el("p", "tss-source", Some(&format!("Source: {source}"))));
            }
            add(&ideas, &li);
        }
        add(scroll, &ideas);

        add(scroll, &el("h3", "", Some(if b.kind == Kind::Spacecraft { "Notes" } else { "Exploration" })));
        let missions = el("ul", "tss-missions", None);
        for m in b.missions {
            add(&missions, &el("li", "", Some(m)));
        }
        add(scroll, &missions);

        self.panel.set_hidden(false);
        self.panel.set_attribute("aria-labelledby", &self.panel_title).ok();
        self.panel_scroll.set_scroll_top(0);
        self.mark_selected_label(Some(i));
        self.changed = true;
        if refocus {
            focus_quietly(&self.root);
        }
    }

    pub fn set_live(&mut self, text: String) {
        if let Some(live) = &self.live {
            live.set_hidden(text.is_empty());
            set_text(live, &mut self.texts[4], text);
        }
    }

    /// The panel's object has just been charted: its kind line says so at
    /// once, as it would had the panel been opened afterwards. Arriving
    /// charts the object, but its panel was built when the trip began, and
    /// said nothing of the journal until the object was selected again.
    pub fn mark_charted(&self) {
        let Ok(Some(kind)) = self.panel_scroll.query_selector(".tss-kind") else { return };
        let text = kind.text_content().unwrap_or_default();
        if !self.panel.hidden() && !text.ends_with(IN_JOURNAL) {
            kind.set_text_content(Some(&format!("{text}{IN_JOURNAL}")));
        }
    }

    /// Hides the panel. Closed with the keyboard focus on one of its
    /// buttons (its ×, or Fly here), the panel would drop the focus to the
    /// page body, where no key reaches the game, so the game takes it, as
    /// it does when the focus was outside the game to begin with (a
    /// browser that does not focus a clicked button); closed by Esc from a
    /// label or a control, the focus stays where it was, as it does when a
    /// card closes (`hide_overlay`). It went to the game either way, and a
    /// keyboard user lost their place in the controls with every panel
    /// they closed.
    pub fn hide_panel(&mut self) {
        let active = self.doc.active_element();
        let keep = active.is_some_and(|a| self.root.contains(Some(a.as_ref())) && !self.panel.contains(Some(a.as_ref())));
        self.panel.set_hidden(true);
        self.live = None;
        self.mark_selected_label(None);
        self.changed = true;
        if !keep {
            focus_quietly(&self.root);
        }
    }

    pub fn panel_open(&self) -> bool {
        !self.panel.hidden()
    }

    // --- toasts and overlays ----------------------------------------------------

    pub fn toast(&mut self, text: &str, now: f64) {
        self.toast.set_text_content(Some(text));
        self.toast.class_list().add_1("is-on").ok();
        self.toast_until = now + 3800.0;
        self.place_toast();
        self.changed = true;
    }

    /// Puts the notice where it covers nothing. It sits at the top, centred;
    /// if that would run across the readout it moves to the right of the
    /// readout or, when there is no room there, below it; and in either row
    /// it keeps left of a panel open beside it, held to the room there so
    /// that it wraps rather than run under the panel, as the readout is held
    /// (`fit_hud`). Fixed at the top centre, the first notice of free flight
    /// ran 10 px into the readout on a screen 1,280 px wide, and at 1,024 px
    /// an arrival notice lay across the readout and the open panel both; on
    /// a phone, where the stylesheet put it at the bottom instead, it lay
    /// across the three rows the control bar wraps into, or across the
    /// panel's text; and on a phone held sideways, where the panel leaves
    /// 254 px beside it, a 322 px arrival notice ran 60 px under the panel's
    /// tagline. The position and the room go to the stylesheet through
    /// custom properties, set through the CSSOM like the labels' transforms.
    pub fn place_toast(&mut self) {
        if !self.toast.class_list().contains("is-on") {
            return;
        }
        let origin = self.root.get_bounding_client_rect();
        let rel = |el: &HtmlElement| {
            let r = el.get_bounding_client_rect();
            (r.left() - origin.left(), r.top() - origin.top(), r.right() - origin.left(), r.bottom() - origin.top())
        };
        let (w, hud) = (origin.width(), rel(&self.hud));
        let panel = (!self.panel.hidden()).then(|| rel(&self.panel));
        // Measured at its natural width, free of the room it was last held to.
        let style = self.toast.style();
        if self.toast_max.take().is_some() {
            style.remove_property("--tss-toast-max").ok();
        }
        let size = |el: &HtmlElement| {
            let r = el.get_bounding_client_rect();
            (r.width(), r.height())
        };
        let (mut tw, mut th) = size(&self.toast);
        // The columns a notice `th` tall at `top` may use: up to a panel on the same rows.
        let span = |top: f64, th: f64| match panel {
            Some(p) if p.1 < top + th && p.3 > top => (TOAST_GAP, p.0 - TOAST_GAP),
            _ => (TOAST_GAP, w - TOAST_GAP),
        };
        let mut top = TOAST_TOP;
        let (mut lo, mut hi) = span(top, th);
        if hud.1 < top + th && hud.3 > top {
            lo = lo.max(hud.2 + TOAST_GAP); // the readout is on these rows
        }
        if hi - lo < tw {
            top = hud.3 + TOAST_GAP;
            (lo, hi) = span(top, th);
            // Wider than the room beside a panel, the notice is held to the
            // room and wraps onto more lines, which may bring more of the
            // panel's rows into play; a room under TOAST_MIN is not asked for,
            // and a notice that still does not fit runs under the panel.
            if hi - lo < tw {
                let max = (hi - lo).max(TOAST_MIN).round() as i32;
                style.set_property("--tss-toast-max", &format!("{max}px")).ok();
                self.toast_max = Some(max);
                (tw, th) = size(&self.toast);
                (lo, hi) = span(top, th);
            }
        }
        // Centred, or as near the centre as the room allows.
        let half = tw / 2.0;
        let cx = (w / 2.0).clamp(lo + half, (hi - half).max(lo + half));
        style.set_property("--tss-toast-left", &format!("{cx:.1}px")).ok();
        style.set_property("--tss-toast-top", &format!("{top:.1}px")).ok();
    }

    /// Whether the notice is up and says `text` already.
    pub fn toast_says(&self, text: &str) -> bool {
        self.toast_until > 0.0 && self.toast.text_content().as_deref() == Some(text)
    }

    pub fn tick(&mut self, now: f64) {
        if self.toast_until > 0.0 && now > self.toast_until {
            self.toast.class_list().remove_1("is-on").ok();
            self.toast_until = 0.0;
            self.changed = true;
        }
    }

    /// Whether the panel or the notice has appeared, gone or changed since
    /// this was last asked: the labels are placed around them from what
    /// `obstacles` measured, which is remeasured at once when this is true.
    pub fn take_change(&mut self) -> bool {
        std::mem::replace(&mut self.changed, false)
    }

    pub fn hide_intro(&self) {
        if self.intro.hidden() {
            return;
        }
        let inside = self.doc.active_element().is_some_and(|a| self.intro.contains(Some(a.as_ref())));
        self.intro.set_hidden(true);
        self.update_inert();
        if inside {
            focus_quietly(&self.root);
        }
    }

    pub fn intro_open(&self) -> bool {
        !self.intro.hidden()
    }

    /// While a card is up it is the only thing to use: the labels, the
    /// controls and the panel behind it are inert (not focusable, clickable
    /// or read out), so Tab goes straight into the card.
    fn update_inert(&self) {
        let modal = self.intro_open() || self.help_open() || self.journal_open();
        for el in [&self.labels_layer, &self.bar, &self.panel] {
            el.set_inert(modal);
        }
    }

    /// Shows the help or journal card and moves keyboard focus onto it,
    /// noting where focus came from so that closing the card can put it back.
    fn show_overlay(&mut self, overlay: &HtmlElement) {
        if self.returns.is_none() {
            let from = self.doc.active_element().and_then(|a| a.dyn_into::<HtmlElement>().ok());
            let in_game = from.filter(|a| self.root.contains(Some(a)) && !self.help.contains(Some(a)) && !self.journal.contains(Some(a)));
            self.returns = Some(in_game.unwrap_or_else(|| self.root.clone()));
        }
        overlay.set_hidden(false);
        self.update_inert();
        if let Ok(Some(card)) = overlay.query_selector(".tss-card") {
            focus_quietly(card.unchecked_ref());
        }
    }

    /// Hides a card, and if focus was inside it gives focus back to where
    /// it came from: left on a hidden element it would fall to the page
    /// body, and no shortcut would work until the next click.
    fn hide_overlay(&mut self, overlay: &HtmlElement) {
        if overlay.hidden() {
            return;
        }
        let inside = self.doc.active_element().is_some_and(|a| overlay.contains(Some(a.as_ref())));
        overlay.set_hidden(true);
        self.update_inert();
        let back = self.returns.take();
        if inside {
            let usable = |b: &HtmlElement| b.is_connected() && b.closest("[hidden]").ok().flatten().is_none();
            focus_quietly(&back.filter(usable).unwrap_or_else(|| self.root.clone()));
        }
    }

    pub fn show_help(&mut self, on: bool) {
        if on {
            self.hide_overlay(&self.journal.clone());
            self.show_overlay(&self.help.clone());
        } else {
            self.hide_overlay(&self.help.clone());
        }
    }

    pub fn help_open(&self) -> bool {
        !self.help.hidden()
    }

    pub fn show_journal(&mut self, on: bool, visited: &[bool]) {
        if on {
            self.hide_overlay(&self.help.clone());
            self.update_journal(visited);
            self.show_overlay(&self.journal.clone());
        } else {
            self.hide_overlay(&self.journal.clone());
        }
    }

    pub fn journal_open(&self) -> bool {
        !self.journal.hidden()
    }

    pub fn update_journal(&self, visited: &[bool]) {
        let n = visited.iter().filter(|&&v| v).count();
        self.journal_button.set_text_content(Some(&format!("Journal {n}/{}", visited.len())));
        self.journal_count.set_text_content(Some(&format!(
            "{n} of {} charted. Fly close to an object, or arrive at a region, to add it.",
            visited.len()
        )));
        for ((item, &v), b) in self.journal_items.iter().zip(visited).zip(BODIES.iter()) {
            item.class_list().toggle_with_force("is-visited", v).ok();
            // The tick is only drawn; the name says whether it is there.
            let state = if v { "charted" } else { "not yet charted" };
            item.set_attribute("aria-label", &format!("{} ({}), {state}", b.name, b.kind.label())).ok();
            if let Ok(Some(mark)) = item.query_selector(".tss-check") {
                mark.set_text_content(Some(if v { "✓" } else { "○" }));
            }
        }
    }

    pub fn close_overlays(&mut self) {
        self.hide_overlay(&self.help.clone());
        self.hide_overlay(&self.journal.clone());
    }
}
