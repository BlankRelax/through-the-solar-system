// Opens the built game (dist/) in headless Chrome, checks that hiding the
// labels keeps keyboard focus in the game, that the help and journal cards
// and the panel open and close by key with the focus kept, that the help
// card scrolls by key while the flight keys rest, that the time controls,
// the zoom keys and the flight keys do what the help card says, flies to a
// series of objects,
// checking that each trip arrives and is charted (and that the notice on
// arrival says so), that the readout puts you at the object's distance
// from the Sun, that every label shown is whole, apart from the others
// and off the readout, controls, panel and notice, and that the notice
// itself lies clear of the readout and the panel, and saves a screenshot
// of each to .check/; then loses the WebGL context and checks that the
// game comes back. Fails on any console error, page exception or WebGL
// error.
//
//   node scripts/build.mjs && node scripts/check.mjs [ids...]
//   PAGE=file:///.../dist-single/through-the-solar-system.html node scripts/check.mjs earth
//   WINDOW=390x844 node scripts/check.mjs earth saturn
//
// With PAGE set (the single-file build) the screenshots go to .check/single-file/.
// WINDOW sets the page's size in CSS pixels (1280x800 unless given): at a
// phone's, where the panel becomes a bottom sheet and the control bar wraps,
// a tablet's, where the side panel reaches the readout's rows, or a phone's
// held sideways, where the side panel must end above a control bar that
// wraps, the screenshots go to .check/<size>/.
// Needs Node 22+ (for the global WebSocket) and Chrome or Edge; set CHROME to
// its path if it is not found. Run as root (in a container, say) it starts
// Chrome without its sandbox, which Chrome will not run as root.

import { spawn, spawnSync } from 'node:child_process';
import { createServer } from 'node:http';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { extname, join, normalize } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = fileURLToPath(new URL('..', import.meta.url));
const DIST = join(ROOT, 'dist');
const WINDOW = process.env.WINDOW ?? '1280x800';
if (!/^\d+x\d+$/.test(WINDOW)) throw new Error(`WINDOW must be <width>x<height>, not ${WINDOW}`);
const [WIDTH, HEIGHT] = WINDOW.split('x').map(Number);
// A page taller than it is wide is a phone or a tablet held upright, and one
// under 500 px on its shorter side a phone held sideways; either is checked
// as one: a touch screen with a coarse pointer, on which the stylesheet makes
// the labels taller and wider for a finger to land on.
const TOUCH = HEIGHT > WIDTH || Math.min(WIDTH, HEIGHT) < 500;
const OUT = join(ROOT, '.check', process.env.PAGE ? 'single-file' : WINDOW === '1280x800' ? '' : WINDOW);
const PROFILE = join(tmpdir(), `tss-check-${process.pid}`);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
mkdirSync(OUT, { recursive: true });

