//! The browser side: `start` builds the game inside a container element and
//! runs it with requestAnimationFrame; `stop` takes it down again.

mod app;
mod gl;
mod render;
mod ui;

use app::{Action, App, Input, Queue};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use ui::focus_quietly;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{
    AddEventListenerOptions, Element, Event, EventTarget, FocusEvent, HtmlElement, KeyboardEvent, Node, PointerEvent,
    WebGl2RenderingContext, WheelEvent,
};

/// An event listener the game added, kept so that it can be removed again.
struct Listener {
    target: EventTarget,
    kind: &'static str,
    closure: Closure<dyn FnMut(Event)>,
}

fn listen<E: JsCast + 'static>(
    into: &mut Vec<Listener>,
    target: &EventTarget,
    kind: &'static str,
    passive: bool,
    f: impl FnMut(E) + 'static,
) {
    let mut f = f;
    let closure = Closure::<dyn FnMut(Event)>::new(move |e: Event| f(e.unchecked_into()));
    let opts = AddEventListenerOptions::new();
    opts.set_passive(passive);
    target.add_event_listener_with_callback_and_add_event_listener_options(kind, closure.as_ref().unchecked_ref(), &opts).ok();
    into.push(Listener { target: target.clone(), kind, closure });
}

/// The `data-action` of the clicked element or its nearest ancestor.
fn action_of(e: &Event) -> Option<String> {
    let target: Element = e.target()?.dyn_into().ok()?;
    target.closest("[data-action]").ok()??.get_attribute("data-action")
}

/// The requestAnimationFrame callback, which schedules itself each frame.
type FrameCallback = Closure<dyn FnMut(f64)>;

/// A running game: everything that has to be undone to stop it. Dropping it
/// removes the listeners, cancels the next frame, frees the frame callback
/// (and with it the whole game state) and hands the WebGL context back to
/// the browser at once, rather than when the canvas is collected: browsers
/// allow only a dozen or so live contexts before evicting the oldest.
struct Game {
    root: HtmlElement,
    gl: WebGl2RenderingContext,
    listeners: Vec<Listener>,
    tick: Rc<RefCell<Option<FrameCallback>>>,
    /// The frame requested and not yet run, if any.
    raf: Rc<Cell<Option<i32>>>,
}

impl Drop for Game {
    fn drop(&mut self) {
        // The canvas listeners go first, so that losing the context on
        // purpose does not raise this game's "graphics interrupted" notice.
        for l in self.listeners.drain(..) {
            l.target.remove_event_listener_with_callback(l.kind, l.closure.as_ref().unchecked_ref()).ok();
        }
        if let (Some(id), Some(win)) = (self.raf.take(), web_sys::window()) {
            win.cancel_animation_frame(id).ok();
        }
        self.tick.borrow_mut().take();
        if let Ok(Some(ext)) = self.gl.get_extension("WEBGL_lose_context") {
            ext.unchecked_into::<web_sys::WebglLoseContext>().lose_context();
        }
    }
}

thread_local! {
    /// The games running on this page, one per container.
    static GAMES: RefCell<Vec<Game>> = const { RefCell::new(Vec::new()) };
}

/// Drops the games `which` picks, outside the registry's borrow (dropping
/// one makes DOM calls, and a listener could in principle call back in).
fn retire(which: impl Fn(&Game) -> bool) {
    let gone: Vec<Game> = GAMES.with(|games| {
        let mut games = games.borrow_mut();
        let (gone, kept) = games.drain(..).partition(|g| which(g));
        *games = kept;
        gone
    });
    drop(gone);
}

/// Stops the game running in `container`, if there is one, and releases
/// everything it held. A game also stops itself once its container has left
/// the document, and `start` first stops whatever was running in its container.
#[wasm_bindgen]
pub fn stop(container: HtmlElement) {
    retire(|game| game.root.is_same_node(Some(container.as_ref())));
}

/// Replaces the game in `container` with a message saying why it cannot run.
fn unsupported(container: &HtmlElement, text: &str) {
    container.set_text_content(Some(text));
    container.class_list().add_1("tss-unsupported").ok();
}

