package dev.pyxee.app.ui.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MaterialShapes
import androidx.compose.material3.Slider
import androidx.compose.material3.toShape
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import dev.pyxee.app.settings.Colouring
import dev.pyxee.app.settings.EqPresets
import dev.pyxee.app.settings.LocalSettings
import dev.pyxee.app.settings.Look
import dev.pyxee.app.ui.common.LocalEngine
import dev.pyxee.app.ui.common.RoundIcon
import dev.pyxee.app.ui.common.press
import dev.pyxee.app.ui.common.screenPadding
import dev.pyxee.app.ui.shell.LocalNavigation
import dev.pyxee.app.ui.theme.Icons
import dev.pyxee.app.ui.theme.Oklch
import dev.pyxee.app.ui.theme.Pyxee
import dev.pyxee.engine.AudioCacheDto
import dev.pyxee.engine.EQ_BANDS_HZ
import dev.pyxee.engine.EQ_LIMIT_TENTHS
import dev.pyxee.engine.TEMPO_MAX
import dev.pyxee.engine.TEMPO_MIN
import dev.pyxee.engine.TEMPO_NORMAL
import kotlin.math.roundToInt
import kotlinx.coroutines.launch

/** Settings: how Pyxee looks, how it sounds, what it keeps. Every change takes effect at once and is kept. */
@Composable
fun SettingsScreen() {
  val room = Pyxee.room
  val s = LocalSettings.current
  val navigation = LocalNavigation.current
  LazyColumn(Modifier.fillMaxSize(), contentPadding = screenPadding(top = 4.dp)) {
    item(key = "top") {
      Column(Modifier.statusBarsPadding()) {
        Row(Modifier.padding(horizontal = 4.dp)) { RoundIcon(Icons.Back, "Back", onClick = { navigation.back() }) }
        Text("Settings", style = Pyxee.Type.screen, color = room.text, modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp))
      }
    }

    item(key = "look") { Section("Look") }
    item(key = "looks") {
      LazyRow(contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        items(Look.entries, key = { it.name }) { look -> LookCard(look, selected = s.look == look) { s.look = look } }
      }
    }
    item(key = "colour") {
      Column(Modifier.padding(horizontal = 20.dp, vertical = 12.dp)) {
        Text("Colour", style = Pyxee.Type.title, color = room.text)
        Row(Modifier.padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
          Colouring.entries.forEach { c -> Chip(c.title, s.colouring == c) { s.colouring = c } }
        }
        if (s.colouring == Colouring.Hue) {
          Box(
            Modifier.padding(top = 14.dp).fillMaxWidth().height(10.dp).clip(CircleShape).background(
              Brush.horizontalGradient((0..12).map { Oklch(0.72f, 0.14f, it * 30f).toColor() })
            )
          )
          Slider(s.hue, onValueChange = { s.hue = it }, valueRange = 0f..360f, colors = sliderColors())
        }
      }
    }
    item(key = "black") { Toggle("True black", "Black behind everything; saves power on OLED screens", s.trueBlack || s.look == Look.Ink, enabled = s.look != Look.Ink) { s.trueBlack = it } }
    item(key = "light") { Toggle("Light effects", "No glass or blur, a still seek line: smoother on older phones", s.lightEffects) { s.lightEffects = it } }
    item(key = "seek") { Toggle("Music in the seek line", "The line moves with the beat", s.reactiveSeek, enabled = !s.lightEffects) { s.reactiveSeek = it } }
    item(key = "lyrics") { Toggle("Lyrics", "Sung lines in Now Playing when a song has them", s.lyrics) { s.lyrics = it } }

    item(key = "sound") { Section("Sound") }
    item(key = "crossfade") {
      SliderRow("Crossfade", if (s.crossfade == 0) "Off" else "${s.crossfade} s", s.crossfade.toFloat(), 0f..12f, steps = 11) { s.crossfade = it.roundToInt() }
    }
    item(key = "automix") { Toggle("Automix", "Joins songs that suit it like a DJ would: gapless, beat-matched or over the outro", s.automix) { s.automix = it } }
    item(key = "leveling") { Toggle("Even loudness", "Every song at about the same volume", s.leveling) { s.leveling = it } }
    if (s.leveling) item(key = "target") {
      SliderRow("Loudness", "${s.levelTarget.roundToInt()} LUFS", s.levelTarget, -20f..-8f, steps = 11) { s.levelTarget = it.roundToInt().toFloat() }
    }
    item(key = "speed") {
      SliderRow("Speed", "%.2f×".format(s.tempo / 1000f), s.tempo.toFloat(), TEMPO_MIN.toFloat()..TEMPO_MAX.toFloat(), steps = 29) { s.tempo = (it / 50f).roundToInt() * 50 }
    }
    item(key = "pitch") {
      val semis = (s.pitch / 100f).roundToInt()
      SliderRow("Pitch", if (semis == 0) "Normal" else "%+d semitones".format(semis), semis.toFloat(), -12f..12f, steps = 23) { s.pitch = it.roundToInt() * 100 }
    }
    if (s.tempo != TEMPO_NORMAL || s.pitch != 0) item(key = "tuneReset") {
      Row(Modifier.padding(horizontal = 20.dp)) { Chip("Normal speed and pitch", false) { s.tempo = TEMPO_NORMAL; s.pitch = 0 } }
    }
    item(key = "eq") { Toggle("Equalizer", null, s.eqOn) { s.eqOn = it } }
    if (s.eqOn) item(key = "eqBands") { Equalizer() }

    item(key = "data") { Section("Data") }
    item(key = "metered") { Toggle("Fetch ahead on mobile data", "The next song loads before it plays, on mobile data too", s.fetchAheadOnMobile) { s.fetchAheadOnMobile = it } }
    item(key = "cache") { KeptSongs() }

    item(key = "about") { Section("About") }
    item(key = "version") {
      val context = LocalContext.current
      val version = remember { runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }.getOrNull() ?: "" }
      Text(
        "Pyxee $version · GPL-3.0-only\nNo account, no tracking. Music from YouTube Music; lyrics from LRCLIB.",
        style = Pyxee.Type.body,
        color = room.textDim,
        modifier = Modifier.padding(horizontal = 20.dp, vertical = 6.dp),
      )
    }
  }
}