const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm', '.webp': 'image/webp', '.md': 'text/plain' };
const server = createServer((req, res) => {
  const path = normalize(decodeURIComponent(new URL(req.url, 'http://x').pathname)).replace(/^([/\\])+/, '');
  const file = join(DIST, path || 'index.html');
  if (!file.startsWith(DIST) || !existsSync(file)) {
    res.writeHead(404).end();
    return;
  }
  res.writeHead(200, { 'Content-Type': TYPES[extname(file)] ?? 'application/octet-stream' });
  res.end(readFileSync(file));
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const BASE = `http://127.0.0.1:${server.address().port}/`;

function findChrome() {
  const candidates = [
    process.env.CHROME,
    'C:/Program Files/Google/Chrome/Application/chrome.exe',
    'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
    '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
    'google-chrome',
    'google-chrome-stable',
    'chromium',
    'chromium-browser',
    'microsoft-edge',
  ].filter(Boolean);
  const found = candidates.find((c) => (c.includes('/') ? existsSync(c) : spawnSync(c, ['--version']).status === 0));
  // Spawned with no path, Node only says its "file" argument is not a string.
  if (!found) throw new Error(`Chrome or Edge not found${process.env.CHROME ? ` at CHROME=${process.env.CHROME}` : ''}: set CHROME to its path`);
  return found;
}

// Chrome refuses to run its sandbox as root, which is how a container (a
// CI runner, say) usually runs; the sandbox guards against pages one does
// not trust, and this one is the game's own.
const AS_ROOT = process.getuid?.() === 0;
const chrome = spawn(
  findChrome(),
  [
    '--headless=new',
    '--remote-debugging-port=0',
    '--enable-unsafe-swiftshader',
    '--use-angle=swiftshader',
    ...(process.env.CI || AS_ROOT ? ['--no-sandbox'] : []),
    `--window-size=${WINDOW.replace('x', ',')}`,
    '--hide-scrollbars',
    // The card's scroll keys move it at once, to be read, rather than over
    // an animation timed by frames that software rendering draws slowly.
    '--disable-smooth-scrolling',
    '--no-first-run',
    `--user-data-dir=${PROFILE}`,
    'about:blank',
  ],
  { stdio: ['ignore', 'ignore', 'pipe'] },
);
// What Chrome said, for the report if it gives up before it can be reached.
let chromeSaid = '';
chrome.stderr.on('data', (chunk) => (chromeSaid = (chromeSaid + chunk).slice(-2000)));
let chromeExit = null;
chrome.on('exit', (code, signal) => (chromeExit = signal ?? code));
// However the check ends, an exception included, Chrome goes and its
// profile with it: an early failure used to leave the profile in the
// temporary folder.
process.on('exit', () => {
  chrome.kill();
  try {
    rmSync(PROFILE, { recursive: true, force: true });
  } catch {}
});

async function socketUrl() {
  for (let i = 0; i < 100; i++) {
    // Chrome that quits at once (run as root with its sandbox on, or a
    // binary that cannot start) is reported in its own words, not after
    // twenty seconds as a start that never came.
    if (chromeExit !== null) throw new Error(`Chrome exited (${chromeExit}) before it could be reached:\n${chromeSaid.trim()}`);
    try {
      const port = readFileSync(join(PROFILE, 'DevToolsActivePort'), 'utf8').split('\n')[0].trim();
      const page = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((t) => t.type === 'page');
      if (page) return page.webSocketDebuggerUrl;
    } catch {}
    await sleep(200);
  }
  throw new Error(`Chrome did not start:\n${chromeSaid.trim()}`);
}

const ws = new WebSocket(await socketUrl());
await new Promise((r) => ws.addEventListener('open', r));
let nextId = 0;
const waiting = new Map();
const listeners = new Map();
ws.addEventListener('message', (e) => {
  const msg = JSON.parse(e.data);
  if (msg.id) {
    const { resolve, reject } = waiting.get(msg.id);
    waiting.delete(msg.id);
    msg.error ? reject(new Error(msg.error.message)) : resolve(msg.result);
  } else {
    for (const fn of listeners.get(msg.method) ?? []) fn(msg.params);
  }
});
const send = (method, params = {}) =>
  new Promise((resolve, reject) => {
    const id = ++nextId;
    waiting.set(id, { resolve, reject });
    ws.send(JSON.stringify({ id, method, params }));
  });
const on = (method, fn) => listeners.set(method, [...(listeners.get(method) ?? []), fn]);

const problems = [];
await send('Page.enable');
await send('Runtime.enable');
await send('Log.enable');
await send('Emulation.setFocusEmulationEnabled', { enabled: true });
// The page is given its size outright. --window-size above is the window's,
// of which headless Chrome keeps 200 px for a frame it never draws, so the
// page the checks ran on was 1280 × 600, and the "phone" 390 × 644. Mobile
// emulation gives the page a coarse pointer that cannot hover.
await send('Emulation.setDeviceMetricsOverride', { width: WIDTH, height: HEIGHT, deviceScaleFactor: 1, mobile: TOUCH });
if (TOUCH) await send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 });
on('Runtime.exceptionThrown', (p) => problems.push(`exception: ${p.exceptionDetails.exception?.description ?? p.exceptionDetails.text}`));
on('Runtime.consoleAPICalled', (p) => {
  if (p.type === 'error' || p.type === 'warning') problems.push(`console.${p.type}: ${p.args.map((a) => a.value ?? a.description).join(' ')}`);
});
// Some headless Chrome builds read every WebGL frame back for software
// compositing and log it as a driver performance warning. A page that only
// clears a canvas gets it too, so it says nothing about the game.
const READBACK_STALL = /GL Driver Message \([^)]*Performance[^)]*\): GPU stall due to ReadPixels/;
on('Log.entryAdded', (p) => {
  if (p.entry.level === 'warning' && READBACK_STALL.test(p.entry.text)) return;
  if (p.entry.level === 'error' || p.entry.level === 'warning') problems.push(`log.${p.entry.level}: ${p.entry.text}`);
});