/// Keys (`KeyboardEvent.key`) the game uses whose default, scrolling the
/// page or opening the browser's quick find, is suppressed.
const GAME_KEYS: [&str; 8] = [" ", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Home", "/", "?"];
/// Keys (`KeyboardEvent.key`) that scroll a card (the help, the journal,
/// the title card) while the keyboard focus is in it: the browser's own
/// there, left to it.
const CARD_KEYS: [&str; 9] = [" ", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Home", "End", "PageUp", "PageDown"];

/// Starts the game inside `container`. `options` may set `assets` (the
/// folder holding the texture maps, default `textures/`) and `textures` (a
/// map from texture name to URL, used by the single-file build).
///
/// Calling it again on the same container replaces the game running there;
/// see `stop`.
#[wasm_bindgen]
pub fn start(container: HtmlElement, options: JsValue) -> Result<(), JsValue> {
    console_error_panic_hook::set_once();
    let window = web_sys::window().ok_or("no window")?;
    let doc = window.document().ok_or("no document")?;
    // A game already in this container, or one whose container has gone
    // from the page, is taken down first.
    retire(|game| game.root.is_same_node(Some(container.as_ref())) || !game.root.is_connected());

    let ui = ui::Ui::new(&doc, container.clone());
    let ctx_opts = js_sys::Object::new();
    // The canvas is opaque: every frame starts from black, and an opaque
    // canvas is composited without blending and does not let the host page
    // show through the translucent orbit lines and rings.
    js_sys::Reflect::set(&ctx_opts, &"alpha".into(), &false.into())?;
    js_sys::Reflect::set(&ctx_opts, &"antialias".into(), &true.into())?;
    js_sys::Reflect::set(&ctx_opts, &"powerPreference".into(), &"high-performance".into())?;
    let gl: WebGl2RenderingContext = match ui.canvas.get_context_with_context_options("webgl2", &ctx_opts) {
        Ok(Some(ctx)) => ctx.dyn_into()?,
        _ => {
            unsupported(
                &container,
                "This game needs WebGL2, which this browser or device does not provide. Try a recent version of Firefox, Chrome, Edge or Safari.",
            );
            return Err("WebGL2 is not available".into());
        }
    };
    // A shader the graphics driver rejects, or a context lost as it is made,
    // leaves nothing to draw with: the title card's buttons would do
    // nothing, so the game says it cannot run and gives the context back.
    let renderer = match render::Renderer::new(gl.clone()) {
        Ok(renderer) => renderer,
        Err(e) => {
            if !gl.is_context_lost() {
                if let Ok(Some(ext)) = gl.get_extension("WEBGL_lose_context") {
                    ext.unchecked_into::<web_sys::WebglLoseContext>().lose_context();
                }
            }
            unsupported(
                &container,
                "The game could not set up its graphics in this browser. Reloading the page may help, or try another browser.",
            );
            return Err(JsValue::from_str(&e));
        }
    };

    let queue: Queue = Rc::new(RefCell::new(Default::default()));
    let canvas = ui.canvas.clone();
    let root = ui.root.clone();
    let mut listeners = Vec::new();

    // Buttons anywhere in the game carry a data-action.
    let q = queue.clone();
    listen(&mut listeners, &root, "click", true, move |e: Event| {
        if let Some(a) = action_of(&e).and_then(|s| Action::parse(&s)) {
            q.borrow_mut().push_back(Input::Action(a));
        }
    });
    // Double-clicking a label flies there.
    let q = queue.clone();
    listen(&mut listeners, &root, "dblclick", true, move |e: Event| {
        if let Some(Action::Select(i)) = action_of(&e).and_then(|s| Action::parse(&s)) {
            q.borrow_mut().push_back(Input::Action(Action::Fly(i)));
        }
    });

    let q = queue.clone();
    let focus_root = root.clone();
    listen(&mut listeners, &canvas, "pointerdown", true, move |e: PointerEvent| {
        // Only the main button (a finger or a pen counts as one) starts a
        // drag or a pick; a right or middle click is left alone.
        if e.button() != 0 {
            return;
        }
        if let Some(t) = e.target().and_then(|t| t.dyn_into::<Element>().ok()) {
            t.set_pointer_capture(e.pointer_id()).ok();
        }
        focus_quietly(&focus_root);
        q.borrow_mut().push_back(Input::Down { id: e.pointer_id(), x: e.offset_x() as f64, y: e.offset_y() as f64 });
    });
    let q = queue.clone();
    listen(&mut listeners, &canvas, "pointermove", true, move |e: PointerEvent| {
        q.borrow_mut().push_back(Input::Move { id: e.pointer_id(), x: e.offset_x() as f64, y: e.offset_y() as f64 });
    });
    let q = queue.clone();
    listen(&mut listeners, &canvas, "pointerup", true, move |e: PointerEvent| {
        let touch = e.pointer_type() == "touch";
        q.borrow_mut().push_back(Input::Up { id: e.pointer_id(), x: e.offset_x() as f64, y: e.offset_y() as f64, touch });
    });
    // A pointer that leaves the scene, for a label, the panel or the page
    // around the game, has nothing under it to pick.
    let q = queue.clone();
    listen(&mut listeners, &canvas, "pointerleave", true, move |_: PointerEvent| q.borrow_mut().push_back(Input::Leave));
    // A pointer the browser takes over, or whose capture is lost, is let go
    // without picking anything: otherwise it would stay "held", and the
    // camera would follow bare mouse movement until the next click.
    for kind in ["pointercancel", "lostpointercapture"] {
        let q = queue.clone();
        listen(&mut listeners, &canvas, kind, true, move |e: PointerEvent| {
            q.borrow_mut().push_back(Input::Cancel { id: e.pointer_id() });
        });
    }
    // No context menu over the scene: a right-click does nothing.
    listen(&mut listeners, &canvas, "contextmenu", false, |e: Event| e.prevent_default());
    let q = queue.clone();
    listen(&mut listeners, &canvas, "dblclick", true, move |e: web_sys::MouseEvent| {
        q.borrow_mut().push_back(Input::DoubleClick { x: e.offset_x() as f64, y: e.offset_y() as f64 });
    });
    // The wheel zooms anywhere over the game (a label, the readout) and
    // never scrolls the page the game is embedded in; only the panel and the
    // cards, which scroll themselves, are left to the browser.
    let q = queue.clone();
    listen(&mut listeners, &root, "wheel", false, move |e: WheelEvent| {
        let target = e.target().and_then(|t| t.dyn_into::<Element>().ok());
        let over = |sel: &str| target.as_ref().is_some_and(|t| t.closest(sel).ok().flatten().is_some());
        if over(".tss-panel, .tss-card") {
            return;
        }
        e.prevent_default();
        if over(".tss-bar, .tss-overlay") {
            return;
        }
        let scale = match e.delta_mode() {
            1 => 16.0,
            2 => 400.0,
            _ => 1.0,
        };
        q.borrow_mut().push_back(Input::Wheel { dy: e.delta_y() * scale });
    });
    for (kind, down) in [("keydown", true), ("keyup", false)] {
        let q = queue.clone();
        listen(&mut listeners, &root, kind, false, move |e: KeyboardEvent| {
            // `key` is what the key means on the user's layout, for the
            // shortcuts; `code` is its position, for the flight keys.
            let (key, code) = (e.key(), e.code());
            // Shortcuts with Ctrl, Alt or Meta are the browser's (Ctrl with
            // Alt together is AltGr, which types [ and ] on many European
            // layouts), and buttons respond to Enter and Space themselves.
            let alt_gr = e.ctrl_key() && e.alt_key();
            let target = e.target().and_then(|t| t.dyn_into::<Element>().ok());
            let on_button = target.as_ref().is_some_and(|t| t.tag_name() == "BUTTON" || t.tag_name() == "A");
            // With the focus in a card (the help, taller than most screens;
            // the journal; the title card) the keys that scroll it are the
            // card's. Taken for the game, the arrows turned the view behind
            // the card and left the card where it was, Space stopped the
            // clock and Home flew to the overview. The flight keys, and
            // the zoom keys, rest there too: W flew on behind the card,
            // through the asteroid belt and into the journal, unseen. A
            // key let go is still noted, in case it was held when the card
            // opened; the shortcuts (Esc, J, H and the rest) work as they
            // did.
            let in_card = target.as_ref().is_some_and(|t| t.closest(".tss-card").ok().flatten().is_some());
            let zooms = app::ZOOM_KEYS.iter().any(|(k, _)| *k == key);
            let rests = CARD_KEYS.contains(&key.as_str()) || zooms || app::FLIGHT_KEYS.contains(&code.as_str());
            if down && in_card && rests {
                return;
            }
            // Enter on an object's label flies there, as the help card says;
            // the label's own click would only select it again.
            if down && key == "Enter" {
                let label = target.as_ref().filter(|t| t.class_list().contains("tss-label"));
                if let Some(Action::Select(i)) = label.and_then(|t| t.get_attribute("data-action")).and_then(|a| Action::parse(&a)) {
                    e.prevent_default();
                    q.borrow_mut().push_back(Input::Action(Action::Fly(i)));
                    return;
                }
            }
            if ((e.ctrl_key() || e.alt_key()) && !alt_gr) || e.meta_key() || (on_button && (key == "Enter" || key == " ")) {
                // Still note the release: a key let go while Ctrl is held
                // would otherwise stay held and keep the camera flying.
                if !down {
                    q.borrow_mut().push_back(Input::Key { key, code, down });
                }
                return;
            }
            if GAME_KEYS.contains(&key.as_str()) {
                e.prevent_default();
            }
            q.borrow_mut().push_back(Input::Key { key, code, down });
        });
    }
    // A key held while focus leaves the game is never seen released: the
    // keyup goes wherever focus went. So every way out clears the held keys.
    let q = queue.clone();
    listen(&mut listeners, &window, "blur", true, move |_: Event| q.borrow_mut().push_back(Input::Blur));
    let q = queue.clone();
    let game = root.clone();
    listen(&mut listeners, &root, "focusout", true, move |e: FocusEvent| {
        let within = e.related_target().and_then(|t| t.dyn_into::<Node>().ok()).is_some_and(|t| game.contains(Some(&t)));
        if !within {
            q.borrow_mut().push_back(Input::Blur);
        }
    });
    let q = queue.clone();
    let document = doc.clone();
    listen(&mut listeners, &doc, "visibilitychange", true, move |_: Event| {
        if document.hidden() {
            q.borrow_mut().push_back(Input::Blur);
        }
    });
    // The full-screen button says which way it will go next, however the
    // page entered or left full screen.
    let q = queue.clone();
    let (document, game) = (doc.clone(), root.clone());
    listen(&mut listeners, &doc, "fullscreenchange", true, move |_: Event| {
        let on = document.fullscreen_element().is_some_and(|e| e.is_same_node(Some(game.as_ref())));
        q.borrow_mut().push_back(Input::Fullscreen(on));
    });

    let storage = window.local_storage().ok().flatten();
    let reduced_motion = window.match_media("(prefers-reduced-motion: reduce)").ok().flatten().is_some_and(|m| m.matches());

    let app = App::new(renderer, ui, queue, js_sys::Date::now(), reduced_motion, storage);

    let base = js_sys::Reflect::get(&options, &"assets".into()).ok().and_then(|v| v.as_string()).unwrap_or_else(|| "textures/".to_string());
    let overrides = js_sys::Reflect::get(&options, &"textures".into()).ok().filter(|v| v.is_object());
    // Kept, because the textures are fetched again after a lost context.
    let url_for: Rc<dyn Fn(&str) -> String> = Rc::new(move |name| {
        overrides
            .as_ref()
            .and_then(|o| js_sys::Reflect::get(o, &name.into()).ok())
            .and_then(|v| v.as_string())
            .unwrap_or_else(|| format!("{base}{name}.webp"))
    });
    app.load_textures(|name| url_for(name));

    let app = Rc::new(RefCell::new(app));
    let tick: Rc<RefCell<Option<FrameCallback>>> = Rc::new(RefCell::new(None));
    let raf: Rc<Cell<Option<i32>>> = Rc::new(Cell::new(None));
    // A lost WebGL context (a GPU reset, a phone evicting a background tab)
    // stops the frame loop; every GL call would be ignored. Once the browser
    // gives the context back the scene is rebuilt and the loop resumes.
    let lost = Rc::new(Cell::new(false));
    let stopped = Rc::new(Cell::new(false));
    {
        let (lost, app) = (lost.clone(), app.clone());
        listen(&mut listeners, &canvas, "webglcontextlost", false, move |e: Event| {
            e.prevent_default(); // or the browser would never restore it
            lost.set(true);
            if let Ok(mut app) = app.try_borrow_mut() {
                app.context_lost();
            }
        });
    }
    {
        let (lost, stopped, app, tick, raf, win, gl, url_for) =
            (lost.clone(), stopped.clone(), app.clone(), tick.clone(), raf.clone(), window.clone(), gl.clone(), url_for.clone());
        listen(&mut listeners, &canvas, "webglcontextrestored", true, move |_: Event| {
            let Ok(mut app) = app.try_borrow_mut() else { return };
            let now = win.performance().map_or(0.0, |p| p.now());
            match render::Renderer::new(gl.clone()) {
                Ok(renderer) => {
                    app.context_restored(renderer, now);
                    app.load_textures(|name| url_for(name));
                    lost.set(false);
                }
                Err(_) => app.ui.toast("Graphics could not be restored. Reload the page to carry on.", now),
            }
            drop(app);
            if !lost.get() && stopped.replace(false) {
                if let Some(cb) = tick.borrow().as_ref() {
                    raf.set(win.request_animation_frame(cb.as_ref().unchecked_ref()).ok());
                }
            }
        });
    }
    // The callback holds only a weak reference to its own cell: the `Game`
    // owns the strong one, so dropping the game ends the loop.
    let next = Rc::downgrade(&tick);
    let (win, raf_slot, frame_root) = (window.clone(), raf.clone(), root.clone());
    *tick.borrow_mut() = Some(Closure::new(move |t: f64| {
        raf_slot.set(None);
        if lost.get() {
            stopped.set(true);
            return;
        }
        if !frame_root.is_connected() {
            // The container has left the page: the game stops, once this
            // callback has returned (it cannot free itself from inside). It
            // is picked out by its own identity, not its container, in case
            // the page has put the element back and started a new game in
            // it by then.
            let me = next.clone();
            let later = Closure::once_into_js(move || retire(|game| me.ptr_eq(&Rc::downgrade(&game.tick))));
            win.set_timeout_with_callback_and_timeout_and_arguments_0(later.unchecked_ref(), 0).ok();
            return;
        }
        let w = frame_root.client_width().max(1) as f64;
        let h = frame_root.client_height().max(1) as f64;
        let dpr = win.device_pixel_ratio().clamp(1.0, 2.0);
        let (pw, ph) = ((w * dpr).round() as u32, (h * dpr).round() as u32);
        if canvas.width() != pw || canvas.height() != ph {
            canvas.set_width(pw);
            canvas.set_height(ph);
        }
        app.borrow_mut().frame(t, w, h, dpr);
        if let Some(tick) = next.upgrade() {
            if let Some(cb) = tick.borrow().as_ref() {
                raf_slot.set(win.request_animation_frame(cb.as_ref().unchecked_ref()).ok());
            }
        }
    }));
    if let Some(cb) = tick.borrow().as_ref() {
        raf.set(Some(window.request_animation_frame(cb.as_ref().unchecked_ref())?));
    }
    GAMES.with(|games| games.borrow_mut().push(Game { root, gl, listeners, tick, raf }));
    Ok(())
}
