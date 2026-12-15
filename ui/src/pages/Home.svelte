<script lang="ts">
  import { library } from '$lib/library.svelte';
  import { nav } from '$lib/nav.svelte';
  import { openTrackMenu } from '$lib/menu';
  import { recentMenu } from '$lib/actions';
  import { player } from '$lib/player.svelte';
  import { playPick, playWithRelated } from '$lib/radio';
  import { isLocalKey } from '$lib/keys';
  import { shuffled } from '$lib/shuffle';
  import { Loaded } from '$lib/loaded.svelte';
  import { heroTones } from '$lib/color';
  import { coverColorsOf } from '$lib/covercolors.svelte';
  import { artistOf, titleOf, formatTime } from '$lib/format';
  import { look } from '$lib/look.svelte';
  import { wallpaper } from '$lib/wallpaper.svelte';
  import type { HomeDto } from '$lib/bindings/HomeDto';
  import type { TrackDto } from '$lib/bindings/TrackDto';
  import Backdrop from '../components/Backdrop.svelte';
  import Button from '../components/Button.svelte';

  import Icon from '../components/Icon.svelte';
  import PageHeader from '../components/PageHeader.svelte';
  import ScrollPage from '../components/ScrollPage.svelte';
  import SectionHead from '../components/SectionHead.svelte';
  import Skeleton from '../components/Skeleton.svelte';
  import Thumb from '../components/Thumb.svelte';
  import RankChart from '../components/RankChart.svelte';
  import { usePageTint } from '$lib/pagetint.svelte';
  import Wash from '../components/Wash.svelte';
  import TrackList from '../components/TrackList.svelte';
  import { featured } from '$lib/featured.svelte';
  import { dayKey, type Featured } from '$lib/featured';
  import { artistLine, buildMixes, type Mix } from '$lib/mixes';
  import type { PlaylistCoverDto } from '$lib/bindings/PlaylistCoverDto';
  import { network } from '$lib/network.svelte';
  import { snackbar } from '$lib/snackbar.svelte';
  import { messageOf, toSearchError } from '$lib/backend';

  // A greeting for the time of day (the hour is read once, when the page opens).
  const hour = new Date().getHours();
  const greeting = hour < 5 ? 'Still up?' : hour < 12 ? 'Good morning' : hour < 18 ? 'Good afternoon' : 'Good evening';

  // Quick picks and recents come from what you play and like; they refresh as the library changes. A late answer
  // never replaces a newer one, and a failed read keeps what is shown (with nothing shown yet, the page is just empty).
  const source = new Loaded<HomeDto>();
  const home = $derived<HomeDto | null>(source.data ?? (source.error ? { quickPicks: [], recent: [], likedCount: 0 } : null));
  $effect(() => {
    void library.revision;
    const b = library.backend;
    if (b) void source.load(() => b.homeGet());
  });

  const hasLibrary = $derived(home !== null && (home.quickPicks.length > 0 || home.recent.length > 0));
  // The card at the top follows what is playing right now, the moment it changes. "Resume" is only offered when the
  // song is paused (including the one restored when the app starts); while it plays the button pauses it. With nothing
  // loaded it falls back to the last song in the history, which "Play" starts from the beginning.
  type Hero = { track: TrackDto; label: string; action: 'pause' | 'resume' | 'retry' | 'replay' };
  const hero = $derived.by((): Hero | null => {
    const state = player.state.transport.state;
    const now = player.shown;
    if (now && state !== 'idle') {
      if (state === 'playing' || state === 'loading' || state === 'stalled') return { track: now.track, label: 'Now playing', action: 'pause' };
      if (state === 'failed') return { track: now.track, label: "Couldn't play this song", action: 'retry' };
      return { track: now.track, label: 'Pick up where you left off', action: 'resume' };
    }
    const last = home?.recent[0];
    return last ? { track: last, label: 'Last played', action: 'replay' } : null;
  });
  // The feature card's looks other than the blur are painted in the cover's colours. They are read only for those looks.
  const heroColors = coverColorsOf(() => (wallpaper.src || ['blur', 'plain'].includes(look.value.hero) ? null : (hero?.track.thumbnail ?? null)));
  const heroStyle = $derived.by(() => {
    const t = heroColors.value ? heroTones(heroColors.value) : null;
    return t ? `--hero-a: ${t.a}; --hero-b: ${t.b}; --hero-c: ${t.c}` : undefined;
  });
  const HERO_BUTTON = {
    pause: { text: 'Pause', icon: 'pause' },
    resume: { text: 'Resume', icon: 'play' },
    replay: { text: 'Play', icon: 'play' },
    retry: { text: 'Try again', icon: null },
  } as const;
  function heroClick(h: Hero) {
    if (h.action === 'replay') void playPick(home!.recent, 0);
    else if (h.action === 'retry') void player.retry();
    else void player.toggle();
  }
  // "Surprise me" is a radio from a random song of yours. The radios of the artists you come back to are Explore's (Tune in).
  // A file on this PC has no radio, so with nothing but files it plays all of them in a random order instead.
  function surprise() {
    const pool = [...(home?.quickPicks ?? []), ...(home?.recent ?? [])];
    const seeds = pool.filter((t) => !isLocalKey(t.key));
    const pick = seeds[Math.floor(Math.random() * seeds.length)];
    if (pick) void playWithRelated(pick);
    else if (pool.length > 0) void player.playTracks(shuffled([...new Map(pool.map((t) => [t.key, t])).values()]), 0);
  }
  // "Recently played": the songs you played last, as a shelf of covers, without the song the top card is already showing (a
  // second copy right below it says nothing). The whole history is one click away in Library > History.
  const RECENT_ROWS = 18;
  // The table shows the first few; See all opens the whole history.
  const RECENT_TABLE = 6;
  const earlier = $derived((home?.recent ?? []).filter((t) => t.key !== hero?.track.key));
  const recentRows = $derived(earlier.slice(0, RECENT_ROWS));
  // "On repeat": what you play most and like, as a numbered chart, minus what the shelf above and the top card show.
  const FAVOURITES = 10;
  const favourites = $derived.by(() => {
    const shown = new Set(recentRows.map((t) => t.key));
    if (hero) shown.add(hero.track.key);
    return (home?.quickPicks ?? []).filter((t) => !shown.has(t.key)).slice(0, FAVOURITES);
  });
  // The top of the page takes a tint from the cover of the song in the top card (the one colour on the page that is not the
  // accent); it is a custom property on the root that the page's background reads, and it is removed when Home goes away.
  usePageTint(() => hero?.track.thumbnail ?? null);
  // The mix of the songs you come back to most (when there are enough of them).
  const mix = $derived((home?.quickPicks ?? []).slice(0, 50));
  const hasMix = $derived(mix.length >= 4);
  function playMix(shuffle: boolean) {
    if (shuffle !== player.state.shuffle) player.toggleShuffle();
    void player.playTracks(mix, 0);
  }
  const heroLiked = $derived(hero ? library.isLiked(hero.track.key) : false);

  // Today's featured playlists, from the genres you play (worked out on this PC: see lib/featured.ts). Read when Home is
  // shown and the PC is online; the genre pages are read at most once a day, the history (on this PC) each time.
  $effect(() => {
    void library.revision;
    const b = library.backend;
    // Only once you have listened to something: before that there is nothing to match and the demo songs show instead.
    if (!b || !hasLibrary) return;
    if (network.online) void featured.refresh(b);
    else featured.readListening(b);
  });
  // Only playlists of a genre you play: a genre that matches nothing of yours is not featured.
  const picks = $derived.by(() => {
    void featured.pages;
    void featured.history;
    return featured.picks(player.shown?.track.artist ?? null).filter((f) => f.matched);
  });
  // "Your mixes": the artists you play, each with those you play alongside them, from the history on this PC (lib/mixes.ts).
  const mixes = $derived(buildMixes(featured.history, featured.liked, Date.now(), dayKey(new Date())));

  // The banner: what plays (or the last song), your mix, then the first few of today's playlists. It turns only when you
  // turn it (the arrows, the dots, or the arrow keys on them): nothing rotates by itself.
  type Slide = { kind: 'now'; key: string; title: string } | { kind: 'mix'; key: string; title: string } | { kind: 'playlist'; key: string; title: string; f: Featured };
  const BANNER_PLAYLISTS = 4;
  const slides = $derived<Slide[]>([
    ...(hero ? [{ kind: 'now' as const, key: 'now', title: titleOf(hero.track) }] : []),
    ...(hasMix ? [{ kind: 'mix' as const, key: 'mix', title: 'Your mix' }] : []),
    ...picks.slice(0, BANNER_PLAYLISTS).map((f) => ({ kind: 'playlist' as const, key: f.playlist.id, title: f.playlist.title, f })),
  ]);
  let at = $state(0);
  let dir = $state<1 | -1>(1);
  const index = $derived(slides.length ? Math.min(at, slides.length - 1) : 0);
  const slide = $derived(slides[index]);
  function turn(to: number) {
    const n = slides.length;
    if (n < 2) return;
    const next = ((to % n) + n) % n;
    dir = to > index ? 1 : -1;
    at = next;
  }
  function onDotKey(e: KeyboardEvent) {
    if (e.key !== 'ArrowRight' && e.key !== 'ArrowLeft') return;
    e.preventDefault();
    turn(index + (e.key === 'ArrowRight' ? 1 : -1));
    const dots = (e.currentTarget as HTMLElement).parentElement;
    queueMicrotask(() => dots?.querySelector<HTMLElement>('[aria-current="true"]')?.focus());
  }

  function playOwnMix(m: Mix) {
    if (player.state.shuffle) player.toggleShuffle(); // the mix is already in today's order
    void player.playTracks(m.tracks, 0);
  }
  // A playlist plays once its songs are read (one request).
  let opening = $state<string | null>(null);
  async function playPlaylist(p: PlaylistCoverDto, shuffle = false) {
    const backend = library.backend;
    if (!backend || opening) return;
    opening = p.id;
    try {
      const tracks = await backend.playlistTracksGet(p.id);
      if (tracks.length === 0) snackbar.push(`${p.title} has nothing to play right now`);
      else {
        if (shuffle !== player.state.shuffle) player.toggleShuffle();
        player.playTracks(tracks, 0);
      }
    } catch (e) {
      snackbar.push(toSearchError(e).message || messageOf(e));
    } finally {
      opening = null;
    }
  }

  function seeHistory() {
    nav.libraryTab = 'history';
    nav.go('library');
  }
  const demo = $derived(!hasLibrary && player.catalog && player.catalog.length > 0 ? player.catalog : null);
