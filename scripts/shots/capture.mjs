#!/usr/bin/env node
// Screenshots and a frame check of the built UI on the demo backend, in Edge or Chrome, headless.
//
//   node scripts/shots/capture.mjs [--shots [DIR]] [--only WIDTH] [--frames] [--seconds 10] [--names] [--browser PATH]
//
// --shots writes <view>-<width>-<light|dark>.webp at 1000, 1280, 1600 and 2560 px wide (--only one of them) for Home and
// Now Playing, with a demo song playing, into DIR (target/screenshots by default). --frames plays demo songs and, for each
// view and then after Next on Home and in Now Playing, prints what the page did over --seconds: running animations (and
// how many of them never end), style recalculations and layouts a second (each one a frame the page had to work out),
// long animation frames (over 50 ms) and DOM changes a second; --names also lists the running animations. While a song
// plays these should stay near the one-a-second position tick: see dev:docs/performance.md.
//
// It talks to the browser over the DevTools protocol with Node's own WebSocket and HTTP server (Node 22 or newer), so it
// needs nothing installed beyond the UI's own packages. It builds the UI with the demo backend (VITE_PYXEE_DEV_TOOLS=1, a
// release build will not start in a browser) into target/shots-ui, serves it on a free port, and removes its browser
// profile when done.
import { execSync, spawn } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { extname, join, normalize, resolve, sep } from 'node:path';

const ROOT = resolve(import.meta.dirname, '..', '..');
const DIST = join(ROOT, 'target', 'shots-ui');
const WIDTHS = [
  [1000, 700],
  [1280, 800],
  [1600, 1000],
  [2560, 1440],
];
const SCHEMES = ['light', 'dark'];
const FRAME_VIEWS = ['home', 'explore', 'library', 'queue', 'now-playing', 'lyrics'];

function arg(name, fallback) {
  const i = process.argv.indexOf(`--${name}`);
  if (i < 0) return fallback;
  const v = process.argv[i + 1];
  return v === undefined || v.startsWith('--') ? true : v;
}

function findBrowser() {
  const given = arg('browser', null);
  if (given) return given;
  const candidates = [
    'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
    'C:/Program Files/Microsoft/Edge/Application/msedge.exe',
    'C:/Program Files/Google/Chrome/Application/chrome.exe',
    '/usr/bin/microsoft-edge',
    '/usr/bin/google-chrome',
    '/usr/bin/chromium',
    '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  ];
  const found = candidates.find((p) => existsSync(p));
  if (!found) throw new Error('No Edge or Chrome found: pass --browser PATH');
  return found;
}

const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml', '.woff2': 'font/woff2', '.png': 'image/png', '.json': 'application/json' };

function serve() {
  execSync(`npx vite build --logLevel error --emptyOutDir --outDir "${DIST}"`, { cwd: join(ROOT, 'ui'), stdio: 'inherit', env: { ...process.env, VITE_PYXEE_DEV_TOOLS: '1' } });
  const server = createServer((req, res) => {
    const path = normalize(decodeURIComponent(new URL(req.url, 'http://x').pathname)).replace(/^[\\/]+/, '');
    const file = join(DIST, path || 'index.html');
    if (!file.startsWith(DIST + sep) && file !== DIST) return res.writeHead(403).end();
    const target = existsSync(file) && !file.endsWith(sep) && extname(file) ? file : join(DIST, 'index.html');
    res.writeHead(200, { 'content-type': TYPES[extname(target)] ?? 'application/octet-stream' });
    res.end(readFileSync(target));
  });
  return new Promise((ok) => server.listen(0, '127.0.0.1', () => ok(server)));
}

async function launch() {
  const profile = mkdtempSync(join(tmpdir(), 'pyxee-shots-'));
  const proc = spawn(findBrowser(), ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--no-first-run', '--hide-scrollbars', '--mute-audio', 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
  const ws = await new Promise((ok, fail) => {
    let err = '';
    proc.stderr.on('data', (d) => {
      err += d;
      const m = /DevTools listening on (ws:\S+)/.exec(err);
      if (m) ok(m[1]);
    });
    proc.on('exit', () => fail(new Error(`the browser quit: ${err.slice(-400)}`)));
  });
  return { proc, profile, port: new URL(ws).port };
}

/** One page's DevTools connection: `send(method, params)` and `on(event, fn)`. */
async function connect(port) {
  const target = await (await fetch(`http://127.0.0.1:${port}/json/new?about:blank`, { method: 'PUT' })).json();
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((ok) => ws.addEventListener('open', ok, { once: true }));
  let id = 0;
  const waiting = new Map();
  const listeners = new Map();
  ws.addEventListener('message', (e) => {
    const msg = JSON.parse(e.data);
    if (msg.id && waiting.has(msg.id)) {
      const { ok, fail } = waiting.get(msg.id);
      waiting.delete(msg.id);
      msg.error ? fail(new Error(msg.error.message)) : ok(msg.result);
    } else if (msg.method) for (const fn of listeners.get(msg.method) ?? []) fn(msg.params);
  });
  const send = (method, params = {}) =>
    new Promise((ok, fail) => {
      waiting.set(++id, { ok, fail });
      ws.send(JSON.stringify({ id, method, params }));
    });
  const on = (event, fn) => listeners.set(event, [...(listeners.get(event) ?? []), fn]);
  const close = async () => {
    ws.close();
    await fetch(`http://127.0.0.1:${port}/json/close/${target.id}`).catch(() => {});
  };
  return { send, on, close };
}

const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));

