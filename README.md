# Through the Solar System

An annotated, first-person flight through the Solar System, from the Sun out to the Oort cloud.
You are a point of view, free to go anywhere; every object on the way is annotated with
**verified facts**, each with its source, and **hypotheses**, each labelled with how settled it is
(leading hypothesis, supported by evidence, debated, open question, disputed, speculative).

Written in Rust, compiled to WebAssembly, drawn with WebGL2.

- **Play it:** [blankrelax.github.io/through-the-solar-system](https://blankrelax.github.io/through-the-solar-system/),
  or on [hassaanmirza.co.uk/solar-system](https://hassaanmirza.co.uk/solar-system)
- **Offline:** download `through-the-solar-system.html` from the
  [latest release](https://github.com/BlankRelax/through-the-solar-system/releases/latest) and open
  it in any modern browser. It is one self-contained file (about 3.7 MB) with the game, its
  textures and styles inside, and needs no server or internet connection.

## What is in it

- **47 objects**: the Sun; the eight planets; the Moon, Phobos, Deimos, the four Galilean moons,
  Mimas, Enceladus, Titan, Iapetus, Miranda, Triton and Charon; Ceres, Vesta, Pluto, Haumea, Makemake, Eris,
  Gonggong, Orcus, Arrokoth, Quaoar and Sedna; Halley's Comet and the interstellar comet 3I/ATLAS;
  Parker Solar Probe, the James Webb Space Telescope at the Sun–Earth L2 point, the Tesla Roadster,
  Voyager 1, Voyager 2 and New Horizons; the asteroid belt, the Kuiper belt, the heliosphere and the
  Oort cloud; and the hypothetical Planet Nine.
- **Real positions.** Planets are placed for the current date (or any date from 1800 to 2050, by
  running time forwards or backwards with the time controls; at either end of that range the clock
  stops and says so) from NASA/JPL's approximate planetary elements, and the asteroids and
  trans-Neptunian objects from orbital elements fitted to JPL Horizons over the same years. Earth
  and the Moon turn to show the right face to the Sun; the Moon's position, and so its phase, is
  right to about a third of a degree, and its distance from Earth to within about 1,000 km.
  Planets' axes and spins follow the IAU rotation models.
- **Live readouts**: each object's current distance from the Sun and from Earth, and how long light
  or radio signals take to cross it (Voyager 1 is now a light-day away).
- **Swarms**: some 57,000 asteroids, Trojans, Kuiper belt objects and Oort cloud comets, each moving
  on its own orbit, with the Kirkwood gaps cleared by Jupiter.
- **Rendering**: real texture maps for the Sun, planets and Moon; procedural surfaces for the
  other moons and dwarf planets (Io's volcanoes, Europa's cracks, Enceladus's tiger stripes,
  Iapetus's dark face and ridge, Pluto's heart, Charon's red pole and more); Earth's night lights, clouds and ocean glint; ring
  shadows on Saturn and Saturn's shadow on its rings; eclipses cast by moons, and the copper glow
  of the Moon in Earth's shadow; atmospheres seen edge-on; the tails of Halley and 3I/ATLAS when they near the Sun; the Milky Way in its true place
  on the sky, and 1,770 of its stars, Sirius and Canopus among them, as points where they really are.
- **A journal**: fly close to an object (or arrive at a region) to chart it; progress is kept in
  the browser.

## The scale

Space is almost entirely empty. If the Sun were a beach ball 70 cm wide, Earth would be a
peppercorn 75 m away and Neptune 2.3 km away. So that everything fits, the game draws each object
in its **true direction** from the Sun but at a **squeezed distance** (60 × √(distance in AU)
display units), and draws sizes enlarged (radius ∝ R^0.55). The numbers in the panels are always
the real ones.

## Controls

| Input | Action |
| --- | --- |
| Drag | Look around, or circle the object you are visiting |
| Scroll / pinch, + / − | Zoom, or change speed in free flight |
| W A S D, R / F | Fly forward, back, left, right, up, down |
| Q / E | Roll |
| Arrow keys | Turn (or circle the object you are visiting) |
| Shift | Fly five times faster |
| Click | Select an object and read about it |
| Double-click, G, Enter | Fly to the selected object, or to the label that has keyboard focus |
| [ / ], P / N | Previous and next stop on the grand tour |
| Home or 0 | Back to the overview above the planets |
| Space | Pause or resume time |
| , and . | Slow time down or speed it up |
| B | Run time backwards, or forwards again |
| T | Back to the present moment |
| O, L, J, H or ? | Orbits, labels, journal, help |
| Esc | Close a panel, or stop and fly freely |

The flight keys go by position, so the same cluster works on an AZERTY or Dvorak keyboard; the
other shortcuts go by the letter on the key, except that a key in the flight cluster always flies
(on a Dvorak keyboard the W key is marked ",", and on Colemak the F key is marked T): the buttons
do the rest.

## Building

You need Rust (with the `wasm32-unknown-unknown` target), `wasm-bindgen-cli` at exactly the
version pinned in `Cargo.toml`, and Node.js.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.129 --locked
cargo test                 # orbits, rotation, the catalogue, formatting
node scripts/build.mjs     # dist/ (a static site) and dist-single/ (one HTML file)
node scripts/check.mjs     # optional: fly around in headless Chrome, screenshots in .check/
```

`WINDOW=390x844 node scripts/check.mjs earth saturn` runs the browser check at a phone's size,
`WINDOW=768x1024` at a tablet's and `WINDOW=667x375` at a phone's held sideways; a page taller than
it is wide, or under 500 px on its shorter side, is checked as a touch screen. The check looks for
Chrome or Edge itself; `CHROME=/path/to/chrome` points it at one it does not find.

Serve `dist/` with any static web server (for example `python -m http.server -d dist`); opening
`dist/index.html` straight from disk does not work, because browsers will not load WebAssembly
modules from `file://` addresses. `dist-single/through-the-solar-system.html` has everything inlined
and does open from disk. The module is built without the names of its functions, which a debugger
shows in a stack trace and a player never sees; `KEEP_NAMES=1 node scripts/build.mjs` keeps them, at
a quarter again the size.

Every push to `main` is built, tested, checked in headless Chrome and published to GitHub Pages
(`.github/workflows/build.yml`); pushing a `v*` tag also attaches the single-file build to a
GitHub release.

## Embedding

The game runs inside any element that has a size:

```html
<link rel="stylesheet" href="tss.css" />
<div id="game" style="height: 600px"></div>
<script type="module">
  import init, { start } from './pkg/through_the_solar_system.js';
  await init();
  start(document.getElementById('game'), { assets: './textures/' });
</script>
```

Pages with a Content-Security-Policy need `'wasm-unsafe-eval'` in `script-src`. The game sets
styles only through the CSSOM and loads nothing from other origins. It keeps to its element: the
keys it uses, the wheel over the scene and the focus it takes never scroll the page around it.

One game runs per element. Calling `start` again on the same element replaces the game running
there, releasing its listeners, frame loop and WebGL context first; a game whose element has been
removed from the document stops itself at its next frame; and `stop(element)` (exported alongside
`start`) stops one deliberately, for pages that unmount it themselves. If the browser takes the
WebGL context away (a GPU reset, a tab evicted on a phone), the game shows a notice and stands
still until the context is restored, then rebuilds the scene and carries on.

## How it is put together

```
src/
  astro.rs      time, Kepler orbits, IAU rotation, reference frames, the compressed scale
  catalog.rs    every object: motion, look, figures, facts (with sources), hypotheses (with status)
  sim.rs        where everything is, and which way it faces, at a moment
  belts.rs      the asteroid belt, Trojans, Kuiper belt, scattered disc and Oort cloud particles
  mesh.rs       spheres, ring strips, the background stars, the heliosphere shells
  milky_way_stars.rs  the stars of the Milky Way map, drawn as points
  camera.rs     the point of view, and what a click lands on
  format.rs     numbers and light-travel times for the readouts
  web/          the browser side (WebAssembly only)
    mod.rs        start(): canvas, WebGL2 context, events, the frame loop
    app.rs        free flight, circling, autopilot, picking, the journal, readouts
    render.rs     draws a frame
    ui.rs         labels, readout, controls, panel, journal and help (HTML around the canvas)
    gl.rs         small WebGL2 helpers
    shaders/      GLSL ES 3.0: planets, rings, atmospheres, sky, stars, swarms, orbits, glows
web/            the standalone page, the game's stylesheet, and the texture maps
scripts/        build.mjs (the web build), check.mjs (the browser check)
```

The simulation and catalogue are plain Rust with native unit tests (`cargo test`), which check,
among other things, where JPL Horizons puts the planets in 1800, 1900, 2000, 2026 and 2050 and which
face Earth, Mars, Jupiter and Saturn turn to the Sun on those dates, the times of new and full Moons
at eclipses, that the Moon's shadow falls on Earth at the solar eclipses of 2024–2026 and at no
other time, the dates of Halley's Comet's 1835, 1910 and 1986 perihelia, the current distances of
Eris, Sedna, Makemake and Haumea, where JPL Horizons put the other moons in 1850, 2000 and 2026,
where it puts the asteroids and trans-Neptunian objects in 1800, 2000, 2026 and 2050, that the
figures in the panels (distances, years, days, tilts, radii, launch dates) agree with the model that
moves each object, that a ringed world is approached from the face of its rings the Sun lights,
whichever that is after each ring-plane crossing, and that the heliosphere's two boundaries are drawn
where the Voyagers crossed them.

### Adding or correcting an annotation

Each object is one `Body` in `src/catalog.rs`. Facts are `fact(text, source)`; hypotheses are
`idea(status, text)`, or `cited(status, text, source)` when they rest on a particular study, where
the status is one of `Leading`, `Supported`, `Debated`, `Open`, `Disputed` or `Speculative`. The
tests require every object to have figures, at least one fact with a source and at least one
hypothesis, and a hypothesis that leans on "a 2024 study" to name it. A figure the model can answer
(a distance from the Sun or from a parent, a year or an orbital period, a day, an axial tilt, a
radius or a diameter, a perihelion, a speed, a launch date) must agree with it to half the last digit
written plus half a percent, or two percent where the text says "about".

## Accuracy

Facts were written from NASA, ESA, JPL, IAU and peer-reviewed sources and phrased conservatively;
hypotheses are labelled by how settled they are, and the field moves quickly. Positions of the
planets stay within 0.2° of JPL Horizons over 1800–2050 (Saturn, which Jupiter swings about most,
strays furthest; the other planets stay within 0.1°). The clock shows UTC; the orbits and
rotations are computed in Terrestrial Time, the uniform time the ephemerides keep, which runs
69 seconds ahead of it today (ΔT), and the planets' poles drift as the IAU models have them (Earth's
precesses), so that Earth, Mars, Jupiter and Saturn turn the right face to the Sun to within a
quarter of a degree over the whole range. Ceres, Vesta and the trans-Neptunian objects
each run on one fixed ellipse, with mean elements fitted to JPL Horizons positions a year apart over
1800–2050: the trans-Neptunian objects stay within 0.05° of Horizons throughout, and Ceres and
Vesta, which Jupiter perturbs, within 0.8°. The other moons are drawn at squeezed distances from
their planets but in their true directions from them, as JPL Horizons gives them: within 2° for the
Galilean moons, Phobos, Deimos, Enceladus, Miranda, Triton and Charon, and within 4° for Titan and
Iapetus, whose orbits are eccentric, and for Mimas. Phobos's spiral inward, which speeds it up, and
the 44° swing to and fro every 70 years that Mimas's resonance with Tethys gives it are both
modelled. Spacecraft positions are approximate, and Planet Nine's position is illustrative only,
since it may not exist. Corrections are welcome as issues or pull requests.

## Credits and licence

Code: MIT (see `LICENSE`). Texture maps: [Solar System Scope](https://www.solarsystemscope.com/textures/),
CC BY 4.0, based on NASA mission data (see `TEXTURES.md`). Orbital elements: NASA/JPL (E. M.
Standish) and published elements for smaller bodies. Rotation models: IAU Working Group on
Cartographic Coordinates and Rotational Elements.
