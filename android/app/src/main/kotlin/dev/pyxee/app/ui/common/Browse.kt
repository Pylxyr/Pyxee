package dev.pyxee.app.ui.common

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.pyxee.app.ui.shell.LocalNavigation
import dev.pyxee.app.ui.shell.ReleaseRoute
import dev.pyxee.app.ui.theme.Icons
import dev.pyxee.app.ui.theme.Oklch
import dev.pyxee.app.ui.theme.Pyxee
import dev.pyxee.engine.ExploreShelfDto
import dev.pyxee.engine.GenreDto
import dev.pyxee.engine.PlaylistCoverDto

/**
 * What Home and Search show before the listener has played much, so a first start is not an empty screen. Only what
 * YouTube Music itself puts together: the charts' most played artists and YouTube's chart playlists ([charts], on
 * Home), then its moods and genres as colour cards, each opening that genre's playlists made by YouTube Music. Not the
 * Explore page's new releases and trending videos: those are mostly bulk uploads. Asked for only where shown; a line
 * and a retry offline.
 */
@Composable
fun ExploreFeed(key: String, modifier: Modifier = Modifier, charts: Boolean = true, skipFirstArtist: Boolean = false) {
  Column(modifier) {
    if (charts) Charts(key, skipFirstArtist)
    GenreBrowser(key, compact = charts)
  }
}

/** The charts of the listener's country: who is played most (sideways), and YouTube's chart playlists (a grid). */
@Composable
private fun Charts(key: String, skipFirstArtist: Boolean) {
  val (charts, retry) = rememberLoad("$key:charts") { it.charts() }
  when (charts) {
    Loadable.Loading -> Waiting()
    is Loadable.Failed -> Trouble("Couldn't reach YouTube Music. Search still works when you're back online.", retry)
    is Loadable.Ready -> {
      val artists = charts.value.shelves.filterIsInstance<ExploreShelfDto.Artists>().flatMap { it.artists }.drop(if (skipFirstArtist) 1 else 0)
      if (artists.isNotEmpty()) {
        SectionTitle("Most played near you")
        ShelfRow(ExploreShelfDto.Artists(id = "$key:chart-artists", title = "", artists = artists), size = 128.dp)
      }
      val lists = charts.value.shelves.filterIsInstance<ExploreShelfDto.Playlists>().flatMap { it.playlists }.filter(::byYouTube)
      if (lists.isNotEmpty()) {
        SectionTitle("Charts")
        PlaylistGrid(lists, max = 4)
      }
    }
  }
}

/** Playlists two to a row, each cover as wide as half the screen; a tap opens the playlist. */
@Composable
fun PlaylistGrid(lists: List<PlaylistCoverDto>, max: Int = 6) {
  val navigation = LocalNavigation.current
  BoxWithConstraints(Modifier.fillMaxWidth().padding(horizontal = 20.dp)) {
    val cell = (maxWidth - 12.dp) / 2
    Column(verticalArrangement = Arrangement.spacedBy(18.dp)) {
      // An even count, so the grid has no hole at its end (one alone is still shown).
      val n = minOf(max, lists.size).let { if (it > 1 && it % 2 == 1) it - 1 else it }
      lists.take(n).chunked(2).forEach { pair ->
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
          pair.forEach { p ->
            CoverCard(p.title, p.subtitle.substringAfter(" • "), p.thumbnail, size = cell, onClick = { navigation.open(ReleaseRoute(p.id, p.title, p.subtitle, p.thumbnail)) })
          }
        }
      }
    }
  }
}

/**
 * YouTube Music's moods and genres as colour cards, two to a row (eight at first on Home, with a way to all of them).
 * A card opens its genre in place: a band in its colour with a way back, then its playlists made by YouTube Music.
 */