async function evaluate(page, expression) {
  const r = await page.send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
  if (r.exceptionDetails) throw new Error(`${expression.slice(0, 80)}: ${r.exceptionDetails.exception?.description ?? r.exceptionDetails.text}`);
  return r.result.value;
}

/** Clicks the first button, tab or link whose label or text is exactly `label`; false when there is none. */
const click = (page, label) =>
  evaluate(page, `(() => { const el = [...document.querySelectorAll('button,[role=tab],a')].find((e) => (e.getAttribute('aria-label') || e.textContent || '').trim() === ${JSON.stringify(label)}); if (!el) return false; el.click(); return true; })()`);

/** Prints what the page throws or logs as an error, once per message. */
async function watchErrors(page) {
  const seen = new Set();
  const say = (text) => {
    if (seen.has(text)) return;
    seen.add(text);
    console.error(`page: ${text}`);
  };
  page.on('Runtime.exceptionThrown', (p) => say(p.exceptionDetails.exception?.description ?? p.exceptionDetails.text));
  page.on('Runtime.consoleAPICalled', (p) => p.type === 'error' && say(p.args.map((a) => a.value ?? a.description).join(' ')));
  await page.send('Runtime.enable');
}

async function open(page, url, width, height, scheme) {
  await page.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
  await page.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: scheme }, { name: 'prefers-reduced-motion', value: 'no-preference' }] });
  const loaded = new Promise((ok) => page.on('Page.loadEventFired', ok));
  await page.send('Page.navigate', { url });
  await loaded;
  await sleep(1200);
  if ((await evaluate(page, 'document.visibilityState')) !== 'visible') throw new Error('the page is hidden: nothing would play');
  // A demo song playing, so the player, the lane and Now Playing show what they look like in use.
  if (!(await click(page, 'Play recently played songs again'))) throw new Error('no Play recent button on Home');
  await sleep(1500);
}

async function go(page, view) {
  const labels = { home: ['Home'], explore: ['Explore'], library: ['Library'], queue: ['Queue'], 'now-playing': ['Expand Now Playing', 'Open Now Playing'], lyrics: ['Lyrics'] }[view];
  for (const l of labels) if (await click(page, l)) break;
  await sleep(1800);
}

async function shots(port, base, dir) {
  mkdirSync(dir, { recursive: true });
  const page = await connect(port);
  await page.send('Page.enable');
  // A tab opened over the protocol starts in the background: hidden, it would hold its timers (and the demo player) back.
  await page.send('Page.bringToFront');
  await page.send('Emulation.setFocusEmulationEnabled', { enabled: true });
  await watchErrors(page);
  const written = [];
  for (const scheme of SCHEMES)
    for (const [w, h] of (arg('only', null) ? WIDTHS.filter(([x]) => String(x) === arg('only')) : WIDTHS))
      for (const view of ['home', 'now-playing']) {
        await open(page, `${base}/?home=many`, w, h, scheme);
        if (view !== 'home') await go(page, view);
        const { data } = await page.send('Page.captureScreenshot', { format: 'webp', quality: 82 });
        const name = `${view}-${w}-${scheme}.webp`;
        writeFileSync(join(dir, name), Buffer.from(data, 'base64'));
        written.push(name);
      }
  await page.close();
  console.log(`wrote ${written.length} screenshots to ${dir}`);
}

