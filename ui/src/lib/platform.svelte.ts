import type { Backend } from './backend';

export type Os = 'windows' | 'linux' | 'android' | 'other';

/** The system named by a browser user-agent string. WebView2 says Windows, WebKitGTK says Linux, Android's WebView Android. */
export function guessOs(userAgent: string): Os {
  if (/windows/i.test(userAgent)) return 'windows';
  if (/android/i.test(userAgent)) return 'android';
  if (/linux|x11|bsd/i.test(userAgent)) return 'linux';
  return 'other';
}

function initialOs(): Os {
  return typeof navigator === 'undefined' ? 'windows' : guessOs(navigator.userAgent);
}

/**
 * The system the app runs on. Starts as the web view's own guess (so a Linux window never flashes Windows wording
 * before the backend has answered) and is replaced by what the backend says.
 */
export const platform = $state<{ os: Os }>({ os: initialOs() });

/** The system on the root element (`data-os`), for the rules only a phone needs (app.css, "The phone"). */
function markRoot(os: Os) {
  if (typeof document !== 'undefined') document.documentElement.dataset.os = os;
}
markRoot(platform.os);

export async function initPlatform(backend: Backend): Promise<void> {
  try {
    const os = await backend.platform();
    platform.os = os === 'windows' || os === 'linux' || os === 'android' ? os : 'other';
    markRoot(platform.os);
  } catch {
    // Keep the guess.
  }
}

/** Pyxee on a phone: no tray, no windows of its own, the system's media controls and pickers. */
export function isPhone(): boolean {
  return platform.os === 'android';
}

/** What the listener calls the device Pyxee runs on, for "the songs on this PC". */
export function thisDevice(): string {
  return isPhone() ? 'this phone' : 'this PC';
}