const evaluate = async (expression) => {
  const { result, exceptionDetails } = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
  if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
  return result.value;
};
const shot = async (name) => {
  const { data } = await send('Page.captureScreenshot', { format: 'png' });
  writeFileSync(join(OUT, `${name}.png`), Buffer.from(data, 'base64'));
};
const click = (selector) => evaluate(`document.querySelector(${JSON.stringify(selector)}).click()`);

const loaded = new Promise((r) => on('Page.loadEventFired', r));
await send('Page.navigate', { url: process.env.PAGE ?? BASE });
await loaded;
await sleep(4000);
await shot('00-intro');
const size = await evaluate(`innerWidth + 'x' + innerHeight + (matchMedia('(pointer: coarse)').matches ? ' touch' : '')`);
const wanted = WINDOW + (TOUCH ? ' touch' : '');
if (size !== wanted || !(await evaluate(`!!document.querySelector('[data-action=explore]')`))) {
  console.log([size === wanted ? 'the game did not start' : `the page is ${size}, not ${wanted}`, ...problems].join(String.fromCharCode(10)));
  process.exit(1);
}
await click('[data-action=explore]');
await sleep(1500);
await shot('01-overview');

// Hiding the labels (L) while one has keyboard focus must leave the focus in
// the game, not on the page body, so that L brings the labels back.
// A key that types a character carries it as text; Home and the like do not.
const press = async (key, code, keyCode) => {
  await send('Input.dispatchKeyEvent', { type: 'keyDown', key, code, ...(key.length === 1 ? { text: key } : {}), windowsVirtualKeyCode: keyCode });
  await send('Input.dispatchKeyEvent', { type: 'keyUp', key, code, windowsVirtualKeyCode: keyCode });
};
// A held key works at the game's frames, so it is held for `ms` from the
// first frame drawn after it goes down: under software rendering a frame can
// take most of a second, and a key put down and let go between two frames
// would never have been held at all.
const frame = () => evaluate(`new Promise((done) => requestAnimationFrame(() => done()))`);
const hold = async (key, code, keyCode, ms) => {
  await send('Input.dispatchKeyEvent', { type: 'keyDown', key, code, text: key, windowsVirtualKeyCode: keyCode });
  await frame();
  await sleep(ms);
  await send('Input.dispatchKeyEvent', { type: 'keyUp', key, code, windowsVirtualKeyCode: keyCode });
};
const text = (sel) => evaluate(`document.querySelector(${JSON.stringify(sel)}).textContent`);
const focused = await evaluate(`(() => {
  const label = [...document.querySelectorAll('.tss-label')].find((l) => !l.hidden && !l.classList.contains('is-selected'));
  label?.focus();
  return !!label && document.activeElement === label;
})()`);
if (!focused) {
  problems.push('labels: no label to focus at the overview');
} else {
  const shown = () => evaluate(`document.querySelectorAll('.tss-label:not([hidden])').length`);
  await press('l', 'KeyL', 76);
  for (let t = 0; t < 40 && (await shown()) > 0; t++) await sleep(250);
  const off = await shown();
  const kept = await evaluate(`document.querySelector('.tss').contains(document.activeElement)`);
  await press('l', 'KeyL', 76);
  for (let t = 0; t < 40 && (await shown()) === 0; t++) await sleep(250);
  if (!kept) problems.push('labels: hiding a focused label sent the focus out of the game');
  if (off !== 0) problems.push(`labels: L left ${off} labels up`);
  if ((await shown()) === 0) problems.push('labels: pressing L again did not bring the labels back');
}