async function frames(port, base, seconds) {
  const page = await connect(port);
  await page.send('Page.enable');
  // A tab opened over the protocol starts in the background: hidden, it would hold its timers (and the demo player) back.
  await page.send('Page.bringToFront');
  await page.send('Emulation.setFocusEmulationEnabled', { enabled: true });
  await watchErrors(page);
  await page.send('Performance.enable');
  // Songs of a real length (3:30), so the seek bars move as slowly as they would, and no song ends while being measured.
  await open(page, `${base}/?home=many&len=210`, 1280, 800, 'dark');
  await evaluate(page, `(() => { window.__mut = 0; new MutationObserver((r) => { window.__mut += r.length; }).observe(document.body, { subtree: true, childList: true, attributes: true, characterData: true }); window.__laf = 0; try { new PerformanceObserver((l) => { window.__laf += l.getEntries().filter((e) => e.duration > 50).length; }).observe({ type: 'long-animation-frame' }); } catch {} })()`);
  const metric = async () => Object.fromEntries((await page.send('Performance.getMetrics')).metrics.map((m) => [m.name, m.value]));
  console.log(`view          anims  endless  styles/s  layouts/s  long-frames  dom/s   (${seconds} s, 1280x800, a demo song playing)`);
  const rows = [];
  // The last rows are the seconds after Next, on Home and in Now Playing: a new song's one-shot motion, then playing on.
  for (const view of [...FRAME_VIEWS, 'next@home', 'next@np']) {
    if (view.startsWith('next@')) {
      await click(page, 'Close Now Playing');
      await go(page, view === 'next@np' ? 'now-playing' : 'home');
      await click(page, 'Next');
      await sleep(1500);
    } else await go(page, view);
    const m0 = await metric();
    const before = await evaluate(page, `[window.__mut, window.__laf]`);
    await sleep(seconds * 1000);
    const m1 = await metric();
    const after = await evaluate(page, `[window.__mut, window.__laf]`);
    const [anims, endless] = await evaluate(page, `(() => { const a = document.getAnimations().filter((x) => x.playState === 'running'); return [a.length, a.filter((x) => x.effect?.getComputedTiming().iterations === Infinity).length]; })()`);
    const playing = await evaluate(page, `!!document.querySelector('[aria-label="Pause"]')`);
    const names = await evaluate(page, `[...new Set(document.getAnimations().filter((x) => x.playState === 'running').map((x) => (x.animationName ?? x.id ?? 'script') + ':' + (x.effect?.target?.className?.baseVal ?? x.effect?.target?.className ?? '').toString().slice(0, 40) + ':' + Math.round(x.effect?.getComputedTiming().duration ?? 0)))]`);
    const row = {
      view,
      playing,
      anims,
      endless,
      styles: (m1.RecalcStyleCount - m0.RecalcStyleCount) / seconds,
      layouts: (m1.LayoutCount - m0.LayoutCount) / seconds,
      longFrames: after[1] - before[1],
      dom: (after[0] - before[0]) / seconds,
    };
    rows.push(row);
    console.log(`${view.padEnd(13)} ${String(anims).padStart(5)}  ${String(endless).padStart(7)}  ${row.styles.toFixed(1).padStart(8)}  ${row.layouts.toFixed(1).padStart(9)}  ${String(row.longFrames).padStart(11)}  ${row.dom.toFixed(1).padStart(5)}${playing ? '' : '   (not playing!)'}`);
    if (arg('names', false) && names.length) console.log(`              ${names.join('  ')}`);
  }
  await page.close();
  return rows;
}

/**
 * Window sizes people use, in CSS pixels (Windows' scaling divides the screen's pixels; the taskbar takes 48): each screen
 * full, snapped to a half or a third, and as a tall strip at the edge; ultrawides too. The app's minimum is 360 x 560.
 */
const LAYOUT_SIZES = [
  ['720p', 1280, 672], ['720p half', 640, 672], ['720p strip', 400, 672],
  ['1080p', 1920, 1032], ['1080p half', 960, 1032], ['1080p third', 640, 1032], ['1080p strip', 400, 1032], ['1080p quarter', 960, 560],
  ['1080p uw', 2560, 1032], ['1080p uw half', 1280, 1032], ['1080p uw third', 853, 1032],
  ['1440p', 2560, 1392], ['1440p half', 1280, 1392], ['1440p strip', 420, 1392], ['1440p 125%', 2048, 1104],
  ['1440p uw', 3440, 1392], ['1440p uw half', 1720, 1392], ['1440p uw third', 1146, 1392],
  ['4k 150%', 2560, 1408], ['4k', 3840, 2112], ['4k half', 1920, 2112], ['4k strip', 480, 2112],
  ['4k uw 150%', 3413, 1408], ['5k uw', 5120, 2112], ['32:9', 5120, 1392], ['minimum', 360, 560],
];
const LAYOUT_VIEWS = ['home', 'explore', 'library', 'queue', 'artist', 'search', 'settings', 'now-playing', 'lyrics'];

