import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { render } from '@testing-library/svelte';
import { flushSync } from 'svelte';
import VideoBackdrop from './VideoBackdrop.svelte';
import { backdropVideo, pickStream, resync } from '$lib/backdropvideo.svelte';
import { library } from '$lib/library.svelte';
import type { Backend } from '$lib/backend';
import type { VideoStreamDto } from '$lib/bindings/VideoStreamDto';
import { EMPTY_STATE, player } from '$lib/player.svelte';

const track = { key: 'k1', title: 'T', artist: 'A', durationMs: 60_000, thumbnail: null };
function playing(on: boolean, t = track) {
  player.state = {
    ...EMPTY_STATE,
    seq: 1,
    transport: on ? { state: 'playing', id: 1 } : { state: 'paused', id: 1, loaded: true },
    audible: 1,
    current: 1,
    queue: [{ id: 1, origin: 'user', track: t }],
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
  backdropVideo.setMaxHeight(1080);
  backdropVideo.reset();
});

const stream = (height: number, mime: string): VideoStreamDto => ({
  url: `https://r1.googlevideo.com/videoplayback?h=${height}&m=${encodeURIComponent(mime)}`,
  mime,
  width: Math.round((height * 16) / 9),
  height,
  fps: 30,
});

describe('choosing and following a music video', () => {
  it('shows the tallest stream this window can play', () => {
    const streams = [stream(2160, 'video/mp4; codecs="av01.0.12M.08"'), stream(1080, 'video/webm; codecs="vp9"'), stream(720, 'video/mp4; codecs="avc1.4d401f"')];
    expect(pickStream(streams, (m) => (m.includes('vp9') ? 'probably' : ''))?.height).toBe(1080);
    expect(pickStream(streams, (m) => (m.includes('avc1') ? 'maybe' : ''))?.height).toBe(720);
    expect(pickStream(streams, () => '')).toBeNull();
  });

  it('is put back to the song only when it has drifted more than a second, and not past its end', () => {
    expect(resync(10.4, 11, 200)).toBeNull();
    expect(resync(8, 11, 200)).toBe(11);
    expect(resync(14, 11, 200)).toBe(11);
    expect(resync(3, 210, 200)).toBeNull();
    expect(resync(3, 11, NaN)).toBe(11);
  });
});

describe('the music video from YouTube', () => {
  let asked: [string, number][];
  let answer: VideoStreamDto[];
  beforeEach(() => {
    asked = [];
    answer = [stream(1080, 'video/webm; codecs="vp9"'), stream(720, 'video/mp4; codecs="avc1.4d401f"')];
    const fake = {
      backdropVideoGet: async () => null,
      videoStreamsGet: async (key: string, h: number) => {
        asked.push([key, h]);
        return answer;
      },
    } as unknown as Backend;
    vi.spyOn(library, 'backend', 'get').mockReturnValue(fake);
    HTMLMediaElement.prototype.canPlayType = ((m: string) => (m.includes('avc1') ? 'maybe' : '')) as HTMLMediaElement['canPlayType'];
  });
  const settle = async () => {
    flushSync();
    await Promise.resolve();
    await Promise.resolve();
    flushSync();
  };

  it('is asked for only while a song plays and the window is visible, once per song, and plays muted without looping', async () => {
    backdropVideo.setMode('youtube');
    playing(false);
    const { container } = render(VideoBackdrop);
    await settle();
    expect(asked).toEqual([]);

    hidden = true;
    document.dispatchEvent(new Event('visibilitychange'));
    playing(true);
    await settle();
    expect(asked).toEqual([]);

    hidden = false;
    document.dispatchEvent(new Event('visibilitychange'));
    await settle();
    expect(asked).toEqual([['k1', 1080]]);
    const video = container.querySelector<HTMLVideoElement>('[data-testid="np-video"]')!;
    expect(video.getAttribute('src')).toBe(answer[1]!.url);
    expect(video.muted).toBe(true);
    expect(video.loop).toBe(false);

    playing(false);
    await settle();
    playing(true);
    await settle();
    expect(asked).toEqual([['k1', 1080]]);

    backdropVideo.setMaxHeight(2160);
    await settle();
    expect(asked).toEqual([['k1', 1080], ['k1', 2160]]);
  });

  it('is never asked for a song from your own folders, nor when it is off', async () => {
    backdropVideo.setMode('youtube');
    playing(true, { ...track, key: 'file:C:\Music\a.flac' });
    const { container } = render(VideoBackdrop);
    await settle();
    expect(asked).toEqual([]);
    expect(container.querySelector('video')).toBeNull();

    backdropVideo.setMode('off');
    playing(true);
    await settle();
    expect(asked).toEqual([]);
  });

  it('shows nothing when the song has no video this window can play', async () => {
    answer = [stream(1080, 'video/webm; codecs="vp9"')];
    backdropVideo.setMode('youtube');
    playing(true);
    const { container } = render(VideoBackdrop);
    await settle();
    expect(asked).toHaveLength(1);
    expect(container.querySelector('video')).toBeNull();
  });

  it('follows the song: put back to where the song is once it has its length', async () => {
    backdropVideo.setMode('youtube');
    playing(true);
    player.positionMs = 42_000;
    const { container } = render(VideoBackdrop);
    await settle();
    const video = container.querySelector<HTMLVideoElement>('[data-testid="np-video"]')!;
    let at = 0;
    Object.defineProperty(video, 'readyState', { configurable: true, get: () => 1 });
    Object.defineProperty(video, 'duration', { configurable: true, get: () => 200 });
    Object.defineProperty(video, 'currentTime', { configurable: true, get: () => at, set: (v: number) => (at = v) });
    video.dispatchEvent(new Event('loadedmetadata'));
    expect(at).toBeGreaterThanOrEqual(42);
    expect(at).toBeLessThan(43);

    at = 42.5;
    player.positionMs = 43_000;
    flushSync();
    expect(at).toBe(42.5);

    player.positionMs = 90_000;
    flushSync();
    expect(at).toBeGreaterThanOrEqual(90);
  });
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
