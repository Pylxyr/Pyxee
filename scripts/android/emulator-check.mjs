// The app on the emulator, as a phone runs it (android.yml, job `emulator`). Drives the page through the WebView's
// DevTools socket (a debug build has it) and the phone through adb, and checks what only a running phone shows:
// - songs on the phone are found (MediaStore) and one plays,
// - it keeps playing with the screen off (the foreground service and the media session),
// - the media buttons a headset or the lock screen sends pause, play and skip it (the session's commands reach the engine),
// - the notification with its controls is there.
// Screenshots of the app and of the notification go to the folder given as the first argument.
//
// node emulator-check.mjs <out-dir>     (playwright-core must be installed next to it or globally)
import { execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { _android as android } from 'playwright-core';

const PACKAGE = 'dev.pyxee.app';
const out = process.argv[2] ?? 'emulator-out';
mkdirSync(out, { recursive: true });

const adb = (...args) => execFileSync('adb', args, { encoding: 'utf8', maxBuffer: 64 << 20 });
const shell = (cmd) => adb('shell', cmd);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const failures = [];
function check(ok, what) {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`);
  if (!ok) failures.push(what);
}
async function until(what, test, timeoutMs = 30_000, everyMs = 500) {
  const end = Date.now() + timeoutMs;
  for (;;) {
    const value = await test();
    if (value) return value;
    if (Date.now() > end) return null;
    await sleep(everyMs);
  }
}

/** Pyxee's media session as dumpsys shows it: its state and the title it shows. */
function session() {
  const text = shell('dumpsys media_session');
  const at = text.indexOf(`package=${PACKAGE}`);
  if (at < 0) return null;
  const block = text.slice(at, at + 4000);
  const state = /state=PlaybackState \{state=([A-Z_]+)/.exec(block)?.[1] ?? /state=(\w+)\(\d+\)/.exec(block)?.[1] ?? null;
  const title = /description=([^,\n]+)/.exec(block)?.[1]?.trim() ?? null;
  return { state, title, block };
}
const playing = () => session()?.state === 'PLAYING';
const paused = () => session()?.state === 'PAUSED';
const screenshot = (name) => writeFileSync(join(out, `${name}.png`), execFileSync('adb', ['exec-out', 'screencap', '-p'], { maxBuffer: 64 << 20 }));

const pid = await until('the app runs', () => shell(`pidof ${PACKAGE}`).trim() || null, 60_000);
check(Boolean(pid), 'the app starts');
if (!pid) process.exit(1);
const [device] = await android.devices();
check(Boolean(device), 'adb sees the emulator');
if (!device) process.exit(1);
/** Rejects after `ms`: a step that hangs (the DevTools socket can stall) fails the check instead of the job's clock. */
const within = (ms, what, promise) =>
  Promise.race([promise, new Promise((_, reject) => setTimeout(() => reject(new Error(`${what}: no answer in ${ms / 1000} s`)), ms))]);
let page = null;
for (let attempt = 1; attempt <= 3 && !page; attempt++) {
  try {
    const webview = await within(60_000, 'the WebView', device.webView({ pkg: PACKAGE }, { timeout: 55_000 }));
    page = await within(30_000, 'its page', webview.page());
  } catch (e) {
    console.log(`     attempt ${attempt}: ${String(e)}`);
  }
}
check(Boolean(page), 'the WebView is reachable (debug build)');
if (!page) process.exit(1);
page.setDefaultTimeout(30_000);
await page.waitForSelector('.island', { timeout: 60_000 });
check((await page.evaluate(() => document.documentElement.dataset.os)) === 'android', 'the page knows it is on a phone');
screenshot('01-home');

// Library -> On this device: the songs pushed to the phone (permission granted with pm grant before the start).
await page.locator('.island-item', { hasText: 'Library' }).click();
await page.getByRole('tab', { name: 'On this device' }).click();
const row = await until('songs on the phone', async () => ((await page.locator('.trow-main').count()) > 0 ? page.locator('.trow-main').first() : null), 90_000, 1000);
check(Boolean(row), 'songs on the phone are listed');
screenshot('02-on-this-device');
if (!row) process.exit(1);
await row.click();
check(Boolean(await until('playing', playing, 30_000)), 'a song plays (the media session says PLAYING)');
const first = session()?.title;
console.log(`     session shows: ${first}`);
screenshot('03-playing');

// The screen goes off; the music goes on.
shell('input keyevent KEYCODE_SLEEP');
await sleep(20_000);
check(playing(), 'still playing 20 s after the screen went off');
const audio = shell('dumpsys audio');
check(/state:started/.test(audio), 'an audio player is started with the screen off');
writeFileSync(join(out, 'dumpsys-audio.txt'), audio);

// The media buttons (a headset, the lock screen, a watch): dispatched by the system to the active media session.
const press = (key) => shell(`cmd media_session dispatch ${key}`);
press('pause');
check(Boolean(await until('paused', paused, 10_000)), 'the pause button pauses');
press('play');
check(Boolean(await until('playing', playing, 10_000)), 'the play button plays');
press('next');
const next = await until('another song', () => {
  const s = session();
  return s && s.title && s.title !== first ? s.title : null;
}, 15_000);
check(Boolean(next), 'the next button goes to the next song');
console.log(`     session shows: ${next}`);

// Back on: the notification with the controls.
shell('input keyevent KEYCODE_WAKEUP');
shell('wm dismiss-keyguard');
await sleep(1500);
const notes = shell('dumpsys notification --noredact');
check(new RegExp(`pkg=${PACKAGE}[\\s\\S]{0,2000}?category=transport|pkg=${PACKAGE}[\\s\\S]{0,4000}?MediaStyle`).test(notes), 'the playback notification is shown');
shell('cmd statusbar expand-notifications');
await sleep(1500);
screenshot('04-notification');
shell('cmd statusbar collapse');

// The page itself at the phone's size, after all that (it was hidden and shown again).
await page.screenshot({ path: join(out, '05-page.png') });
writeFileSync(join(out, 'dumpsys-media_session.txt'), shell('dumpsys media_session'));
await device.close();

if (failures.length) {
  console.log(`\nPyxee's session as the system sees it:\n${session()?.block ?? '(none)'}`);
  console.log(`\n${failures.length} check(s) failed: ${failures.join('; ')}`);
  process.exit(1);
}
console.log('\nAll emulator checks passed.');
