<script lang="ts">
  import Thumb from './Thumb.svelte';

  /**
   * A release's or playlist's cover as a record sleeve: the record (grooves, the cover as its label) slides out from
   * behind it once when the page opens, the same record as Home's Vinyl card. A press on a cover elsewhere that opens
   * this page flies that cover here (`nav`: the `sleeve` view transition lands on `.sleeve-cover`).
   */
  let { src, seed, size = 168 }: { src: string | null; seed: string; size?: number } = $props();
</script>

<div class="sleeve" data-sleeve style:--sleeve="{size}px">
  {#key seed}
    <span class="hero-disc" aria-hidden="true">
      <span class="hero-disc-label"><Thumb {src} {seed} size={72} fill rounded="r-full" /></span>
    </span>
  {/key}
  <span class="sleeve-cover"><Thumb {src} {seed} size={size} fill rounded="r-sm" /></span>
</div>

<style>
  .sleeve {
    position: relative;
    flex: none;
    width: var(--sleeve);
    aspect-ratio: 1;
    margin-right: calc(var(--sleeve) * 0.42);
  }
  .sleeve .hero-disc {
    inset: 3%;
  }
  .sleeve-cover {
    position: relative;
    z-index: 1;
    display: block;
    width: 100%;
    height: 100%;
    border-radius: var(--r-sm);
    box-shadow: 0 16px 34px -16px rgb(0 0 0 / 0.55);
  }
  @media (max-width: 599px) {
    .sleeve {
      width: calc(var(--sleeve) * 0.62);
      margin-right: calc(var(--sleeve) * 0.26);
    }
  }
</style>
