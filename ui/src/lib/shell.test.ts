import { expect, it } from 'vitest';
import { MockBackend } from './mock';
import { shellSettings } from './shell.svelte';

it('ignores an old settings response after clearing Last.fm', async () => {
  const backend = new MockBackend();
  await shellSettings.init(backend);
  let finish!: () => void;
  const wait = new Promise<void>((resolve) => { finish = resolve; });
  backend.shellSet = async (settings) => {
    backend.shell = { ...settings };
    await wait;
    return settings;
  };
  const pending = shellSettings.update({ lastfmScrobbling: true });
  expect(await shellSettings.clearLastfm()).toBe(true);
  finish();
  await pending;
  expect(shellSettings.settings.lastfmScrobbling).toBe(false);
});