// Every label shown must lie whole within the game, clear of every other
// label and of the readout, the control bar, an open panel and a notice
// that is up (the game places them by their measured size: a pixel of
// slack covers the rounding of their positions). Placed by an estimate of
// their size, labels overlapped by 2 px, and 6 px on a phone, and a label
// at an edge was cut to its last letters. The readout must be clear of an
// open panel too: on a tablet held upright the panel covered the end of
// its longest line. And the control bar must be clear of an open panel or
// wholly under it, as a phone's bottom sheet has it by design, never cut
// across: on a phone held sideways, where the bar wraps into two rows, the
// panel lay over the top row. And a notice that is up must lie clear of the
// readout and of an open panel: on a phone held sideways the arrival notice,
// wider than the room beside the panel, ran 60 px under the panel's text.
const labelProblems = (where) => evaluate(`(() => {
  const o = document.querySelector('.tss').getBoundingClientRect();
  const rect = (e) => { const r = e.getBoundingClientRect(); return [r.left - o.left, r.top - o.top, r.right - o.left, r.bottom - o.top]; };
  const meet = (a, b) => a[0] < b[2] - 1 && a[2] > b[0] + 1 && a[1] < b[3] - 1 && a[3] > b[1] + 1;
  const blocks = ['.tss-hud', '.tss-bar', '.tss-panel:not([hidden])', '.tss-toast.is-on'].flatMap((s) => [...document.querySelectorAll(s)]).map(rect);
  const labels = [...document.querySelectorAll('.tss-label:not([hidden])')].map((l) => ({ name: l.textContent, r: rect(l) }));
  const problems = [];
  const within = (a, b) => a[0] >= b[0] - 1 && a[1] >= b[1] - 1 && a[2] <= b[2] + 1 && a[3] <= b[3] + 1;
  const hud = rect(document.querySelector('.tss-hud'));
  const bar = rect(document.querySelector('.tss-bar'));
  for (const panel of document.querySelectorAll('.tss-panel:not([hidden])')) {
    const p = rect(panel);
    if (meet(hud, p)) problems.push('the readout lies under the panel');
    if (meet(p, bar) && !within(bar, p)) problems.push('the panel cuts across the controls');
  }
  for (const toast of document.querySelectorAll('.tss-toast.is-on')) {
    const t = rect(toast);
    if (meet(t, hud)) problems.push('the notice lies over the readout');
    for (const panel of document.querySelectorAll('.tss-panel:not([hidden])')) if (meet(t, rect(panel))) problems.push('the notice lies over the panel');
  }
  for (const [k, a] of labels.entries()) {
    if (a.r[0] < -1 || a.r[1] < -1 || a.r[2] > o.width + 1 || a.r[3] > o.height + 1) problems.push(a.name + ' runs off the edge');
    if (blocks.some((b) => meet(a.r, b))) problems.push(a.name + ' lies over the readout, controls, panel or notice');
    for (const b of labels.slice(k + 1)) if (meet(a.r, b.r)) problems.push(a.name + ' and ' + b.name + ' overlap');
  }
  return problems;
})()`).then((list) => problems.push(...list.map((p) => `labels at ${where}: ${p}`)));
await labelProblems('the overview');

