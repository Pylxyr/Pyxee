package dev.pyxee.app.ui.detail

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.pyxee.app.ui.common.LocalEngine
import dev.pyxee.app.ui.common.quietly
import dev.pyxee.app.ui.common.LocalPlayer
import dev.pyxee.app.ui.common.Loadable
import dev.pyxee.app.ui.common.Pill
import dev.pyxee.app.ui.common.RoundIcon
import dev.pyxee.app.ui.common.SectionTitle
import dev.pyxee.app.ui.common.TrackRow
import dev.pyxee.app.ui.common.Trouble
import dev.pyxee.app.ui.common.Waiting
import dev.pyxee.app.ui.common.rememberLoad
import dev.pyxee.app.ui.common.shelf
import dev.pyxee.app.ui.shell.ArtistRoute
import dev.pyxee.app.ui.shell.PlaylistRoute
import dev.pyxee.app.ui.shell.ReleaseRoute
import dev.pyxee.app.ui.theme.Icons
import dev.pyxee.app.ui.theme.Pyxee
import dev.pyxee.engine.TrackDto
import kotlinx.coroutines.launch

/** An artist's page: their top songs (five, then all), their shelves (albums, singles, videos), similar artists. */
@Composable
fun ArtistScreen(route: ArtistRoute) {
  val (artist, retry) = rememberLoad("artist:${route.id}") { it.artist(route.id) }
  val player = LocalPlayer.current
  val engine = LocalEngine.current
  val scope = rememberCoroutineScope()
  val a = (artist as? Loadable.Ready)?.value
  var all by remember { mutableStateOf(false) }
  Page(a?.banner ?: a?.top?.firstOrNull()?.thumbnail) {
    item(key = "hero") {
      ArtistHero(a?.name ?: route.name, a?.audience.orEmpty(), a?.banner ?: a?.top?.firstOrNull()?.thumbnail) {
        if (a != null) {
          PlayActions(a.top)
          a.station?.let { station ->
            RoundIcon(Icons.Radio, "${a.name} radio", onClick = {
              scope.launch { quietly("station") { player.play(engine.station(station, 50), 0) } }
            })
          }
        }
      }
    }
    when (artist) {
      Loadable.Loading -> item(key = "wait") { Waiting() }
      is Loadable.Failed -> item(key = "trouble") { Trouble(artist.message, retry) }
      is Loadable.Ready -> {
        val v = artist.value
        if (v.top.isNotEmpty()) {
          item(key = "top:title") {
            SectionTitle("Songs") { if (v.top.size > 5) Pill(if (all) "Fewer" else "All ${v.top.size}", onClick = { all = !all }) }
          }
          val shown = if (all) v.top else v.top.take(5)
          itemsIndexed(shown, key = { i, t -> "top$i:${t.key}" }) { i, _ -> SongRow(v.top, i) }
        }
        v.shelves.forEach { shelf(it) }
        if (v.similar.isNotEmpty())
          shelf(dev.pyxee.engine.ExploreShelfDto.Artists(id = "similar", title = "Fans also like", artists = v.similar))
        v.about?.takeIf { it.isNotBlank() }?.let { about ->
          item(key = "about:title") { SectionTitle("About") }
          item(key = "about") {
            Text(about, style = Pyxee.Type.body, color = Pyxee.room.textDim, maxLines = 8, overflow = TextOverflow.Ellipsis, modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp))
          }
        }
      }
    }
  }
}

/** An album or playlist of YouTube Music: its songs, and a way to keep it in the library. */
@Composable
fun ReleaseScreen(route: ReleaseRoute) {
  val engine = LocalEngine.current
  val scope = rememberCoroutineScope()
  val (tracks, retry) =
    rememberLoad("release:${route.id}") { e ->
      val list = if (route.albumPage) e.albumPlaylist(route.title, route.artist, route.id) ?: error("This album has no songs to play") else route.id
      e.playlistTracks(list)
    }
  val library by engine.library.collectAsStateWithLifecycle()
  val saved = library?.savedReleases?.any { it.id == route.id } == true
  val loaded = (tracks as? Loadable.Ready)?.value.orEmpty()
  Page(route.thumbnail) {
    item(key = "hero") {
      Hero(route.title, listOfNotNull(route.subtitle.takeIf { it.isNotBlank() }, loaded.takeIf { it.isNotEmpty() }?.let(::summary)).joinToString(" · "), route.thumbnail) {
        if (loaded.isNotEmpty()) PlayActions(loaded)
        RoundIcon(
          if (saved) Icons.HeartFilled else Icons.Heart,
          if (saved) "Remove from library" else "Save to library",
          tint = if (saved) Pyxee.room.accent else Pyxee.room.text,
          onClick = {
            scope.launch {
              quietly("save") {
                if (saved) engine.releaseForget(route.id) else engine.releaseSave(route.id, route.title, route.artist, route.subtitle, route.thumbnail)
                engine.librarySnapshot()
              }
            }
          },
        )
      }
    }
    songs(tracks, retry)
  }
}

/** One of the listener's playlists. */
@Composable
fun PlaylistScreen(route: PlaylistRoute) {
  val engine = LocalEngine.current
  val (playlist, retry) = rememberLoad("playlist:${route.id}") { it.playlist(route.id) }
  val library by engine.library.collectAsStateWithLifecycle()
  LaunchedEffect(library?.revision) { if (playlist is Loadable.Ready) retry() }
  val p = (playlist as? Loadable.Ready)?.value
  val tracks: Loadable<List<TrackDto>> =
    when (playlist) {
      is Loadable.Ready -> Loadable.Ready(playlist.value.entries.map { it.track })
      is Loadable.Failed -> playlist
      Loadable.Loading -> Loadable.Loading
    }
  val list = (tracks as? Loadable.Ready)?.value.orEmpty()
  Page(list.firstOrNull()?.thumbnail) {
    item(key = "hero") { Hero(p?.name ?: route.name, if (list.isEmpty()) "" else summary(list), list.firstOrNull()?.thumbnail) { if (list.isNotEmpty()) PlayActions(list) } }
    songs(tracks, retry, empty = "Add songs from their menu: Add to a playlist.")
  }
}

@Composable
fun LikedScreen() {
  val engine = LocalEngine.current
  val (liked, retry) = rememberLoad("liked") { it.liked() }
  val library by engine.library.collectAsStateWithLifecycle()
  LaunchedEffect(library?.revision) { if (liked is Loadable.Ready) retry() }
  val list = (liked as? Loadable.Ready)?.value.orEmpty()
  Page(list.firstOrNull()?.thumbnail) {
    item(key = "hero") { Hero("Liked songs", if (list.isEmpty()) "" else summary(list), list.firstOrNull()?.thumbnail) { if (list.isNotEmpty()) PlayActions(list) } }
    songs(liked, retry, empty = "Tap the heart in Now Playing to keep a song here.")
  }
}

@Composable
fun HistoryScreen() {
  val (history, retry) = rememberLoad("history") { it.history(300) }
  val tracks: Loadable<List<TrackDto>> =
    when (history) {
      is Loadable.Ready -> Loadable.Ready(history.value.map { it.track })
      is Loadable.Failed -> history
      Loadable.Loading -> Loadable.Loading
    }
  val list = (tracks as? Loadable.Ready)?.value.orEmpty()
  Page(list.firstOrNull()?.thumbnail) {
    item(key = "hero") { Hero("History", if (list.isEmpty()) "" else "The last ${list.size} songs played", list.firstOrNull()?.thumbnail) { if (list.isNotEmpty()) PlayActions(list) } }
    songs(tracks, retry, empty = "Songs you play show here.")
  }
}
