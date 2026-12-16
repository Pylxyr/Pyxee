package dev.pyxee.app.ui.common

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.pyxee.app.ui.shell.ArtistRoute
import dev.pyxee.app.ui.shell.LocalDockClearance
import dev.pyxee.app.ui.shell.LocalNavigation
import dev.pyxee.app.ui.shell.ReleaseRoute
import dev.pyxee.app.ui.theme.Icons
import dev.pyxee.app.ui.theme.Pyxee
import dev.pyxee.engine.ArtistRefDto
import dev.pyxee.engine.ExploreShelfDto
import dev.pyxee.engine.TrackDto

/** A screen's list padding: under the status bar at the top (it scrolls beneath it), clear of the dock at the bottom. */
@Composable
fun screenPadding(top: Dp = 0.dp): PaddingValues =
  PaddingValues(top = WindowInsets.statusBars.asPaddingValues().calculateTopPadding() + top, bottom = LocalDockClearance.current)

/** A square card: cover, title, a second line. Songs play; albums and playlists open. */
@Composable
fun CoverCard(title: String, subtitle: String, cover: String?, onClick: () -> Unit, size: Dp = 152.dp, onLongClick: (() -> Unit)? = null) {
  val room = Pyxee.room
  Column(Modifier.width(size).press(pressed = 0.96f, onLongClick = onLongClick, onClick = onClick)) {
    Cover(cover, size, Modifier.size(size), shape = Pyxee.Shape.card)
    Text(title, style = Pyxee.Type.title, color = room.text, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 8.dp))
    Text(subtitle, style = Pyxee.Type.small, color = room.textDim, maxLines = 1, overflow = TextOverflow.Ellipsis)
  }
}

/** An artist: round, name under it. */
@Composable
fun ArtistCard(artist: ArtistRefDto, size: Dp = 120.dp) {
  val room = Pyxee.room
  val navigation = LocalNavigation.current
  Column(Modifier.width(size).press { navigation.open(ArtistRoute(artist.id, artist.name)) }, horizontalAlignment = Alignment.CenterHorizontally) {
    Cover(artist.thumbnail, size, Modifier.size(size), shape = CircleShape, placeholder = Icons.Person)
    Text(artist.name, style = Pyxee.Type.title, color = room.text, maxLines = 1, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 8.dp))
  }
}

/** A song as a card, with its menu on a long press. */
@Composable
fun SongCard(tracks: List<TrackDto>, index: Int, size: Dp = 152.dp, menuExtra: List<MenuAction> = emptyList()) {
  val player = LocalPlayer.current
  val track = tracks[index]
  var menu by remember { mutableStateOf(false) }
  CoverCard(track.title, track.artist, track.thumbnail, onClick = { player.play(tracks, index) }, size = size, onLongClick = { menu = true })
  if (menu) TrackMenu(track, onDismiss = { menu = false }, extra = menuExtra)
}

/** One of YouTube Music's shelves (Explore, an artist's page) as a titled row of cards. */
fun LazyListScope.shelf(shelf: ExploreShelfDto) {
  item(key = "title:" + shelf.key(), contentType = "section") { SectionTitle(shelf.title()) }
  item(key = "row:" + shelf.key(), contentType = "shelf") { ShelfRow(shelf) }
}

/** A shelf's cards, swiped sideways. */
@Composable
fun ShelfRow(shelf: ExploreShelfDto, size: Dp = 152.dp) {
  val navigation = LocalNavigation.current
  LazyRow(contentPadding = PaddingValues(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
    when (shelf) {
      is ExploreShelfDto.Songs -> itemsIndexed(shelf.tracks, key = { _, t -> t.key }) { i, _ -> SongCard(shelf.tracks, i, size = size) }
      is ExploreShelfDto.Albums ->
        items(shelf.albums, key = { it.id }) { a ->
          CoverCard(a.title, a.artist, a.thumbnail, size = size, onClick = { navigation.open(ReleaseRoute(a.id, a.title, a.artist, a.thumbnail, a.artist, albumPage = true)) })
        }
      is ExploreShelfDto.Playlists ->
        items(shelf.playlists, key = { it.id }) { p ->
          CoverCard(p.title, p.subtitle, p.thumbnail, size = size, onClick = { navigation.open(ReleaseRoute(p.id, p.title, p.subtitle, p.thumbnail)) })
        }
      is ExploreShelfDto.Artists -> items(shelf.artists, key = { it.id }) { a -> ArtistCard(a, size = size * 0.8f) }
    }
  }
}

/**
 * YouTube Music's Explore page, shelf after shelf: what Home and Search show before the listener has played anything,
 * so a first start is not an empty screen. Asked for only where it is shown; quiet (a line and a retry) offline.
 */
@Composable
fun ExploreFeed(key: String, modifier: Modifier = Modifier) {
  val (explore, retry) = rememberLoad(key) { it.explore() }
  Column(modifier) {
    when (explore) {
      Loadable.Loading -> Waiting()
      is Loadable.Failed -> Trouble("Couldn't reach YouTube Music. Search still works when you're back online.", retry)
      is Loadable.Ready ->
        for (s in explore.value.filter { it.size() > 0 }) {
          SectionTitle(s.title())
          ShelfRow(s, size = 140.dp)
        }
    }
  }
}

fun ExploreShelfDto.title(): String =
  when (this) {
    is ExploreShelfDto.Songs -> title
    is ExploreShelfDto.Albums -> title
    is ExploreShelfDto.Playlists -> title
    is ExploreShelfDto.Artists -> title
  }

private fun ExploreShelfDto.size(): Int =
  when (this) {
    is ExploreShelfDto.Songs -> tracks.size
    is ExploreShelfDto.Albums -> albums.size
    is ExploreShelfDto.Playlists -> playlists.size
    is ExploreShelfDto.Artists -> artists.size
  }

fun ExploreShelfDto.key(): String =
  when (this) {
    is ExploreShelfDto.Albums -> id
    is ExploreShelfDto.Artists -> id
    is ExploreShelfDto.Playlists -> id
    is ExploreShelfDto.Songs -> id
  }
