<script lang="ts">
  import { library } from '$lib/library.svelte';
  import { snackbar } from '$lib/snackbar.svelte';
  import { messageOf } from '$lib/backend';
  import { count } from '$lib/format';
  import { feel } from '$lib/haptics';
  import type { BackupSummaryDto } from '$lib/bindings/BackupSummaryDto';
  import Button from './Button.svelte';
  import Sheet from './Sheet.svelte';

  /**
   * Settings > Library: a backup of the whole library to one file, and a restore from one. A restore first says what the
   * backup holds and asks; the library it replaces can be put back with Undo (and a copy is kept in the data folder).
   */
  let busy = $state<'backup' | 'pick' | 'restore' | null>(null);
  let chosen = $state<BackupSummaryDto | null>(null);

  const day = (ms: number) => new Intl.DateTimeFormat(undefined, { dateStyle: 'long', timeStyle: 'short' }).format(ms);
  /** "Pyxee library 2026-12-10", in the listener's own date. */
  function fileName(now = new Date()): string {
    const p = (n: number) => String(n).padStart(2, '0');
    return `Pyxee library ${now.getFullYear()}-${p(now.getMonth() + 1)}-${p(now.getDate())}`;
  }
  /** What a backup holds, in a sentence's middle: "3 likes, 2 playlists (40 songs), 1 saved album or playlist and 120 plays". */
  function holds(s: BackupSummaryDto): string {
    const parts = [
      count(s.likes, 'like'),
      `${count(s.playlists, 'playlist')}${s.playlists > 0 ? ` (${count(s.playlistSongs, 'song')})` : ''}`,
      ...(s.savedReleases > 0 ? [count(s.savedReleases, 'saved album or playlist', 'saved albums and playlists')] : []),
      count(s.plays, 'play'),
    ];
    return `${parts.slice(0, -1).join(', ')} and ${parts.at(-1)}`;
  }

  async function backUp() {
    busy = 'backup';
    try {
      const note = await library.backend!.libraryBackup(fileName());
      if (note) {
        feel('confirm');
        snackbar.push(note);
      }
    } catch (e) {
      snackbar.push(messageOf(e));
    } finally {
      busy = null;
    }
  }

  async function pick() {
    busy = 'pick';
    try {
      chosen = await library.backend!.libraryRestorePick();
    } catch (e) {
      snackbar.push(messageOf(e));
    } finally {
      busy = null;
    }
  }

  function cancel() {
    chosen = null;
    void library.backend?.libraryRestoreCancel().catch(() => {});
  }

  async function restore() {
    const b = library.backend!;
    busy = 'restore';
    try {
      await b.libraryRestoreApply();
      chosen = null;
      feel('confirm');
      snackbar.push('Your library was restored from the backup', { action: { label: 'Undo', run: () => void b.libraryRestoreUndo().catch((e) => snackbar.push(messageOf(e))) } });
    } catch (e) {
      snackbar.push(messageOf(e));
    } finally {
      busy = null;
    }
  }
</script>

<section class="settings-section" aria-label="Library">
  <div class="px-3">
    <p class="t-strong">Back up your library</p>
    <p class="setting-hint mt-1">
      Saves your likes, playlists, saved albums and playlists and listening history to one file. Keep it somewhere safe, or
      use it to bring your library to another computer or phone. Songs on this device stay where they are: a backup names
      them, it does not copy them.
    </p>
    <div class="mt-2">
      <Button size="sm" onclick={backUp} disabled={busy !== null} aria-busy={busy === 'backup'}>{busy === 'backup' ? 'Backing up…' : 'Back up…'}</Button>
    </div>
  </div>
  <div class="mt-4 px-3">
    <p class="t-strong">Restore from a backup</p>
    <p class="setting-hint mt-1">Replaces your library with the one in a backup file. Pyxee says what the backup holds and asks before anything changes.</p>
    <div class="mt-2">
      <Button size="sm" onclick={pick} disabled={busy !== null} aria-busy={busy === 'pick'}>Restore…</Button>
    </div>
  </div>
</section>

<Sheet open={chosen !== null} title="Restore this backup?" onclose={cancel}>
  {#if chosen}
    <div class="px-1">
      <p>Made on {day(chosen.madeAt)}, it holds {holds(chosen)}.</p>
      <p class="setting-hint mt-2">
        Your likes, playlists, saved albums and history as they are now will be replaced by these. You can undo it right
        after, and a copy of your library as it is now is kept in Pyxee's data folder (library-before-restore.json).
      </p>
      <div class="mt-4 flex justify-end gap-2">
        <Button onclick={cancel}>Cancel</Button>
        <Button variant="primary" onclick={restore} disabled={busy === 'restore'} aria-busy={busy === 'restore'}>{busy === 'restore' ? 'Restoring…' : 'Restore'}</Button>
      </div>
    </div>
  {/if}
</Sheet>
