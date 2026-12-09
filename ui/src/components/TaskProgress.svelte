<script lang="ts">
  /**
   * How far a long job of the library is (Refresh covers, matching an imported playlist): a bar filled to `done` of
   * `total`, with the count beside it. Before the first count arrives (`total` null) the bar runs without an end.
   * The same bar as an update's download (`.uprog` in app.css).
   */
  let { label, done = 0, total = null, testid, class: cls = '' }: {
    /** What is being done, as a sentence start: "Refreshing covers". */
    label: string;
    done?: number;
    total?: number | null;
    testid?: string;
    class?: string;
  } = $props();

  const known = $derived(total !== null && total > 0);
  const pct = $derived(known ? Math.min(100, Math.floor((done / total!) * 100)) : 0);
  const count = $derived(known ? `${Math.min(done, total!)} of ${total}` : '');
</script>

<div class="uprog {cls}" data-testid={testid}>
  <div class="uprog-head">
    <span class="uprog-label" role="status" aria-live="polite">{label}…</span>
    {#if known}<span class="uprog-pct nums">{count}</span>{/if}
  </div>
  <div
    class="uprog-track"
    class:indeterminate={!known}
    role="progressbar"
    aria-label={label}
    aria-valuemin="0"
    aria-valuemax={known ? total : 100}
    aria-valuenow={known ? Math.min(done, total!) : undefined}
    aria-valuetext={known ? `${label}: ${count}` : `${label}…`}
    style="--pct:{pct}%;--p:{pct / 100}"
  >
    <div class="uprog-fill"></div>
  </div>
</div>
