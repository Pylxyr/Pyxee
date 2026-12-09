import type { Backend, Haptic } from './backend';
import { platform } from './platform.svelte';

/**
 * A short vibration when a gesture takes effect (a like, the player settling open, a swipe to the next song), as the
 * phone's own controls give one. Only on Android, where the system's touch-feedback setting decides whether it is felt;
 * a failure is not worth telling anyone about.
 */
let backend: Pick<Backend, 'haptic'> | null = null;

export function initHaptics(b: Pick<Backend, 'haptic'>): void {
  backend = b;
}

export function feel(kind: Haptic): void {
  if (platform.os !== 'android' || !backend) return;
  void backend.haptic(kind).catch(() => {});
}