/** What looks wrong on the page as it is now, as short notes (see `--layout`). */
const AUDIT = `(() => {
  const vw = innerWidth, vh = innerHeight, notes = [];
  const shown = (e) => { const r = e.getBoundingClientRect(); const s = getComputedStyle(e); return r.width > 0 && r.height > 0 && s.visibility !== 'hidden' && s.display !== 'none' && Number(s.opacity) > 0.05 ? r : null; };
  const scrollsX = (e) => { for (let a = e.parentElement; a; a = a.parentElement) { const o = getComputedStyle(a).overflowX; if (o !== 'visible') return true; } return false; };
  const label = (e) => (e.getAttribute('aria-label') || e.textContent || e.className || e.tagName).toString().trim().replace(/\\s+/g, ' ').slice(0, 28);
  const se = document.scrollingElement;
  if (se.scrollWidth > vw + 1) notes.push('page scrolls sideways by ' + (se.scrollWidth - vw) + 'px');
  if (se.scrollHeight > vh + 1 && getComputedStyle(document.body).overflowY !== 'visible') notes.push('page taller than the window by ' + (se.scrollHeight - vh) + 'px');
  const cut = [], small = [], spill = [];
  for (const e of document.querySelectorAll('button, a[href], input, select, [role=tab], h1, h2, h3')) {
    const r = shown(e); if (!r) continue;
    if ((r.right > vw + 1 || r.left < -1) && !scrollsX(e)) cut.push(label(e));
    // What is clicked is the control's label when it has one (a switch in its settings row), the search box for its field.
    const hit = e.matches('input') ? (e.closest('label') ?? (e.type === 'search' ? e.parentElement : e)) : e;
    const hr = hit.getBoundingClientRect();
    if (e.matches('button, a[href], input:not([type=range]), [role=tab]') && (hr.width < 24 || hr.height < 24) && !e.closest('[aria-hidden=true]')) small.push(label(e) + ' ' + Math.round(hr.width) + 'x' + Math.round(hr.height));
    const s = getComputedStyle(e);
    if (e.matches('h1,h2,h3,button') && e.scrollWidth > e.clientWidth + 2 && s.textOverflow !== 'ellipsis' && s.overflow !== 'visible' && !e.querySelector('.truncate, [class*=truncate]')) spill.push(label(e));
  }
  if (cut.length) notes.push('cut at the window edge: ' + cut.slice(0, 4).join(' | ') + (cut.length > 4 ? ' +' + (cut.length - 4) : ''));
  if (small.length) notes.push('targets under 24px: ' + small.slice(0, 3).join(' | ') + (small.length > 3 ? ' +' + (small.length - 3) : ''));
  if (spill.length) notes.push('text cut without an ellipsis: ' + spill.slice(0, 3).join(' | '));
  const parts = [['nav', document.querySelector('nav')], ['main', document.querySelector('main')], ['player', document.querySelector('[aria-label=Player]')], ['queue', document.querySelector('.lane, aside')]].filter(([, e]) => e && shown(e)).map(([n, e]) => [n, e.getBoundingClientRect()]);
  const npOpen = !!document.querySelector('.np-root');
  if (!npOpen) for (let i = 0; i < parts.length; i++) for (let j = i + 1; j < parts.length; j++) {
    const [a, ra] = parts[i], [b, rb] = parts[j];
    const w = Math.min(ra.right, rb.right) - Math.max(ra.left, rb.left), h = Math.min(ra.bottom, rb.bottom) - Math.max(ra.top, rb.top);
    if (w > 2 && h > 2) notes.push(a + ' overlaps ' + b + ' ' + Math.round(w) + 'x' + Math.round(h));
  }
  const main = document.querySelector('main'); const mr = main && shown(main);
  const size = mr ? Math.round(mr.width) + 'x' + Math.round(mr.height) : '-';
  if (mr && !npOpen && mr.width < 300) notes.push('main only ' + Math.round(mr.width) + 'px wide');
  if (mr && !npOpen && mr.height < 260) notes.push('main only ' + Math.round(mr.height) + 'px tall');
  let widest = 0;
  for (const p of document.querySelectorAll('main p, .np-root p')) { const r = shown(p); if (!r || p.textContent.length < 120) continue; const ch = r.width / (parseFloat(getComputedStyle(p).fontSize) * 0.5); widest = Math.max(widest, ch); }
  if (widest > 100) notes.push('text lines about ' + Math.round(widest) + ' characters long');
  const tiles = [...document.querySelectorAll('.cover-tile, .cover-art')].map(shown).filter(Boolean).map((r) => r.width);
  const tile = tiles.length ? Math.round(Math.max(...tiles)) : 0;
  if (tile > 320) notes.push('cover tiles ' + tile + 'px wide');
  return { size, tile, notes };
})()`;

