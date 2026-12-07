<script lang="ts">
  import { tune } from '$lib/tune.svelte';
  import {
    PITCH_LIMIT,
    PITCH_STEP,
    TEMPO_PRESETS,
    TEMPO_SLIDER_STEP,
    formatPitch,
    formatTempo,
    isNormal,
    pitchName,
    sliderToTempo,
    tempoName,
    tempoToSlider,
  } from '$lib/tune';
  import Button from './Button.svelte';
  import Segmented from './Segmented.svelte';

  const tempoPct = $derived(((tempoToSlider(tune.settings.tempo) + 1) / 2) * 100);
  const pitchPct = $derived(((tune.settings.pitch + PITCH_LIMIT) / (2 * PITCH_LIMIT)) * 100);
</script>

<section class="settings-section tune-section" aria-label="Tempo and pitch">
  <div class="look-group">
    <p class="look-label">Tempo</p>
    <p class="setting-hint">Plays the song faster or slower without changing its pitch. The time shown and the lyrics stay with the song.</p>
    <Segmented
      mode="toggle"
      label="Tempo"
      items={TEMPO_PRESETS.map((t) => ({ id: String(t), label: formatTempo(t) }))}
      value={String(tune.settings.tempo)}
      onselect={(id) => tune.update({ tempo: Number(id) }, true)}
    />
    <label class="tune-row">
      <span class="look-label">Speed</span>
      <input
        type="range"
        class="slider accent"
        min="-1"
        max="1"
        step={TEMPO_SLIDER_STEP}
        value={tempoToSlider(tune.settings.tempo)}
        style="--pct:{tempoPct}%"
        aria-label="Speed"
        aria-valuetext={tempoName(tune.settings.tempo)}
        oninput={(e) => tune.update({ tempo: sliderToTempo(e.currentTarget.valueAsNumber) }, false)}
        onchange={(e) => tune.update({ tempo: sliderToTempo(e.currentTarget.valueAsNumber) }, true)}
      />
      <span class="eq-db" aria-hidden="true">{formatTempo(tune.settings.tempo)}</span>
    </label>
  </div>
  <div class="look-group">
    <p class="look-label">Pitch</p>
    <p class="setting-hint">Raises or lowers the song in semitones without changing its speed.</p>
    <label class="tune-row">
      <span class="look-label">Semitones</span>
      <input
        type="range"
        class="slider accent"
        min={-PITCH_LIMIT}
        max={PITCH_LIMIT}
        step={PITCH_STEP}
        value={tune.settings.pitch}
        style="--pct:{pitchPct}%"
        aria-label="Pitch"
        aria-valuetext={pitchName(tune.settings.pitch)}
        oninput={(e) => tune.update({ pitch: e.currentTarget.valueAsNumber }, false)}
        onchange={(e) => tune.update({ pitch: e.currentTarget.valueAsNumber }, true)}
      />
      <span class="eq-db" aria-hidden="true">{formatPitch(tune.settings.pitch)}</span>
    </label>
  </div>
  {#if !isNormal(tune.settings)}
    <div class="mt-2 px-3"><Button onclick={() => tune.update({ tempo: 1000, pitch: 0 }, true)}>Back to normal</Button></div>
  {/if}
  {#if tune.error}<p class="accent-text px-3" role="alert">Could not change the tempo or pitch ({tune.error}).</p>{/if}
</section>
