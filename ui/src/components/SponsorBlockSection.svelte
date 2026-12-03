<script lang="ts">
  import { sponsorBlock } from '$lib/sponsorblock.svelte';
  import { SPONSORBLOCK_CATEGORIES, SPONSORBLOCK_DEFAULT_API } from '$lib/sponsorblock';
  import Toggle from './Toggle.svelte';

  let server = $state('');
  $effect(() => {
    server = sponsorBlock.settings.apiUrl;
  });
</script>

<section class="settings-section" aria-label="SponsorBlock">
  <Toggle
    label="Skip the parts that are not the song (SponsorBlock)"
    hint="Steps over what listeners marked as talking, sponsor reads or subscribe reminders in a YouTube video. For each song the server is told four characters of a hash of the video id, never the id itself, and your IP address. Off by default."
    checked={sponsorBlock.settings.enabled}
    onchange={(on) => sponsorBlock.update({ enabled: on })}
  />
  {#if sponsorBlock.settings.enabled}
    <div class="look-group">
      <p class="look-label">Skip these</p>
      {#each SPONSORBLOCK_CATEGORIES as c (c.id)}
        <Toggle label={c.label} hint={c.hint} checked={sponsorBlock.settings.categories.includes(c.id)} onchange={(on) => sponsorBlock.toggleCategory(c.id, on)} />
      {/each}
    </div>
    <div class="look-group">
      <label class="setting-hint block px-3">
        Server
        <input
          class="field field-mono mt-1"
          type="url"
          aria-label="SponsorBlock server"
          placeholder={SPONSORBLOCK_DEFAULT_API}
          bind:value={server}
          onchange={() => sponsorBlock.update({ apiUrl: server.trim() })}
        />
        <span class="mt-1 block">Leave empty for the public server. A copy you host yourself must use https.</span>
      </label>
    </div>
  {/if}
  {#if sponsorBlock.error}<p class="accent-text px-3" role="alert">{sponsorBlock.error}</p>{/if}
  <p class="setting-hint px-3 pb-2">
    Segments come from the SponsorBlock project (sponsor.ajay.app) and are licensed CC BY-NC-SA 4.0. Skipping parts of music videos in a player follows YumaPlayer and ArchiveTune.
  </p>
</section>
