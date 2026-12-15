import { afterEach, describe, expect, it, vi } from 'vitest';
import { prepareWallpaper, wallpaper } from './wallpaper.svelte';
import { settingMatches } from './settingsfind';

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  wallpaper.src = null;
  wallpaper.error = '';
});

describe('local background', () => {
  it('finds the picker through settings search', () => {
    for (const term of ['wallpaper', 'background image', 'photo']) {
      expect(settingMatches('appearance', 'Appearance', '', term)).toBe(true);
    }
  });

  it('rejects SVG and large files before decoding', async () => {
    const decode = vi.fn();
    vi.stubGlobal('createImageBitmap', decode);
    await expect(prepareWallpaper(new File(['<svg/>'], 'photo.svg', { type: 'image/svg+xml' }))).rejects.toThrow('JPEG');
    const large = new File([], 'large.jpg', { type: 'image/jpeg' });
    Object.defineProperty(large, 'size', { value: 16 * 1024 ** 2 + 1 });
    await expect(prepareWallpaper(large)).rejects.toThrow('16 MB');
    expect(decode).not.toHaveBeenCalled();
  });

  it('keeps the previous picture when a selected file is corrupt', async () => {
    wallpaper.src = 'previous';
    vi.stubGlobal('createImageBitmap', vi.fn().mockRejectedValue(new Error('invalid')));
    await wallpaper.change(new File([], 'broken.png', { type: 'image/png' }));
    expect(wallpaper.error).toContain('Could not open');
    expect(wallpaper.src).toBe('previous');
    expect(wallpaper.busy).toBe(false);
  });

  it('resizes proportionally, stores only the canvas encoding and frees the bitmap', async () => {
    const image = { width: 4000, height: 2000, close: vi.fn() };
    vi.stubGlobal('createImageBitmap', vi.fn().mockResolvedValue(image));
    const drawImage = vi.fn();
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({ drawImage } as unknown as CanvasRenderingContext2D);
    vi.spyOn(HTMLCanvasElement.prototype, 'toBlob').mockImplementation((done) => done(new Blob(['test'], { type: 'image/webp' })));
    const result = await prepareWallpaper(new File(['original'], 'personal.jpg', { type: 'image/jpeg' }));
    expect(drawImage).toHaveBeenCalledWith(image, 0, 0, 2560, 1280);
    expect(result).toBe('data:image/webp;base64,dGVzdA==');
    expect(image.close).toHaveBeenCalledOnce();
  });
});
