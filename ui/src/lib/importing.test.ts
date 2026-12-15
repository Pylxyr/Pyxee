import { expect, it, vi } from 'vitest';
import { importing } from './importing.svelte';
import { library } from './library.svelte';
import { MockBackend } from './mock';
import { snackbar } from './snackbar.svelte';

it('stops matching and retries the missing rows on the same playlist', async () => {
  const backend = new MockBackend();
  await library.init(backend);
  const cancel = vi.spyOn(backend, 'importCancel');
  const made = { id: 42, name: 'Mix', songs: 1, skipped: 2, stopped: 'Stopped', retryable: true };
  const retry = vi.spyOn(backend, 'importRetry').mockResolvedValue({
    ...made, songs: 2, stopped: null, skipped: 0, retryable: false,
  });
  await importing.run(async () => {
    backend.emitImportProgress({ done: 1, total: 3 });
    expect(importing.progress?.done).toBe(1);
    await importing.cancel();
    expect(cancel).toHaveBeenCalledOnce();
  });
  expect(importing.progress).toBeNull();
  importing.announce(made, 'Stopped');
  const notice = snackbar.items[0];
  if (!notice) throw new Error('Missing retry action');
  expect(notice.action?.label).toBe('Retry missed');
  snackbar.act(notice.id);
  await vi.waitFor(() => expect(importing.running).toBe(false));
  expect(retry).toHaveBeenCalledWith(42);
  const result = snackbar.items[0];
  if (!result) throw new Error('Missing retry result');
  expect(result.action).toBeUndefined();
  expect(result.message).toContain('0 remaining');
  snackbar.dismiss(result.id);
});
