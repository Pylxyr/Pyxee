// Keep personal backgrounds out of settings sync, backups and diagnostics.
// Store only a resized, re-encoded image in this WebView's private database.
const LIMIT = 16 * 1024 * 1024;
const EDGE = 2560;
const DEFAULT_VISIBILITY = 20;

export async function prepareWallpaper(file: File): Promise<string> {
  if (!['image/jpeg', 'image/png', 'image/webp'].includes(file.type)) {
    throw new Error('Choose a JPEG, PNG or WebP image.');
  }
  if (file.size > LIMIT) throw new Error('Choose an image under 16 MB.');
  const image = await createImageBitmap(file).catch(() => null);
  if (!image) throw new Error('Could not open that image. Try another file.');
  try {
    const scale = Math.min(1, EDGE / Math.max(image.width, image.height));
    const canvas = document.createElement('canvas');
    canvas.width = Math.max(1, Math.round(image.width * scale));
    canvas.height = Math.max(1, Math.round(image.height * scale));
    const ctx = canvas.getContext('2d');
    if (!ctx) throw new Error('Cannot prepare this image.');
    ctx.drawImage(image, 0, 0, canvas.width, canvas.height);
    const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, 'image/webp', 0.88));
    if (!blob) throw new Error('Cannot prepare this image.');
    return await new Promise<string>((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(String(reader.result));
      reader.onerror = () => reject(new Error('Could not read the image.'));
      reader.readAsDataURL(blob);
    });
  } finally {
    image.close();
  }
}

function picture(value?: string | null | number): Promise<{ src: string | null; level: number }> {
  return new Promise((resolve, reject) => {
    const open = indexedDB.open('pyxee.wallpaper', 1);
    open.onupgradeneeded = () => open.result.createObjectStore('images');
    open.onerror = () => reject(open.error);
    open.onsuccess = () => {
      const db = open.result;
      try {
        const tx = db.transaction('images', value === undefined ? 'readonly' : 'readwrite');
        const store = tx.objectStore('images');
        const src = value === undefined ? store.get('current') : null;
        const level = value === undefined ? store.get('visibility') : null;
        if (value === null) store.clear();
        else if (typeof value === 'number') store.put(value, 'visibility');
        else if (typeof value === 'string') store.put(value, 'current');
        tx.onabort = () => reject(tx.error);
        tx.oncomplete = () => resolve({ src: src?.result ?? null, level: level?.result ?? DEFAULT_VISIBILITY });
      } catch (e) {
        reject(e);
      } finally {
        db.close();
      }
    };
  });
}

class Wallpaper {
  src = $state<string | null>(null);
  busy = $state(false);
  error = $state('');
  visibility = $state(DEFAULT_VISIBILITY);

  async load() {
    if (typeof indexedDB === 'undefined' || this.busy) return;
    this.busy = true;
    try {
      const { src, level } = await picture();
      if (typeof src === 'string' && /^data:image\/(webp|png);base64,[A-Za-z0-9+/]+=*$/.test(src)) {
        this.src = src;
        if (Number.isFinite(level) && level >= 5 && level <= 40) this.visibility = level;
      }
    } catch {
      this.error = 'Could not load the saved background on this device.';
    } finally {
      this.busy = false;
    }
  }

  async saveVisibility() {
    if (!this.src) return;
    try {
      await picture(this.visibility);
    } catch {
      this.error = 'The visibility change only applies to this session.';
    }
  }

  async change(file: File | null) {
    if (this.busy) return;
    this.busy = true;
    this.error = '';
    try {
      const next = file ? await prepareWallpaper(file) : null;
      await picture(next).catch(() => { throw new Error('Could not save the background. Check available storage.'); });
      this.src = next;
      if (!next) this.visibility = DEFAULT_VISIBILITY;
    } catch (e) {
      this.error = e instanceof Error ? e.message : 'Could not change the background.';
    } finally {
      this.busy = false;
    }
  }
}

export const wallpaper = new Wallpaper();