// The cards and the panel, as the help card gives them. H opens the help
// and makes the labels, controls and panel behind it inert, and the card
// takes the keyboard focus; while it has it, the keys that scroll the card
// (the arrows, End, Home, Space) are the card's, and the flight keys rest:
// taken for the game, ArrowDown turned the view and left the card where it
// was, Home flew to the overview, Space stopped the clock, and W flew on
// behind the card. Esc closes it and gives the focus back to the game, or
// to the button that opened it, since focus left on a hidden card falls to
// the page body, where no key reaches the game. J opens the journal with
// every object listed, and H over it swaps the cards. A click on a label
// opens the panel, named by its own heading, and Esc closes it: with the
// focus on a control the focus stays there, and with the focus on one of
// the panel's own buttons it goes back to the game.
const hidden = (sel) => evaluate(`document.querySelector(${JSON.stringify(sel)}).hidden`);
const focusOn = () => evaluate(`(() => {
  const a = document.activeElement;
  if (!a || a === document.body) return 'the page body';
  if (a.classList.contains('tss')) return 'the game';
  return a.tagName.toLowerCase() + (a.dataset.action ? '[' + a.dataset.action + ']' : a.className ? '.' + a.className.split(' ')[0] : '');
})()`);
// A key is acted on at the game's next frame, which software rendering
// can hold back for most of a second: what a key should bring is waited
// for, up to a few seconds, rather than read after a fixed moment, and
// what it must not bring is read once two more frames have been drawn
// and the readout written again.
const until = async (fn, ms = 5000) => {
  for (let t = 0; t < ms / 100; t++) {
    if (await fn()) return true;
    await sleep(100);
  }
  return fn();
};
const settled = async () => {
  await evaluate(`new Promise((done) => { let left = 2; const tick = () => (--left > 0 ? requestAnimationFrame(tick) : done()); requestAnimationFrame(tick); })`);
  await sleep(300);
};
await press('h', 'KeyH', 72);
if (!(await until(async () => !(await hidden('.tss-help'))))) problems.push('cards: H did not open the help');
if ((await focusOn()) !== 'div.tss-card') problems.push(`cards: the help card did not take the focus (it is on ${await focusOn()})`);
if (!(await evaluate(`['.tss-labels', '.tss-bar', '.tss-panel'].every((s) => document.querySelector(s).inert)`))) problems.push('cards: the game behind the help is not inert');
// The help card is taller than the page at every size the check runs at;
// a card that fits its page has nothing to scroll and is not asked to.
const card = () => evaluate(`(({ scrollTop, scrollHeight, clientHeight }) => [scrollTop, scrollHeight - clientHeight])(document.querySelector('.tss-help .tss-card'))`);
const [, room] = await card();
await press('ArrowDown', 'ArrowDown', 40);
if (room > 0 && !(await until(async () => (await card())[0] > 0))) problems.push('cards: ArrowDown did not scroll the help card');
await press('End', 'End', 35);
if (room > 0 && !(await until(async () => Math.abs((await card())[0] - room) <= 1))) problems.push(`cards: End left the help card at ${(await card())[0]} of ${room}`);
await press('Home', 'Home', 36);
if (!(await until(async () => (await card())[0] === 0))) problems.push(`cards: Home left the help card at ${(await card())[0]}`);
await settled();
if ((await text('.tss-near')).startsWith('Flying')) problems.push('cards: Home flew to the overview from the help card');
await press(' ', 'Space', 32);
if (room > 0 && !(await until(async () => (await card())[0] > 0))) problems.push('cards: Space did not scroll the help card');
await settled();
if ((await text('.tss-warp')) === 'Time paused') problems.push('cards: Space stopped the clock from the help card');
const parked = await text('.tss-where');
await hold('w', 'KeyW', 87, 600);
await settled();
if ((await text('.tss-where')) !== parked) problems.push(`cards: W flew the camera from the help card (${parked} to ${await text('.tss-where')})`);
await press('Escape', 'Escape', 27);
if (!(await until(() => hidden('.tss-help')))) problems.push('cards: Esc did not close the help');
if ((await focusOn()) !== 'the game') problems.push(`cards: closing the help left the focus on ${await focusOn()}`);
if (await evaluate(`document.querySelector('.tss-labels').inert`)) problems.push('cards: the labels stayed inert after the help closed');
// Opened from its button, the help hands the focus back to the button.
await evaluate(`document.querySelector('[data-action=help]').focus(); document.querySelector('[data-action=help]').click()`);
if (!(await until(async () => !(await hidden('.tss-help'))))) problems.push('cards: the help button did not open the help');
await press('Escape', 'Escape', 27);
if (!(await until(() => hidden('.tss-help')))) problems.push('cards: Esc did not close the help opened from its button');
if ((await focusOn()) !== 'button[help]') problems.push(`cards: closing the help opened from its button left the focus on ${await focusOn()}`);
await press('j', 'KeyJ', 74);
if (!(await until(async () => !(await hidden('.tss-journal'))))) problems.push('cards: J did not open the journal');
const [listed, objects] = await evaluate(`[document.querySelectorAll('.tss-journal-list li').length, document.querySelectorAll('.tss-label').length]`);
if (listed !== objects) problems.push(`cards: the journal lists ${listed} objects of ${objects}`);
await press('h', 'KeyH', 72);
if (!(await until(async () => (await hidden('.tss-journal')) && !(await hidden('.tss-help'))))) problems.push('cards: H over the journal did not swap the cards');
await press('Escape', 'Escape', 27);
if (!(await until(async () => (await hidden('.tss-help')) && (await hidden('.tss-journal'))))) problems.push('cards: Esc left a card open');
if ((await focusOn()) !== 'button[help]') problems.push(`cards: the focus went to ${await focusOn()} after the cards closed`);
const selected = await evaluate(`(() => {
  const label = [...document.querySelectorAll('.tss-label')].find((l) => !l.hidden);
  label?.click();
  return label?.textContent ?? '';
})()`);
if (!(await until(async () => !(await hidden('.tss-panel'))))) problems.push(`panel: a click on the ${selected} label did not open the panel`);
const named = await evaluate(`document.getElementById(document.querySelector('.tss-panel').getAttribute('aria-labelledby'))?.textContent ?? ''`);
if (named !== selected) problems.push(`panel: the panel for ${selected} is named "${named}"`);
// A button's tooltip names its key for a mouse user; aria-keyshortcuts
// names it to assistive technology, which cannot hover. Every button whose
// tooltip gives a key must carry it, and the panel's Fly here, which has no
// tooltip, its own.
const unnamed = await evaluate(`[...document.querySelectorAll('.tss button[title*="("]')].filter((b) => !b.getAttribute('aria-keyshortcuts')).map((b) => b.title)`);
if (unnamed.length) problems.push(`controls: ${unnamed.join('; ')}: the tooltip names a key, aria-keyshortcuts does not`);
const flyKeys = await evaluate(`document.querySelector('.tss-panel [data-action^="fly:"]')?.getAttribute('aria-keyshortcuts') ?? ''`);
if (flyKeys !== 'G Enter') problems.push(`panel: Fly here names its keys as "${flyKeys}"`);
// The focus is on the help button, as the last step left it.
await press('Escape', 'Escape', 27);
if (!(await until(() => hidden('.tss-panel')))) problems.push('panel: Esc did not close the panel');
if ((await focusOn()) !== 'button[help]') problems.push(`panel: closing the panel from the help button moved the focus to ${await focusOn()}`);
await evaluate(`[...document.querySelectorAll('.tss-label')].find((l) => !l.hidden).click()`);
if (!(await until(async () => !(await hidden('.tss-panel'))))) problems.push('panel: a second click on a label did not open the panel');
await evaluate(`document.querySelector('.tss-close').focus()`);
await press('Escape', 'Escape', 27);
if (!(await until(() => hidden('.tss-panel')))) problems.push('panel: Esc did not close the panel from its close button');
if ((await focusOn()) !== 'the game') problems.push(`panel: closing the panel from its close button left the focus on ${await focusOn()}`);
// The steps that follow press keys at the game itself, wherever the focus was left.
await evaluate(`document.querySelector('.tss').focus()`);

