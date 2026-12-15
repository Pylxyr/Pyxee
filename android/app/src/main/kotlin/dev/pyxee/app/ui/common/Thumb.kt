package dev.pyxee.app.ui.common

/**
 * The address to ask for a cover shown at a given size, in pixels. Ported from the desktop's `thumb.ts`, the same
 * rules: YouTube's 4:3 stills have black bars baked in, so the 16:9 ones are used (a square crop of those shows the
 * picture, or the square art a "Topic" upload centres); Google's image hosts take a size, so the size shown is the
 * size asked for (rounded up to 64 px, at most 1200, fewer distinct addresses to cache).
 *
 * Returns the addresses to try in order: a missing `maxresdefault` answers with a small grey image, then the next.
 */
object Thumb {
  private val ytStill =
    Regex("""^(https?://i\d?\.ytimg\.com/vi(?:_webp)?/[^/]+/)(?:default|mqdefault|hqdefault|sddefault|hq720|maxresdefault)(\.(?:jpg|webp))(\?.*)?$""")
  private val googleHost = Regex("""^https?://(?:lh\d\.googleusercontent\.com|yt\d\.ggpht\.com|yt\d\.googleusercontent\.com)/""")
  private val ytHost = Regex("""^https?://i\d?\.ytimg\.com/""")

  fun deviceSize(px: Int): Int = minOf(1200, ((maxOf(1, px) + 63) / 64) * 64)

  fun candidates(src: String, px: Int): List<String> {
    val secure = src.replaceFirst(Regex("^http://"), "https://")
    val size = deviceSize(px)
    ytStill.find(secure)?.let { m ->
      val base = m.groupValues[1]
      val ext = m.groupValues[2]
      if (size <= 256) return listOf("${base}mqdefault$ext")
      return listOf("${base}maxresdefault$ext", "${base}hq720$ext", "${base}mqdefault$ext")
    }
    if (googleHost.containsMatchIn(secure)) {
      val sized = secure.replace(Regex("""=w\d+-h\d+"""), "=w$size-h$size").replace(Regex("""=s\d+"""), "=s$size")
      return if (sized == secure) listOf(secure) else listOf(sized, secure)
    }
    return listOf(secure)
  }

  /** The smallest good copy: what the room's colour is taken from. */
  fun small(src: String): String = candidates(src, 64).first()

  /** YouTube's "no such still" image is 120 x 90: every real still asked for is larger. */
  fun isMissingStill(url: String, width: Int, height: Int): Boolean =
    ytHost.containsMatchIn(url) && width in 1..120 && height in 1..90
}