async function layout(port, base, dir) {
  if (dir) mkdirSync(dir, { recursive: true });
  const page = await connect(port);
  await page.send('Page.enable');
  await page.send('Page.bringToFront');
  await page.send('Emulation.setFocusEmulationEnabled', { enabled: true });
  await watchErrors(page);
  const only = arg('sizes', null);
  const sizes = only ? LAYOUT_SIZES.filter(([n]) => only.split(',').includes(n)) : LAYOUT_SIZES;
  const views = arg('views', null) ? LAYOUT_VIEWS.filter((v) => arg('views').split(',').includes(v)) : LAYOUT_VIEWS;
  let problems = 0;
  for (const [name, w, h] of sizes) {
    for (const view of views) {
      await open(page, `${base}/?home=many`, w, h, arg('scheme', 'light') === 'dark' ? 'dark' : 'light');
      if (view === 'artist') {
        // The row's menu: its More button, or (narrow windows show none) a right click on the row.
        await evaluate(page, `(() => { const more = document.querySelector('[aria-label^="More options for"]'); if (more && more.getClientRects().length) return more.click(); const row = document.querySelector('main .trow, main [class*=trow], main li button'); row?.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 40, clientY: 200 })); })()`);
        await sleep(300);
        await evaluate(page, `[...document.querySelectorAll('[role=menuitem], [role=dialog] button, .sheet button')].find((m) => m.textContent.trim() === 'Go to artist')?.click()`);
        await sleep(1500);
      } else if (view === 'search') {
        await evaluate(page, `(() => { const s = document.querySelector('input[type=search]'); s.focus(); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(s, 'demo'); s.dispatchEvent(new Event('input', { bubbles: true })); s.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); })()`);
        await sleep(1500);
      } else if (view === 'settings') {
        await click(page, 'Settings');
        await sleep(1000);
      } else if (view === 'lyrics') {
        await go(page, 'now-playing');
        await go(page, 'lyrics');
      } else if (view !== 'home') await go(page, view);
      const r = await evaluate(page, AUDIT);
      problems += r.notes.length;
      console.log(`${name.padEnd(15)} ${String(w + 'x' + h).padEnd(10)} ${view.padEnd(12)} main ${r.size.padEnd(10)} ${r.notes.join('; ')}`);
      if (dir) {
        const { data } = await page.send('Page.captureScreenshot', { format: 'webp', quality: 50 });
        writeFileSync(join(dir, `${name.replace(/[ :%]/g, '_')}-${view}.webp`), Buffer.from(data, 'base64'));
      }
    }
  }
  await page.close();
  console.log(`${problems} notes`);
}

const server = await serve();
const base = `http://127.0.0.1:${server.address().port}`;
const browser = await launch();
try {
  const dir = arg('shots', null);
  if (dir) await shots(browser.port, base, resolve(ROOT, dir === true ? 'target/screenshots' : dir));
  if (arg('frames', false)) await frames(browser.port, base, Number(arg('seconds', 10)));
  const layoutDir = arg('layout', null);
  if (layoutDir) await layout(browser.port, base, layoutDir === true ? null : resolve(ROOT, layoutDir));
  if (!dir && !arg('frames', false) && !layoutDir) console.log('Nothing to do: pass --shots [DIR], --frames and/or --layout [DIR]');
} finally {
  const quit = new Promise((ok) => browser.proc.once('exit', ok));
  browser.proc.kill();
  server.close();
  await Promise.race([quit, sleep(5000)]);
  await sleep(300);
  try {
    rmSync(browser.profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
  } catch {
    console.error(`could not remove the browser profile ${browser.profile}: delete it by hand`);
  }
}