// The time controls, the zoom keys and the flight keys, as the help card
// gives them. Space stops the clock and starts it again; . and , change its
// pace and change it back; B runs it backwards; T brings it back to the
// present; + and −, held, raise and lower the speed of free flight; W,
// held, flies the camera on (toward the Sun, from the overview); Home brings
// the overview back, where + and − held bring it nearer the Sun and take it
// further out again. The readout is written ten times a second, so each is
// read after a moment.
const clock = async () => Date.parse((await text('.tss-date')).replace(',', ''));
await press(' ', 'Space', 32);
await sleep(600);
const [stopped, stoppedAt] = [await text('.tss-warp'), await clock()];
await sleep(1500);
if (stopped !== 'Time paused' || (await clock()) !== stoppedAt) problems.push(`controls: Space did not stop the clock ("${stopped}")`);
await press(' ', 'Space', 32);
await sleep(1500);
if (!((await clock()) > stoppedAt)) problems.push('controls: Space did not start the clock again');
await press('.', 'Period', 190);
await sleep(600);
const faster = await text('.tss-warp');
await press(',', 'Comma', 188);
await sleep(600);
const back = await text('.tss-warp');
if (faster !== '6 hours per second' || back !== '1 hour per second') problems.push(`controls: . and , gave "${faster}" then "${back}"`);
await press('b', 'KeyB', 66);
await sleep(600);
const [reversed, turnedAt] = [await text('.tss-warp'), await clock()];
await sleep(1500);
if (!reversed.endsWith('backwards') || !((await clock()) < turnedAt)) problems.push(`controls: B did not run time backwards ("${reversed}")`);
await press('b', 'KeyB', 66);
await press('t', 'KeyT', 84);
await sleep(300);
const [present, now] = [await clock(), await evaluate('Date.now()')];
if (Math.abs(present - now) > 3_600_000) problems.push(`controls: T did not bring the clock back to the present (${await text('.tss-date')})`);
// In free flight, which the title card's Fly freely left the game in, + and
// − held set the speed, as the wheel does, and the notice says so. A
// keyboard had no way to change it, nor to zoom while circling an object.
const speed = async () => Number((await text('.tss-toast')).match(/^Speed × ([\d.]+)$/)?.[1]);
await hold('+', 'Equal', 187, 1000);
await settled();
const raised = await speed();
if (!(raised > 1)) problems.push(`controls: holding + in free flight did not raise the speed ("${await text('.tss-toast')}")`);
await hold('-', 'Minus', 189, 1000);
await settled();
const lowered = await speed();
if (!(lowered < raised)) problems.push(`controls: holding − in free flight did not lower the speed ("${await text('.tss-toast')}")`);
const standing = await text('.tss-where');
await hold('w', 'KeyW', 87, 1200);
await sleep(600);
if ((await text('.tss-where')) === standing) problems.push(`controls: holding W did not move the camera (${standing})`);
await press('Home', 'Home', 36);
for (let t = 0; t < 60 && !(await text('.tss-near')).startsWith('Overview'); t++) await sleep(250);
if (!(await text('.tss-near')).startsWith('Overview')) problems.push(`controls: Home did not bring the overview back: ${await text('.tss-near')}`);
// Circling the Sun at the overview, + held brings the view nearer it and −
// held takes it further out, past where it began: the readout's distance
// from the Sun falls, then climbs.
const sunAu = async () => Number((await text('.tss-where')).match(/([\d,.]+) AU from the Sun/)?.[1].replace(/,/g, ''));
const began = await sunAu();
await hold('+', 'Equal', 187, 1000);
await settled();
const nearer = await sunAu();
if (!(nearer < began)) problems.push(`controls: holding + did not zoom in (${began} AU from the Sun, then ${nearer})`);
await hold('-', 'Minus', 189, 2000);
await settled();
const farther = await sunAu();
if (!(farther > began)) problems.push(`controls: holding − did not zoom out (${nearer} AU from the Sun, then ${farther})`);