@Composable
private fun GenreBrowser(key: String, compact: Boolean) {
  val room = Pyxee.room
  val (genres, retry) = rememberLoad("$key:genres") { it.genres() }
  var chosen by rememberSaveable { mutableStateOf<String?>(null) }
  var everything by rememberSaveable { mutableStateOf(!compact) }
  when (genres) {
    Loadable.Loading -> Waiting()
    is Loadable.Failed -> Trouble("Couldn't load moods and genres.", retry)
    is Loadable.Ready -> {
      val all = genres.value
      if (all.isEmpty()) return
      val genre = all.firstOrNull { it.params == chosen }
      if (genre != null) {
        GenreBand(genre) { chosen = null }
        GenrePage(key, genre)
        return
      }
      SectionTitle("Moods and genres")
      val shown = if (everything) all else all.take(8)
      Column(Modifier.padding(horizontal = 20.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        shown.chunked(2).forEach { pair ->
          Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            pair.forEach { g -> GenreCard(g, Modifier.weight(1f)) { chosen = g.params } }
            if (pair.size == 1) Spacer(Modifier.weight(1f))
          }
        }
      }
      if (!everything && all.size > shown.size) {
        Text(
          "All ${all.size} moods and genres",
          style = Pyxee.Type.title,
          color = room.accent,
          modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp).heightIn(min = 48.dp)
            .press(label = "Show all moods and genres") { everything = true }.padding(horizontal = 12.dp, vertical = 14.dp),
        )
      }
    }
  }
}

/** The colours of a genre's card, the same every time for the same name. */
private fun genreBrush(title: String): Brush {
  val h = ((title.lowercase().hashCode().toLong() and 0x7fffffff) % 360).toFloat()
  return Brush.linearGradient(listOf(Oklch(0.50f, 0.13f, h).toColor(), Oklch(0.33f, 0.10f, (h + 40f) % 360f).toColor()))
}

@Composable
private fun GenreCard(genre: GenreDto, modifier: Modifier, onClick: () -> Unit) {
  Box(
    modifier.height(76.dp).clip(Pyxee.Shape.card).background(genreBrush(genre.title))
      .press(pressed = 0.96f, label = genre.title, onClick = onClick).padding(14.dp),
  ) {
    Text(
      genre.title,
      style = Pyxee.Type.title.copy(fontWeight = FontWeight.SemiBold),
      color = Color.White,
      maxLines = 2,
      overflow = TextOverflow.Ellipsis,
      modifier = Modifier.align(Alignment.BottomStart),
    )
  }
}

/** The head of an open genre: its colour across the screen, its name, and the way back to all of them. */
@Composable
private fun GenreBand(genre: GenreDto, back: () -> Unit) {
  Box(Modifier.padding(start = 20.dp, end = 20.dp, top = 16.dp).fillMaxWidth().height(112.dp).clip(Pyxee.Shape.card).background(genreBrush(genre.title))) {
    RoundIcon(Icons.Back, "All moods and genres", onClick = back, tint = Color.White, modifier = Modifier.padding(4.dp))
    Text(
      genre.title,
      style = Pyxee.Type.screen,
      color = Color.White,
      maxLines = 1,
      overflow = TextOverflow.Ellipsis,
      modifier = Modifier.align(Alignment.BottomStart).padding(16.dp).semantics { heading() },
    )
  }
}

/** One genre's playlists by YouTube Music, shelf by shelf (at most four shelves of four). */
@Composable
private fun GenrePage(key: String, genre: GenreDto) {
  val (page, retry) = rememberLoad("$key:genre:" + genre.params) { it.genre(genre.params) }
  when (page) {
    Loadable.Loading -> Waiting()
    is Loadable.Failed -> Trouble("Couldn't load ${genre.title}.", retry)
    is Loadable.Ready ->
      page.value.filterIsInstance<ExploreShelfDto.Playlists>()
        .map { it.copy(playlists = it.playlists.filter(::byYouTube)) }
        .filter { it.playlists.isNotEmpty() }
        .take(4)
        .forEach { s ->
          SectionTitle(s.title)
          PlaylistGrid(s.playlists, max = 4)
        }
  }
}

/** A playlist YouTube Music or YouTube Charts made, not one a channel uploaded. */
internal fun byYouTube(p: PlaylistCoverDto): Boolean =
  p.subtitle.contains("YouTube Music", ignoreCase = true) || p.subtitle.contains("YouTube Charts", ignoreCase = true)
