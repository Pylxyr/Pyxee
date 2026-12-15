package dev.pyxee.app.ui.player

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.runtime.withFrameNanos
import dev.pyxee.app.ui.common.LocalEngine
import kotlinx.coroutines.delay

/**
 * The music's movement, for the screen to move with: [low] (bass, kick), [mid] and [high] (cymbals, breath), each 0-1,
 * rising at once and falling back slowly, each measured against the song's own recent peak so a quiet ballad moves
 * as much as a loud one. [beat] jumps to 1 on a kick and fades. Read them while drawing or laying out, never while
 * composing: they change every frame.
 */
@Stable
class Pulse {
  private val lowState = mutableFloatStateOf(0f)
  private val midState = mutableFloatStateOf(0f)
  private val highState = mutableFloatStateOf(0f)
  private val beatState = mutableFloatStateOf(0f)
  val low: Float get() = lowState.floatValue
  val mid: Float get() = midState.floatValue
  val high: Float get() = highState.floatValue
  val beat: Float get() = beatState.floatValue

  private val peak = floatArrayOf(0.05f, 0.05f, 0.02f)
  private var lowAverage = 0f

  internal fun feed(raw: List<Float>) {
    val states = arrayOf(lowState, midState, highState)
    for (i in 0..2) {
      val x = raw.getOrElse(i) { 0f }
      // The reference falls slowly (about 4 s to half), so the scale follows the song, not one loud moment.
      peak[i] = maxOf(x, peak[i] * 0.997f, if (i == 2) 0.01f else 0.03f)
      val target = (x / peak[i]).coerceIn(0f, 1f)
      val now = states[i].floatValue
      states[i].floatValue = if (target > now) now + (target - now) * 0.65f else now + (target - now) * 0.12f
    }
    // A beat: the bass jumping well over its own recent average.
    val l = raw.getOrElse(0) { 0f } / peak[0]
    beatState.floatValue = if (l > lowAverage * 1.35f + 0.12f && beatState.floatValue < 0.5f) 1f else beatState.floatValue * 0.88f
    lowAverage += (l - lowAverage) * 0.08f
  }

  internal fun rest() {
    for (s in arrayOf(lowState, midState, highState, beatState)) s.floatValue *= 0.9f
  }
}

/** The pulse of what plays, provided by the player layer. */
val LocalPulse = staticCompositionLocalOf { Pulse() }

/** A [Pulse] that follows the speakers frame by frame while [active] (something plays and the screen shows it). */
@Composable
fun rememberPulse(active: Boolean): Pulse {
  val engine = LocalEngine.current
  val pulse = remember { Pulse() }
  LaunchedEffect(active) {
    if (!active) {
      repeat(40) { withFrameNanos {}; pulse.rest() }
      return@LaunchedEffect
    }
    while (true) {
      val raw = runCatching { engine.levels() }.getOrNull()
      withFrameNanos {}
      if (raw == null) { pulse.rest(); delay(250) } else pulse.feed(raw)
    }
  }
  return pulse
}