</script>

{#snippet bannerBack(src: string | null, seed: string)}
  {#if !wallpaper.src && look.value.hero !== 'plain'}<Backdrop class="hero-bg" {src} {seed} />{/if}
{/snippet}

<ScrollPage>
  {#snippet header()}
    <PageHeader title={greeting} quiet>
      {#snippet actions()}
        {#if home && hasLibrary}
          <div class="home-shortcuts">
            {#if home.likedCount > 0}
              <Button variant="quiet" size="sm" aria-label="Liked songs, {home.likedCount}" title="Liked songs" data-tile="liked" onclick={() => { nav.libraryTab = 'liked'; nav.go('library'); }}>
                <Icon name="heart" size={16} fill /><span>Liked songs</span><span class="hero-count nums">{home.likedCount}</span>
              </Button>
            {/if}
            <Button variant="quiet" size="sm" aria-label="Surprise me" title="Surprise me" data-tile="surprise" onclick={surprise}><Icon name="shuffle" size={16} /><span>Surprise me</span></Button>
          </div>
        {/if}
      {/snippet}
    </PageHeader>
  {/snippet}

  {#if home === null}
    <SectionHead>Recently played</SectionHead>
    <Skeleton rows={8} />
  {:else if hasLibrary}
    <div class="home-body shelves">
    <div class="listening-start">
    {#if slide}
      <section class="banner" aria-roledescription="carousel" aria-label="Featured">
        {#key slide.key}
          <div
            class="hero banner-slide"
            data-hero={look.value.hero}
            data-kind={slide.kind}
            data-dir={dir}
            data-testid={slide.kind === 'now' ? 'resume' : undefined}
            role="group"
            aria-roledescription="slide"
            aria-label="{index + 1} of {slides.length}: {slide.title}"
            oncontextmenu={(e) => slide.kind === 'now' && hero && openTrackMenu(hero.track, { event: e, opener: e.currentTarget.querySelector<HTMLElement>('button') })}
          >
            {#if slide.kind === 'now' && hero}
              {@const button = HERO_BUTTON[hero.action]}
              {#if look.value.hero === 'blur'}{@render bannerBack(hero.track.thumbnail, hero.track.key)}{/if}
              {#if !wallpaper.src && (look.value.hero === 'aurora' || look.value.hero === 'gradient' || look.value.hero === 'vinyl')}
                <Wash id="{look.value.hero}|{heroStyle ?? ''}" look={look.value.hero} class="hero-wash" style={heroStyle} />
              {/if}
              <div class="hero-main">
                <p class="banner-kicker">{hero.label}</p>
                <p class="t-title hero-title" dir="auto" title={titleOf(hero.track)}>{titleOf(hero.track)}</p>
                <p class="hero-artist"><span class="truncate" dir="auto">{artistOf(hero.track)}</span>
                  {#if hero.track.durationMs}<span class="song-length nums">{formatTime(hero.track.durationMs)}</span>{/if}
                </p>
                <div class="hero-actions">
                  <Button variant="primary" aria-label="{button.text} {titleOf(hero.track)}" onclick={() => heroClick(hero)}>
                    {#if button.icon}<Icon name={button.icon} size={16} fill={button.icon === 'play'} />{/if}{button.text}
                  </Button>
                  <Button class="hero-save" aria-pressed={heroLiked} data-saved={heroLiked} onclick={() => library.toggleLike(hero.track)}>
                    <Icon name="heart" size={16} fill={heroLiked} />{heroLiked ? 'Saved' : 'Save'}
                  </Button>

                  <Button class="hero-more" aria-label="More about {titleOf(hero.track)}" onclick={(e) => openTrackMenu(hero.track, { button: e.currentTarget })}><Icon name="more" size={18} /></Button>
                </div>
              </div>
              <div class="hero-stage">
                {#if player.shown?.track.key === hero.track.key}
                  <button class="sleeve-open" aria-label="View {titleOf(hero.track)} in Now Playing" onclick={() => nav.openNowPlaying()}>
                    <Icon name="expand" size={22} />
                  </button>
                {/if}
                {#if look.value.hero === 'vinyl'}
                  {#key hero.track.key}
                    <span class="hero-disc" data-spinning={hero.action === 'pause' && player.isPlaying ? '' : undefined} aria-hidden="true">
                      <span class="hero-disc-label"><Thumb src={hero.track.thumbnail} seed={hero.track.key} size={72} fill rounded="r-full" /></span>
                    </span>
                  {/key}
                {/if}
                <div class="hero-art"><Thumb src={hero.track.thumbnail} seed={hero.track.key} size={280} fill rounded="r-sm" /></div>
              </div>
            {:else if slide.kind === 'mix'}
              {@render bannerBack(mix[0]?.thumbnail ?? null, mix[0]?.key ?? 'mix')}
              <div class="hero-main">
                <p class="banner-kicker">Featured mix</p>
                <p class="t-title hero-title">Your mix</p>
                <p class="hero-artist truncate nums">{mix.length} songs you play most and like</p>
                <div class="hero-actions">
                  <Button variant="primary" aria-label="Play your mix" onclick={() => playMix(false)}><Icon name="play" size={16} fill />Play mix</Button>
                  <Button aria-label="Shuffle your mix" onclick={() => playMix(true)}><Icon name="shuffle" size={16} />Shuffle</Button>

                </div>
              </div>
              <div class="hero-stage">
                <div class="hero-art hero-mosaic" aria-hidden="true">
                  {#each mix.slice(0, 4) as t (t.key)}<Thumb src={t.thumbnail} seed={t.key} size={140} fill rounded="r-sm" />{/each}
                </div>
              </div>
            {:else if slide.kind === 'playlist'}
              {@const p = slide.f.playlist}
              {@render bannerBack(p.thumbnail, p.id)}
              <div class="hero-main">
                <p class="banner-kicker">Featured playlist · {slide.f.reason}</p>
                <p class="t-title hero-title" dir="auto">{p.title}</p>
                {#if p.subtitle}<p class="hero-artist truncate" dir="auto">{p.subtitle}</p>{/if}
                <div class="hero-actions">
                  <Button variant="primary" aria-label="Play {p.title}" aria-busy={opening === p.id} disabled={opening !== null} onclick={() => playPlaylist(p)}><Icon name="play" size={16} fill />Play now</Button>
                  <Button class="hero-more" aria-label="Shuffle {p.title}" disabled={opening !== null} onclick={() => playPlaylist(p, true)}><Icon name="shuffle" size={18} /></Button>
                </div>
              </div>
              <div class="hero-stage">
                <div class="hero-art"><Thumb src={p.thumbnail} seed={p.id} size={280} fill rounded="r-sm" /></div>
              </div>
            {/if}
          </div>
        {/key}
        {#if slides.length > 1}
          <button class="banner-turn banner-prev" aria-label="Previous feature" onclick={() => turn(index - 1)}><Icon name="back" size={20} /></button>
          <button class="banner-turn banner-next" aria-label="Next feature" onclick={() => turn(index + 1)}><Icon name="forward" size={20} /></button>
          <div class="banner-dots" role="group" aria-label="Features">
            {#each slides as s, i (s.key)}
              <button class="banner-dot" aria-label="Show {s.title}" aria-current={i === index ? 'true' : undefined} onkeydown={onDotKey} onclick={() => turn(i)}></button>
            {/each}
          </div>
        {/if}
      </section>
    {/if}
    {#if recentRows.length > 0}
      <section class="min-w-0 recent-plays">
        <SectionHead>
          Recently played
          {#snippet actions()}
            <Button variant="quiet" size="sm" class="qa-history" onclick={seeHistory}>See all</Button>
            <Button size="sm" aria-label="Play recently played songs again" onclick={() => void player.playTracks(recentRows, 0)}>Play recent</Button>
          {/snippet}
        </SectionHead>
        <TrackList numbered={false} head={false} label="Recently played" extras={recentMenu} tracks={recentRows.slice(0, RECENT_TABLE)} onplay={(i) => void playPick(recentRows, i)} />
      </section>
    {/if}
    </div>
    <div class:short-shelves={mixes.length > 0 && mixes.length <= 2 && favourites.length > 0}>
    {#if mixes.length > 0}
      <section class="min-w-0">
        <SectionHead>Your mixes</SectionHead>
        <ul class="cover-grid daily-grid" aria-label="Your mixes">
          {#each mixes as m, i (m.id)}
            {@const covers = [...new Map(m.tracks.filter((x) => x.thumbnail).map((x) => [x.thumbnail, x])).values()].slice(0, 4)}
            <li>
              <button class="daily-tile" aria-label="Play {m.lead} Mix: {artistLine(m.artists)}" onclick={() => playOwnMix(m)} oncontextmenu={(e) => openTrackMenu(m.tracks[0]!, { event: e })}>
                <span class="daily-art" data-count={covers.length >= 4 ? 4 : 1}>
                  {#each covers.length >= 4 ? covers : m.tracks.slice(0, 1) as c (c.key)}
                    <Thumb src={c.thumbnail} seed={c.key} size={160} rounded="" fill />
                  {/each}
                  <span class="daily-band" aria-hidden="true">
                    <span class="daily-num nums">{String(i + 1).padStart(2, '0')}</span>

                  </span>
                  <span class="daily-play" aria-hidden="true"><Icon name="play" size={18} fill /></span>
                </span>
                <span class="daily-name" dir="auto" title="{m.lead} Mix">{m.lead} Mix</span>
                <span class="daily-artists" dir="auto">{artistLine(m.artists)}</span>
                <span class="daily-count nums">{m.tracks.length} songs</span>
              </button>
            </li>
          {/each}
        </ul>
      </section>
    {/if}
    {#if favourites.length > 0}
      <section class="min-w-0 repeat-table">
        <SectionHead>
          On repeat
          {#snippet actions()}
            <Button size="sm" aria-label="Play on repeat" onclick={() => void player.playTracks(favourites, 0)}>Play all</Button>
          {/snippet}
        </SectionHead>
        <!-- A chart: the songs you come back to most, numbered, two columns when the page is wide enough. -->
        <RankChart label="On repeat" tracks={favourites} onplay={(i) => void playPick(favourites, i)} />
      </section>
    {/if}
    </div>
    </div>
  {:else}
    <div class="home-body">
      <section class="banner" aria-label="Start listening">
        <div class="hero first-listen" data-hero={look.value.hero}>
          <div class="hero-main">
            <p class="banner-kicker">Start listening</p>
            <h2 class="t-title hero-title">Find your first song</h2>
            <div class="hero-actions">
              <Button variant="primary" onclick={() => document.querySelector<HTMLInputElement>('input[data-search-input]')?.focus()}><Icon name="search" size={16} />Search music</Button>
              <Button onclick={() => nav.go('explore')}>Browse music<Icon name="forward" size={16} /></Button>
            </div>
          </div>
          {#if look.value.hero === 'vinyl'}
            <div class="hero-stage first-record" aria-hidden="true">
              <span class="hero-disc"><span class="hero-disc-label"></span></span>
            </div>
          {/if}
        </div>
      </section>
      {#if demo}
        <SectionHead count={demo.length}>Demo songs</SectionHead>
        <p class="muted mb-2">Demo tracks with simulated playback. Real picks appear here as you listen and like songs.</p>
        <TrackList label="Demo tracks" tracks={demo} onplay={(i) => player.playTracks(demo, i)} />
      {:else}
        <p class="muted">Songs you play and like will appear here.</p>
      {/if}
    </div>
  {/if}
</ScrollPage>