const ids = process.argv.slice(2);
const stops = ids.length ? ids : ['sun', 'earth', 'moon', 'mars', 'jupiter', 'io', 'saturn', 'titan', 'uranus', 'neptune', 'pluto', 'asteroid-belt', 'kuiper-belt', 'heliosphere', 'oort-cloud'];
// Every notice the toast shows, however briefly: one shown and replaced in
// the same frame is never drawn, so the arrival notice must carry the news
// of a new journal entry itself.
await evaluate(`(() => {
  const toast = document.querySelector('.tss-toast');
  window.tssToasts = [];
  new MutationObserver(() => window.tssToasts.push(toast.textContent)).observe(toast, { childList: true, characterData: true, subtree: true });
})()`);
for (const [n, id] of stops.entries()) {
  const ok = await evaluate(`(() => {
    const plain = (s) => s.toLowerCase().replace(/[^a-z0-9]+/g, ' ').trim().replace(/^the /, '');
    const b = [...document.querySelectorAll('.tss-label')].find(l => plain(l.getAttribute('aria-label')).startsWith(${JSON.stringify(id.replace(/-/g, ' '))}));
    const i = b ? b.dataset.action.split(':')[1] : null;
    if (i === null) return false;
    const fly = document.createElement('button');
    fly.dataset.action = 'fly:' + i;
    document.querySelector('.tss-labels').append(fly);
    window.tssNew = !document.querySelector('.tss-journal-list [data-action="fly:' + i + '"]').classList.contains('is-visited');
    window.tssToasts = [];
    fly.click();
    fly.remove();
    return true;
  })()`);
  if (!ok) {
    problems.push(`no label for ${id}`);
    continue;
  }
  // Software rendering is slow: wait for the trip to start, then to end.
  const near = () => evaluate(`document.querySelector('.tss-near').textContent`);
  for (let t = 0; t < 20 && (await near()).startsWith('Visiting'); t++) await sleep(250);
  for (let t = 0; t < 120; t++) {
    await sleep(500);
    if ((await near()).startsWith('Visiting')) break;
  }
  const arrived = await near();
  if (!arrived.startsWith('Visiting')) problems.push(`did not arrive at ${id}: ${arrived || '(no readout)'}`);
  await sleep(800);
  const [fresh, toasts] = await evaluate(`[window.tssNew, window.tssToasts]`);
  const notice = toasts.find((t) => t.startsWith('Arrived'));
  if (fresh && !/journal/i.test(notice ?? '')) problems.push(`arriving at ${id} did not say it was charted: ${JSON.stringify(toasts)}`);
  // The panel was built when the trip began; arriving charts the object,
  // and the panel's header must say so without it being selected again.
  const kind = await evaluate(`document.querySelector('.tss-kind')?.textContent ?? ''`);
  if (!/journal/i.test(kind)) problems.push(`arriving at ${id} charted it, but the panel's header says "${kind}"`);
  // Visiting an object, the readout gives its distance from the Sun as the
  // panel does, to the last digit shown: read off the squeezed scene it put
  // the visitor to Saturn at 7.9 AU, with Saturn at 9.4 AU.
  const [where, live] = await evaluate(`[document.querySelector('.tss-where').textContent, document.querySelector('.tss-live')?.textContent ?? '']`);
  const au = (text) => text.match(/([\d,.]+) AU from the Sun/)?.[1];
  const [here, there] = [au(where), au(live)];
  if (here && there) {
    const digit = 10 ** -Math.min(...[here, there].map((s) => (s.split('.')[1] ?? '').length));
    const [a, b] = [here, there].map((s) => Number(s.replace(/,/g, '')));
    if (Math.abs(a - b) > digit * 1.01) problems.push(`at ${id} the readout says "${where}" but the panel "${live}"`);
  }
  await labelProblems(id);
  await shot(`${String(n + 2).padStart(2, '0')}-${id}`);
}