@Composable
private fun Section(title: String) {
  Text(
    title,
    style = Pyxee.Type.section,
    color = Pyxee.room.accent,
    modifier = Modifier.padding(start = 20.dp, end = 20.dp, top = 28.dp, bottom = 6.dp),
  )
}

/** A look, drawn as a tiny Now Playing in its style, so the choice is seen rather than read. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun LookCard(look: Look, selected: Boolean, onClick: () -> Unit) {
  val room = Pyxee.room
  val shape = RoundedCornerShape(22.dp)
  Column(
    Modifier.width(150.dp)
      .clip(shape)
      .border(if (selected) 2.dp else 1.dp, if (selected) room.accent else room.line, shape)
      .background(if (look == Look.Ink) Color.Black else room.surface)
      .press(label = look.title, onClick = onClick)
      .padding(12.dp)
  ) {
    Box(Modifier.fillMaxWidth().height(110.dp), contentAlignment = Alignment.Center) {
      val art = Brush.linearGradient(listOf(room.accent, room.glow, room.raised))
      when (look) {
        Look.Glass ->
          Box(Modifier.fillMaxSize().clip(RoundedCornerShape(14.dp)).background(art)) {
            Box(
              Modifier.align(Alignment.BottomCenter).padding(8.dp).fillMaxWidth().height(26.dp).clip(CircleShape)
                .background(Color.White.copy(alpha = 0.22f)).border(1.dp, Color.White.copy(alpha = 0.45f), CircleShape)
            )
          }
        Look.Bloom ->
          Box(Modifier.size(92.dp).clip(MaterialShapes.Cookie9Sided.toShape()).background(art))
        Look.Vinyl ->
          Box(Modifier.size(96.dp).clip(CircleShape).background(Color(0xFF111111)).border(2.dp, room.accent, CircleShape), contentAlignment = Alignment.Center) {
            Box(Modifier.size(44.dp).clip(CircleShape).background(art))
          }
        Look.Ink -> Box(Modifier.size(84.dp).border(1.dp, room.line).padding(10.dp).background(art))
      }
    }
    Spacer(Modifier.height(10.dp))
    Text(look.title, style = Pyxee.Type.title, color = room.text)
    Text(look.line, style = Pyxee.Type.small, color = room.textDim, minLines = 2, maxLines = 2)
  }
}


@Composable
private fun Chip(text: String, selected: Boolean, onClick: () -> Unit) {
  val room = Pyxee.room
  Text(
    text,
    style = Pyxee.Type.label,
    color = if (selected) room.onAccent else room.text,
    modifier =
      Modifier.clip(CircleShape)
        .background(if (selected) room.accent else room.raised)
        .press(label = text, onClick = onClick)
        .padding(horizontal = 14.dp, vertical = 9.dp),
  )
}

@Composable
private fun Toggle(title: String, line: String?, on: Boolean, enabled: Boolean = true, onChange: (Boolean) -> Unit) {
  val room = Pyxee.room
  Row(
    Modifier.fillMaxWidth().press(label = title) { if (enabled) onChange(!on) }.padding(horizontal = 20.dp, vertical = 12.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    Column(Modifier.weight(1f)) {
      Text(title, style = Pyxee.Type.title, color = if (enabled) room.text else room.textDim)
      if (line != null) Text(line, style = Pyxee.Type.small, color = room.textDim)
    }
    Spacer(Modifier.width(12.dp))
    Switch(
      on,
      onCheckedChange = onChange,
      enabled = enabled,
      colors = SwitchDefaults.colors(checkedTrackColor = room.accent, checkedThumbColor = room.onAccent, uncheckedTrackColor = room.raised, uncheckedBorderColor = room.line),
    )
  }
}

@Composable
private fun sliderColors() =
  SliderDefaults.colors(thumbColor = Pyxee.room.accent, activeTrackColor = Pyxee.room.accent, inactiveTrackColor = Pyxee.room.raised)

@Composable
private fun SliderRow(title: String, value: String, at: Float, range: ClosedFloatingPointRange<Float>, steps: Int, onChange: (Float) -> Unit) {
  val room = Pyxee.room
  Column(Modifier.padding(horizontal = 20.dp, vertical = 6.dp)) {
    Row {
      Text(title, style = Pyxee.Type.title, color = room.text, modifier = Modifier.weight(1f))
      Text(value, style = Pyxee.Type.time, color = room.accent)
    }
    Slider(at, onValueChange = onChange, valueRange = range, steps = steps, colors = sliderColors())
  }
}

@Composable
private fun Equalizer() {
  val s = LocalSettings.current
  val room = Pyxee.room
  val gains = s.eqGains
  Column(Modifier.padding(horizontal = 20.dp)) {
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(bottom = 8.dp)) {
      EqPresets.take(4).forEach { p -> Chip(p.name, gains == p.gains) { s.eqGains = p.gains } }
    }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(bottom = 8.dp)) {
      EqPresets.drop(4).forEach { p -> Chip(p.name, gains == p.gains) { s.eqGains = p.gains } }
    }
    EQ_BANDS_HZ.forEachIndexed { i, hz ->
      val label = if (hz >= 1000) "${(hz / 1000).let { if (it % 1.0 == 0.0) it.toInt().toString() else it.toString() }}k" else hz.roundToInt().toString()
      Row(verticalAlignment = Alignment.CenterVertically) {
        Text(label, style = Pyxee.Type.time, color = room.textDim, modifier = Modifier.width(40.dp))
        Slider(
          gains[i] / 10f,
          onValueChange = { v -> s.eqGains = gains.toMutableList().also { it[i] = (v * 10).roundToInt() } },
          valueRange = -EQ_LIMIT_TENTHS / 10f..EQ_LIMIT_TENTHS / 10f,
          colors = sliderColors(),
          modifier = Modifier.weight(1f),
        )
        Text("%+.0f".format(gains[i] / 10f), style = Pyxee.Type.time, color = room.text, modifier = Modifier.width(36.dp))
      }
    }
    SliderRow("Preamp", "%+.1f dB".format(s.eqPreamp / 10f), s.eqPreamp / 10f, -12f..12f, steps = 0) { s.eqPreamp = (it * 10).roundToInt() }
  }
}

private val cacheLimits = listOf(0L, 512L, 1024L, 2048L, 4096L, 8192L)

/** Songs kept on the phone because they played: how much room they take, how much they may, and emptying it. */
@Composable
private fun KeptSongs() {
  val engine = LocalEngine.current
  val room = Pyxee.room
  val scope = rememberCoroutineScope()
  var saveFailed by remember { mutableStateOf(false) }
  var cache by remember { mutableStateOf<AudioCacheDto?>(null) }
  LaunchedEffect(Unit) {
    while (true) {
      cache = runCatching { engine.audioCache() }.getOrNull() ?: cache
      kotlinx.coroutines.delay(30_000)
    }
  }
  val c = cache ?: return
  Column(Modifier.padding(horizontal = 20.dp, vertical = 12.dp)) {
    if (c.requestStatus.isNotBlank()) Text(c.requestStatus, style = Pyxee.Type.body, color = room.textDim)
    Text("Songs kept on this phone", style = Pyxee.Type.title, color = room.text)
    Text("${c.songs} songs, ${c.usedMb} MB", style = Pyxee.Type.small, color = room.textDim)
    LazyRow(Modifier.padding(top = 10.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
      items(cacheLimits) { mb ->
        val text = when { mb == 0L -> "Keep none"; mb < 1024 -> "$mb MB"; else -> "${mb / 1024} GB" }
        Chip(text, c.limitMb == mb) {
          scope.launch {
            try {
              cache = engine.audioCacheSetLimit(mb)
              saveFailed = false
            } catch (e: kotlinx.coroutines.CancellationException) {
              throw e
            } catch (_: Exception) {
              saveFailed = true
            }
          }
        }
      }
    }
    if (saveFailed) Text("Could not save the limit. Try again.", style = Pyxee.Type.small, color = room.text)
    if (c.songs > 0) Row(Modifier.padding(top = 10.dp)) {
      Chip("Remove kept songs", false) { scope.launch { cache = runCatching { engine.audioCacheClear() }.getOrNull() ?: cache } }
    }
  }
}
