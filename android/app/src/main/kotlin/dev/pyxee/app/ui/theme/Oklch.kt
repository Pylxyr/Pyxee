package dev.pyxee.app.ui.theme

import androidx.compose.ui.graphics.Color
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.cbrt
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.pow
import kotlin.math.sin

/**
 * A colour in OKLCH: lightness 0..1, chroma (0 is grey; vivid sRGB colours reach about 0.3), hue in degrees. Equal
 * steps of lightness look equal, and a hue keeps its look when lightness or chroma change, which is what building a
 * whole scheme from one cover colour needs (HSL's lightness does not: its yellow at 50% is far brighter than its blue).
 */
data class Oklch(val l: Float, val c: Float, val h: Float) {
  /** The sRGB colour, with chroma reduced (keeping lightness and hue) until it fits sRGB. */
  fun toColor(alpha: Float = 1f): Color {
    var lo = 0f
    var hi = c
    if (inGamut(l, hi, h)) lo = hi
    else
      repeat(18) {
        val mid = (lo + hi) / 2
        if (inGamut(l, mid, h)) lo = mid else hi = mid
      }
    val (r, g, b) = toLinear(l, lo, h)
    return Color(encode(r), encode(g), encode(b), alpha)
  }

  companion object {
    fun of(color: Color): Oklch = fromLinear(decode(color.red), decode(color.green), decode(color.blue))

    fun fromLinear(r: Float, g: Float, b: Float): Oklch {
      val l = cbrt(0.4122214708f * r + 0.5363325363f * g + 0.0514459929f * b)
      val m = cbrt(0.2119034982f * r + 0.6806995451f * g + 0.1073969566f * b)
      val s = cbrt(0.0883024619f * r + 0.2817188376f * g + 0.6299787005f * b)
      val ll = 0.2104542553f * l + 0.7936177850f * m - 0.0040720468f * s
      val a = 1.9779984951f * l - 2.4285922050f * m + 0.4505937099f * s
      val bb = 0.0259040371f * l + 0.7827717662f * m - 0.8086757660f * s
      val hue = Math.toDegrees(atan2(bb, a).toDouble()).toFloat()
      return Oklch(ll, hypot(a, bb), if (hue < 0) hue + 360f else hue)
    }

    private fun toLinear(l: Float, c: Float, h: Float): Triple<Float, Float, Float> {
      val rad = Math.toRadians(h.toDouble())
      val a = (c * cos(rad)).toFloat()
      val b = (c * sin(rad)).toFloat()
      val l3 = (l + 0.3963377774f * a + 0.2158037573f * b).pow(3)
      val m3 = (l - 0.1055613458f * a - 0.0638541728f * b).pow(3)
      val s3 = (l - 0.0894841775f * a - 1.2914855480f * b).pow(3)
      return Triple(
        4.0767416621f * l3 - 3.3077115913f * m3 + 0.2309699292f * s3,
        -1.2684380046f * l3 + 2.6097574011f * m3 - 0.3413193965f * s3,
        -0.0041960863f * l3 - 0.7034186147f * m3 + 1.7076147010f * s3,
      )
    }

    private fun inGamut(l: Float, c: Float, h: Float): Boolean {
      val (r, g, b) = toLinear(l, c, h)
      val e = 0.0005f
      return r in -e..1 + e && g in -e..1 + e && b in -e..1 + e
    }

    /** sRGB's transfer function, both ways. */
    fun decode(v: Float): Float = if (v <= 0.04045f) v / 12.92f else ((v + 0.055f) / 1.055f).pow(2.4f)

    private fun encode(v: Float): Float {
      val x = v.coerceIn(0f, 1f)
      return if (x <= 0.0031308f) x * 12.92f else 1.055f * x.pow(1 / 2.4f) - 0.055f
    }

    /** The shortest way round the hue circle, in degrees (0..180). */
    fun hueDistance(a: Float, b: Float): Float {
      val d = abs(a - b) % 360f
      return if (d > 180f) 360f - d else d
    }
  }
}

/** WCAG 2's contrast ratio between two opaque colours (1..21). */
fun contrast(a: Color, b: Color): Float {
  fun lum(c: Color) = 0.2126f * Oklch.decode(c.red) + 0.7152f * Oklch.decode(c.green) + 0.0722f * Oklch.decode(c.blue)
  val (x, y) = lum(a) to lum(b)
  return (maxOf(x, y) + 0.05f) / (minOf(x, y) + 0.05f)
}
