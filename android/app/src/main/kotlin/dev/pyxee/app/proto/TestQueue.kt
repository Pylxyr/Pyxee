package dev.pyxee.app.proto

import dev.pyxee.engine.Engine
import dev.pyxee.engine.SearchFilterDto
import dev.pyxee.engine.SearchItemDto
import dev.pyxee.engine.TrackDto

/**
 * The songs played when the app is tested on a phone: a few of each of the listener's chosen artists, taken in turn,
 * so a test never plays whatever a shelf happens to offer. Launch with `-e play default` (these artists) or
 * `-e play "Artist A,Artist B"`; debug builds only (MainActivity).
 */
object TestQueue {
  val ARTISTS = listOf("ZUTOMAYO", "Chevy (Robin)", "YOASOBI", "Eve")

  /** How many songs of each artist. */
  private const val EACH = 3

  /** The artists `-e play` names: `default` (or empty) for [ARTISTS], else a comma-separated list. */
  fun artists(extra: String?): List<String> =
    extra?.split(',')?.map { it.trim() }?.filter { it.isNotEmpty() && !it.equals("default", ignoreCase = true) }
      ?.ifEmpty { null } ?: ARTISTS

  /** The top songs of each artist from a songs search, interleaved: one of each, then the next of each. */
  suspend fun tracks(engine: Engine, artists: List<String>): List<TrackDto> {
    val lists =
      artists.map { name ->
        runCatching { engine.search(name, SearchFilterDto.Songs).items }
          .getOrDefault(emptyList())
          .mapNotNull { (it as? SearchItemDto.Track)?.track }
          .take(EACH)
      }
    return (0 until EACH).flatMap { i -> lists.mapNotNull { it.getOrNull(i) } }
  }
}
