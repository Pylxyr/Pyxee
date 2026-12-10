package dev.pyxee.app.ui.theme

import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import dev.pyxee.app.settings.Colouring
import androidx.compose.ui.graphics.Color
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.sin

/**
 * The app's colours, all built from one seed: the playing cover's most telling colour (see [Room.seedOf]). Dark
 * only: covers read best on dark, and a light room is a second design, not a setting (DESIGN-ANDROID.md).
 */
@Immutable
data class Room(
  /** The deepest colour: behind everything. */
  val background: Color,
  /** Cards, the dock, rows that stand out. */
  val surface: Color,
  /** What sits on a surface and must stand out again: the search field, a selected chip. */
  val raised: Color,
  /** Buttons, the seek line, the selected destination. */
  val accent: Color,
  /** Text and icons on [accent]. */
  val onAccent: Color,
  val text: Color,
  /** Second lines: the artist under a title, counts, times. */
  val textDim: Color,
  /** Hairlines and the unplayed part of the seek line. */
  val line: Color,
  /** The seed's hue and chroma, for the gradients that fade a cover into the room. */
  val glow: Color,
) {
  companion object {
    /** Graphite with a warm light: the room when nothing plays or a cover has no colour. */
    val Default = from(Oklch(0.62f, 0.035f, 55f))

    /**
     * Builds the room from a seed. The seed gives the hue; how colourful the room is follows the seed's chroma but
     * stays within bounds (a neon cover gives a rich room, not a garish one; a grey cover a nearly neutral one). Text
     * and accent are then pushed in lightness until they reach their contrast against what they sit on.
     */
    fun from(seed: Oklch, black: Boolean = false): Room {
      val h = seed.h
      val c = seed.c
      // A seed with no colour at all (greyscale) gives a room with none: no tint at the seed's arbitrary hue.
      val tint = if (c < 0.005f) 0f else (c * 0.45f).coerceIn(0.008f, 0.05f)
      // True black: the background is off on an OLED screen; surfaces stay just above it, so cards still read.
      val background = if (black) Color.Black else Oklch(0.16f, tint * 0.8f, h).toColor()
      val surface = Oklch(if (black) 0.19f else 0.215f, tint, h).toColor()
      val raised = Oklch(if (black) 0.25f else 0.27f, tint * 1.1f, h).toColor()
      val accentChroma = if (c < 0.005f) 0f else if (c < 0.03f) 0.03f else c.coerceIn(0.09f, 0.16f)
      val accent = lighten(Oklch(0.74f, accentChroma, h), against = surface, ratio = 4.5f)
      val onAccent = Oklch(0.17f, tint, h).toColor()
      val text = lighten(Oklch(0.95f, tint * 0.25f, h), against = raised, ratio = 7f)
      val textDim = lighten(Oklch(0.74f, tint * 0.6f, h), against = surface, ratio = 4.5f)
      val line = Oklch(0.36f, tint * 1.2f, h).toColor()
      val glow = Oklch(0.42f, if (c < 0.005f) 0f else (c * 0.9f).coerceIn(0.02f, 0.14f), h).toColor()
      return Room(background, surface, raised, accent, onAccent, text, textDim, line, glow)
    }

    private fun lighten(start: Oklch, against: Color, ratio: Float): Color {
      var l = start.l
      var color = start.copy(l = l).toColor()
      while (contrast(color, against) < ratio && l < 0.99f) {
        l += 0.01f
        color = start.copy(l = l).toColor()
      }
      return color
    }

    /**
     * The cover's most telling colour, from its pixels (ARGB, a small copy of the cover is enough: 48 x 48). Pixels
     * are grouped by hue; a group's weight is how many pixels it has times how colourful they are, so a small vivid
     * patch beats a large dull one, as the eye judges it. Near-black, near-white and grey pixels count only towards
     * "how colourful is this cover at all": a grey cover gives a grey seed, at the hue of what colour it has.
     */
    fun seedOf(pixels: IntArray): Oklch {
      val bins = 24
      val weight = FloatArray(bins)
      val sinSum = FloatArray(bins)
      val cosSum = FloatArray(bins)
      val chromaSum = FloatArray(bins)
      val lightSum = FloatArray(bins)
      val count = IntArray(bins)
      var greyX = 0f
      var greyY = 0f
      var counted = 0
      for (p in pixels) {
        if ((p ushr 24) < 128) continue
        val r = Oklch.decode(((p shr 16) and 0xFF) / 255f)
        val g = Oklch.decode(((p shr 8) and 0xFF) / 255f)
        val b = Oklch.decode((p and 0xFF) / 255f)
        val o = Oklch.fromLinear(r, g, b)
        counted++
        val rad = Math.toRadians(o.h.toDouble())
        greyX += (cos(rad) * o.c).toFloat()
        greyY += (sin(rad) * o.c).toFloat()
        if (o.c < 0.04f || o.l < 0.18f || o.l > 0.96f) continue
        val i = ((o.h / 360f) * bins).toInt().coerceIn(0, bins - 1)
        val w = o.c * o.c
        weight[i] += w
        sinSum[i] += (sin(rad) * w).toFloat()
        cosSum[i] += (cos(rad) * w).toFloat()
        chromaSum[i] += o.c
        lightSum[i] += o.l
        count[i]++
      }
      if (counted == 0) return Oklch(0.6f, 0.02f, 55f)
      // A hue group and its two neighbours together, so a colour on a bin's edge is not split in two.
      var best = -1
      var bestWeight = 0f
      for (i in 0 until bins) {
        val w = weight[i] + 0.5f * (weight[(i + 1) % bins] + weight[(i + bins - 1) % bins])
        if (w > bestWeight) {
          bestWeight = w
          best = i
        }
      }
      // Too little colour (under ~3% of the pixels being clearly coloured): the cover is grey, black or white.
      if (best < 0 || count[best] < counted * 0.03f) {
        val hue = Math.toDegrees(atan2(greyY, greyX).toDouble()).toFloat().let { if (it < 0) it + 360f else it }
        return Oklch(0.6f, 0.02f, hue)
      }
      val hue = Math.toDegrees(atan2(sinSum[best], cosSum[best]).toDouble()).toFloat().let { if (it < 0) it + 360f else it }
      return Oklch(lightSum[best] / count[best], chromaSum[best] / count[best], hue)
    }
  }
}

/**
 * How the listener wants rooms coloured (Settings): from each cover, from one hue whatever plays, or in greys; on
 * black or on the room's own darkest tone. Every room is made through [room].
 */
@Immutable
data class RoomStyle(val colouring: Colouring = Colouring.Cover, val hue: Float = 280f, val black: Boolean = false) {
  /** The room for a cover's [seed] (null: nothing plays, or the cover is not in yet). */
  fun room(seed: Oklch?): Room =
    when (colouring) {
      Colouring.Cover -> if (seed == null && !black) Room.Default else Room.from(seed ?: DefaultSeed, black)
      Colouring.Hue -> Room.from(Oklch(0.68f, 0.13f, hue), black)
      Colouring.Mono -> Room.from(Oklch(0.6f, 0f, 0f), black)
    }

  companion object {
    val DefaultSeed = Oklch(0.62f, 0.035f, 55f)
  }
}

val LocalRoomStyle = staticCompositionLocalOf { RoomStyle() }
