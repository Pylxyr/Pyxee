import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { render } from '@testing-library/svelte';
import { flushSync } from 'svelte';
import VideoBackdrop from './VideoBackdrop.svelte';
import { backdropVideo } from '$lib/backdropvideo.svelte';
import { EMPTY_STATE, player } from '$lib/player.svelte';

const track = { key: 'k1', title: 'T', artist: 'A', durationMs: 60_000, thumbnail: null };
function playing(on: boolean) {
  player.state = {
    ...EMPTY_STATE,
    seq: 1,
    transport: on ? { state: 'playing', id: 1 } : { state: 'paused', id: 1, loaded: true },
    audible: 1,
    current: 1,
    queue: [{ id: 1, origin: 'user', track }],
  };
}
let play: ReturnType<typeof vi.fn>;
let pause: ReturnType<typeof vi.fn>;
let hidden = false;

beforeEach(() => {
  play = vi.fn(async () => {});
  pause = vi.fn();
  HTMLMediaElement.prototype.play = play as unknown as HTMLMediaElement['play'];
  HTMLMediaElement.prototype.pause = pause as unknown as HTMLMediaElement['pause'];
  hidden = false;
  vi.spyOn(document, 'visibilityState', 'get').mockImplementation(() => (hidden ? 'hidden' : 'visible'));
  backdropVideo.reset();
});
afterEach(() => {
  vi.restoreAllMocks();
  player.state = EMPTY_STATE;
  backdropVideo.setMode('off');
  backdropVideo.reset();
});

describe('the video behind Now Playing', () => {
  it('is not there when it is off or no video was chosen', () => {
    backdropVideo.file = { name: 'loop.mp4', url: 'http://pyxeevideo.localhost/video?v=1' };
    playing(true);
    const { container } = render(VideoBackdrop);
    flushSync();
    expect(container.querySelector('video')).toBeNull();
  });

  it('plays muted and looping only while a song plays and the window is visible, and holds still otherwise', () => {
    backdropVideo.file = { name: 'loop.mp4', url: 'http://pyxeevideo.localhost/video?v=1' };
    backdropVideo.setMode('file');
    playing(true);
    const { container } = render(VideoBackdrop);
    flushSync();
    const video = container.querySelector<HTMLVideoElement>('[data-testid="np-video"]')!;
    expect(video.muted).toBe(true);
    expect(video.loop).toBe(true);
    expect(video.getAttribute('aria-hidden')).toBe('true');
    expect(video.hasAttribute('data-running')).toBe(true);
    expect(play).toHaveBeenCalled();

    playing(false);
    flushSync();
    expect(video.hasAttribute('data-running')).toBe(false);
    expect(pause).toHaveBeenCalled();

    playing(true);
    flushSync();
    expect(video.hasAttribute('data-running')).toBe(true);
    hidden = true;
    document.dispatchEvent(new Event('visibilitychange'));
    flushSync();
    expect(video.hasAttribute('data-running')).toBe(false);
  });

  it('leaves out a video that cannot be played', () => {
    backdropVideo.file = { name: 'broken.mp4', url: 'http://pyxeevideo.localhost/video?v=2' };
    backdropVideo.setMode('file');
    playing(true);
    const { container } = render(VideoBackdrop);
    flushSync();
    container.querySelector('video')!.dispatchEvent(new Event('error'));
    flushSync();
    expect(container.querySelector('video')).toBeNull();
  });
});