// Lose the WebGL context on purpose and give it back: the game must say so
// and stand still while it is gone, then draw and run again once it returns.
const recovery = await evaluate(`(async () => {
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  const ext = document.querySelector('.tss-canvas').getContext('webgl2').getExtension('WEBGL_lose_context');
  if (!ext) return 'WEBGL_lose_context is not available';
  const date = () => document.querySelector('.tss-date').textContent;
  ext.loseContext();
  await wait(1000);
  if (!document.querySelector('.tss-toast').textContent.startsWith('Graphics were interrupted')) return 'no notice while the context was lost';
  const frozen = date();
  await wait(1000);
  if (date() !== frozen) return 'the clock ran on while the context was lost';
  ext.restoreContext();
  for (let t = 0; t < 60; t++) {
    await wait(250);
    if (date() !== frozen) return 'ok';
  }
  return 'the game did not resume after the context was restored';
})()`);
if (recovery !== 'ok') problems.push(`context loss: ${recovery}`);
await shot(`${String(stops.length + 2).padStart(2, '0')}-restored`);

// Start the game again in the same element, then one in an element that is
// removed from the page: each earlier game must stop and give up its WebGL
// context, and the new one must run. (The single-file page has no module
// to import start() from, so this is skipped for it.)
if (!process.env.PAGE) {
  const restart = await evaluate(`(async () => {
    const wait = (ms) => new Promise((r) => setTimeout(r, ms));
    const { start } = await import('./pkg/through_the_solar_system.js');
    const game = document.getElementById('game');
    const first = game.querySelector('.tss-canvas');
    const gl = first.getContext('webgl2');
    start(game, { assets: './textures/' });
    if (game.querySelector('.tss-canvas') === first) return 'the canvas was not replaced';
    if (!gl.isContextLost()) return 'the first game kept its context';
    game.querySelector('[data-action=explore]').click();
    await wait(300);
    const date = () => game.querySelector('.tss-date').textContent;
    const before = date();
    await wait(1500);
    if (!before || date() === before) return 'the second game does not run';
    const spare = document.body.appendChild(document.createElement('div'));
    spare.style.cssText = 'position:fixed;inset:0';
    start(spare, { assets: './textures/' });
    const canvas = spare.querySelector('.tss-canvas');
    spare.remove();
    await wait(500);
    if (!canvas.getContext('webgl2').isContextLost()) return 'a game whose element was removed kept its context';
    return 'ok';
  })()`);
  if (restart !== 'ok') problems.push(`restart: ${restart}`);
}

// The readout must show a date, and every stop flown to must be in the
// journal (an object is charted on arrival, a region when you stop in it).
const hud = await evaluate(`document.querySelector('.tss-hud').innerText`);
const journal = await evaluate(`document.querySelector('.tss-journal-button').textContent`);
console.log(hud.replace(/\n/g, ' | '));
console.log(journal);
if (!/\b(1[89]|20)\d\d\b/.test(hud)) problems.push(`no date in the readout: ${hud.replace(/\n/g, ' | ')}`);
const charted = Number(journal.match(/Journal (\d+)/)?.[1]);
if (!(charted >= stops.length)) problems.push(`"${journal}" after ${stops.length} stops`);
ws.close();
chrome.kill();
server.close();
if (problems.length) {
  console.log(problems.join('\n'));
  process.exit(1);
}
console.log(`ok: screenshots in ${OUT}`);
