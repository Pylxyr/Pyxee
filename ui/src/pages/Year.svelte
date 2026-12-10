<script lang="ts">
  import { library } from '$lib/library.svelte';
  import { nav } from '$lib/nav.svelte';
  import { player } from '$lib/player.svelte';
  import { goToAlbum, goToArtist } from '$lib/actions';
  import { count, formatSpan } from '$lib/format';
  import { Loaded } from '$lib/loaded.svelte';
  import { reveal } from '$lib/motion';
  import { usePageTint } from '$lib/pagetint.svelte';
  import type { ReviewDto } from '$lib/bindings/ReviewDto';
  import Button from '../components/Button.svelte';
  import EmptyState from '../components/EmptyState.svelte';
  import Icon from '../components/Icon.svelte';
  import IconButton from '../components/IconButton.svelte';
  import PageHeader from '../components/PageHeader.svelte';
  import ScrollPage from '../components/ScrollPage.svelte';
  import SectionHead from '../components/SectionHead.svelte';
  import Skeleton from '../components/Skeleton.svelte';
  import Thumb from '../components/Thumb.svelte';
  import TrackList from '../components/TrackList.svelte';
  import TrackRow from '../components/TrackRow.svelte';

  // "Your year in music": what the history on this device says about one year. Nothing is sent anywhere. The year and
  // its months are the listener's own (local time), so the page gives the library the bounds of each month.
  const thisYear = new Date().getFullYear();
  const year = $derived(nav.year ?? thisYear);
  const bounds = (y: number) => Array.from({ length: 13 }, (_, m) => new Date(y, m, 1).getTime());

  const source = new Loaded<ReviewDto>();
  const review = $derived(source.data);
  let shownYear: number | null = null;
  $effect(() => {
    void library.revision;
    const b = library.backend;
    const y = year;
    if (!b || !library.ready) return;
    if (shownYear !== y) {
      shownYear = y;
      source.reset();
    }
    void source.load(() => b.reviewGet(bounds(y)));
  });
  usePageTint(() => review?.topSongs[0]?.track.thumbnail ?? null);

  // Years before the first play the history holds have nothing to show.
  const firstYear = $derived(review?.firstPlay != null ? Math.min(new Date(review.firstPlay).getFullYear(), thisYear) : thisYear);
  const go = (y: number) => (nav.year = y);

  const month = new Intl.DateTimeFormat(undefined, { month: 'long' });
  const monthShort = new Intl.DateTimeFormat(undefined, { month: 'narrow' });
  const months = $derived(
    (review?.stretches ?? []).map((s, i) => {
      const at = new Date(year, i, 1);
      return { ...s, name: month.format(at), short: monthShort.format(at) };
    }),
  );
  const peak = $derived(Math.max(0, ...months.map((m) => m.listenedMs)));
  const peakIndex = $derived(months.findIndex((m) => m.listenedMs === peak && peak > 0));
  /** Listening time as said in the chart's labels: hours once there are some, minutes before that. */
  const span = (ms: number) => formatSpan(ms) || 'nothing';

  const topTracks = $derived(review?.topSongs.map((s) => s.track) ?? []);
  function playTop() {
    if (topTracks.length) player.playTracks(topTracks);
  }
</script>

<ScrollPage>
  {#snippet header()}
    <PageHeader title="Your {year} in music" meta="Worked out on this device from your listening history.">
      {#snippet actions()}
        <IconButton icon="back" label="The year before" disabled={year <= firstYear} onclick={() => go(year - 1)} />
        <span class="year-now nums" aria-live="polite">{year}</span>
        <IconButton icon="forward" label="The year after" disabled={year >= thisYear} onclick={() => go(year + 1)} />
        <Button variant="primary" disabled={topTracks.length === 0} onclick={playTop}><Icon name="play" size={16} fill />Play your top songs</Button>
      {/snippet}
    </PageHeader>
  {/snippet}

  {#if source.error && !review}
    <div class="notice" role="alert">
      <p class="t-strong">Your year could not be worked out.</p>
      <p class="muted mt-1">{source.error}</p>
    </div>
  {:else if !review}
    <Skeleton rows={8} />
  {:else if review.plays === 0}
    <EmptyState icon="music" title="Nothing played in {year}" text="Songs you listen to for a while are counted here, on this device." />
  {:else}
    <div class="year" data-testid="year-review">
      <dl class="year-stats">
        <div><dt>Listened</dt><dd class="nums">about {formatSpan(review.listenedMs) || 'a minute'}</dd></div>
        <div><dt>Plays</dt><dd class="nums">{review.plays.toLocaleString()}</dd></div>
        <div><dt>Different songs</dt><dd class="nums">{review.songs.toLocaleString()}</dd></div>
      </dl>

      <SectionHead>Time listened each month</SectionHead>
      <!-- One series, so one colour and no legend; each month says its own figures on hover and to a screen reader, and the
           table under the chart gives them all to everyone. -->
      <ol class="months" aria-label="Time listened each month in {year}">
        {#each months as m, i (i)}
          <li class="month" aria-label="{m.name}: {span(m.listenedMs)}, {count(m.plays, 'play')}">
            {#if i === peakIndex}<span class="month-peak nums" aria-hidden="true">{span(m.listenedMs)}</span>{/if}
            <span class="month-bar" style:--h={peak ? m.listenedMs / peak : 0} aria-hidden="true"></span>
            <span class="month-name" aria-hidden="true">{m.short}</span>
            <span class="month-tip" role="tooltip" aria-hidden="true"><b>{m.name}</b> {span(m.listenedMs)} · {count(m.plays, 'play')}</span>
          </li>
        {/each}
      </ol>
      <details class="year-table">
        <summary>Show as a table</summary>
        <table>
          <caption class="sr-only">Time listened and plays each month in {year}</caption>
          <thead><tr><th scope="col">Month</th><th scope="col">Time listened</th><th scope="col">Plays</th></tr></thead>
          <tbody>
            {#each months as m, i (i)}
              <tr><th scope="row">{m.name}</th><td class="nums">{formatSpan(m.listenedMs) || '–'}</td><td class="nums">{m.plays.toLocaleString()}</td></tr>
            {/each}
          </tbody>
        </table>
      </details>
      <p class="muted year-note">Each play counts as the whole song.</p>

      <SectionHead count={review.topSongs.length}>Top songs</SectionHead>
      <TrackList label="Your top songs of {year}">
        {#each review.topSongs as s, i (s.track.key)}
          <TrackRow track={s.track} index={i} stamp={count(s.plays, 'play')} spoken={count(s.plays, 'play')} onplay={() => player.playTracks(topTracks, i)} />
        {/each}
      </TrackList>

      {#if review.topArtists.length}
        <SectionHead>Top artists</SectionHead>
        <ul class="cover-grid" aria-label="Your top artists of {year}">
          {#each review.topArtists as a (a.name)}
            <li use:reveal>
              <button class="cover-tile" onclick={() => void goToArtist(a.name)}>
                <span class="cover-art block"><Thumb src={a.track.thumbnail} seed={`artist:${a.name}`} size={160} fill rounded="r-full" /></span>
                <span class="trow-title mt-2 block" dir="auto">{a.name}</span>
                <span class="trow-artist block nums">{count(a.plays, 'play')}</span>
              </button>
            </li>
          {/each}
        </ul>
      {/if}

      {#if review.topAlbums.length}
        <SectionHead>Top albums</SectionHead>
        <ul class="cover-grid" aria-label="Your top albums of {year}">
          {#each review.topAlbums as a (`${a.name}\u001f${a.track.key}`)}
            <li use:reveal>
              <!-- An album of files is on this device only: there is no release to open. -->
              <button class="cover-tile" disabled={a.track.key.startsWith('file:')} onclick={() => void goToAlbum(a.track)}>
                <span class="cover-art block"><Thumb src={a.track.thumbnail} seed={`album:${a.name}`} size={160} fill rounded="r-sm" /></span>
                <span class="trow-title mt-2 block" dir="auto">{a.name}</span>
                <span class="trow-artist block nums" dir="auto">{a.track.artist} · {count(a.plays, 'play')}</span>
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  {/if}
</ScrollPage>

<style>
  .year-now {
    min-width: 3.5em;
    text-align: center;
    font-weight: 600;
  }
  /* Play counts stand where a row's number would ("18 plays"): the column is made wide enough for them, as in History. */
  .year {
    --trow-idx: 72px;
  }
  .year-stats {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 12px;
    margin-bottom: 24px;
  }
  .year-stats > div {
    padding: 14px 16px;
    border-radius: var(--r-md);
    background: var(--surface-2);
  }
  .year-stats dt {
    font-size: 12px;
    color: var(--muted);
  }
  .year-stats dd {
    margin-top: 2px;
    font-size: 24px;
    font-weight: 600;
  }
  /* The chart: bars rise from one baseline, their tops rounded 4px; the whole column is the hit target. */
  .months {
    display: grid;
    grid-template-columns: repeat(12, minmax(0, 1fr));
    gap: 2px;
    height: 180px;
    padding-top: 22px;
    border-bottom: 1px solid var(--line);
    margin-bottom: 26px;
  }
  .month {
    position: relative;
    display: flex;
    flex-direction: column;
    justify-content: flex-end;
    align-items: center;
    outline: none;
  }
  .month-bar {
    width: min(100%, 28px);
    height: calc(var(--h) * 100%);
    border-radius: 4px 4px 0 0;
    background: var(--accent);
  }
  .month-name {
    position: absolute;
    bottom: -20px;
    font-size: 12px;
    color: var(--muted);
  }
  .month-peak {
    position: absolute;
    top: -20px;
    font-size: 12px;
    white-space: nowrap;
    color: var(--fg);
  }
  .month-tip {
    position: absolute;
    bottom: calc(100% + 6px);
    z-index: 2;
    padding: 6px 10px;
    border-radius: var(--r-sm);
    background: var(--solid-2);
    color: var(--fg);
    font-size: 12px;
    white-space: nowrap;
    box-shadow: 0 6px 18px -8px rgb(0 0 0 / 0.45);
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--dur-fast) var(--ease-out);
  }
  .month:first-child .month-tip {
    left: 0;
  }
  .month:last-child .month-tip {
    right: 0;
  }
  .month:hover .month-tip {
    opacity: 1;
  }
  .month:hover .month-bar {
    background: color-mix(in oklab, var(--accent) 80%, var(--fg));
  }
  @media (max-width: 599px) {
    .year-stats {
      gap: 8px;
    }
    .year-stats > div {
      padding: 10px 12px;
    }
    .year-stats dd {
      font-size: 18px;
    }
  }
  .year-table {
    margin-bottom: 8px;
    font-size: 13px;
  }
  .year-table summary {
    cursor: pointer;
    color: var(--muted);
  }
  .year-table table {
    margin-top: 8px;
    border-collapse: collapse;
  }
  .year-table th,
  .year-table td {
    padding: 4px 16px 4px 0;
    text-align: start;
    font-weight: 400;
  }
  .year-table thead th {
    color: var(--muted);
  }
  .year-note {
    font-size: 12px;
    margin: 0 0 20px;
  }
</style>
