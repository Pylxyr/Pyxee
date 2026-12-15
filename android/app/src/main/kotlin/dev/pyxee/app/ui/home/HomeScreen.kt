package dev.pyxee.app.ui.home

import androidx.compose.foundation.background
import androidx.compose.ui.draw.clip
import dev.pyxee.app.ui.common.Pill
import dev.pyxee.app.ui.common.Trouble
import dev.pyxee.app.ui.common.Waiting
import dev.pyxee.app.ui.shell.SettingsRoute
import dev.pyxee.app.ui.shell.LocalNotices
import dev.pyxee.app.ui.common.RoundIcon
import dev.pyxee.app.ui.common.MenuAction
import androidx.compose.foundation.gestures.snapping.SnapPosition
import androidx.compose.foundation.gestures.snapping.rememberSnapFlingBehavior
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyHorizontalGrid
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import dev.pyxee.app.ui.shell.ArtistRoute
import dev.pyxee.app.ui.common.artistsOf
import kotlinx.coroutines.launch
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.pyxee.app.ui.common.Bars
import dev.pyxee.app.ui.common.Cover
import dev.pyxee.app.ui.common.LocalEngine
import dev.pyxee.app.ui.common.LocalPlayer
import dev.pyxee.app.ui.common.Loadable
import dev.pyxee.app.ui.common.SectionTitle
import dev.pyxee.app.ui.common.SongCard
import dev.pyxee.app.ui.common.TrackMenu
import dev.pyxee.app.ui.common.press
import dev.pyxee.app.ui.common.rememberLoad
import dev.pyxee.app.ui.common.screenPadding
import dev.pyxee.app.ui.common.shelf
import dev.pyxee.app.ui.shell.HomeRoute
import dev.pyxee.app.ui.shell.LocalNavigation
import dev.pyxee.app.ui.theme.Icons
import dev.pyxee.app.ui.theme.Pyxee
import dev.pyxee.engine.TrackDto
import dev.pyxee.engine.TransportDto
import java.time.LocalTime

/**
 * Home: the time of day as its title, then only what grows from the listener's own listening: quick picks, the
 * artists they play, mixes seeded from their songs ("More like ..."), and what they played lately. YouTube Music's
 * anonymous Explore feed (worldwide trending, bulk releases, re-upload channels) is not shown: it knows nothing of the
 * listener. Everything but the mixes comes from the library on the phone, so it shows at once.
 */
@Composable
fun HomeScreen(onDrawn: () -> Unit) {
  val (home, refreshHome) = rememberLoad("home") { it.home() }
  val list = rememberLazyListState()
  val navigation = LocalNavigation.current
  LaunchedEffect(home) { if (home !is Loadable.Loading) onDrawn() }
  LaunchedEffect(navigation) { navigation.reselected.collect { if (it == HomeRoute) list.animateScrollToItem(0) } }
  // A change in the library (a song liked, one played) refreshes the listener's part.
  val library by LocalEngine.current.library.collectAsStateWithLifecycle()
  LaunchedEffect(library?.revision) { if (library != null) refreshHome() }

  val engine = LocalEngine.current
  val notices = LocalNotices.current
  val scope = rememberCoroutineScope()
  // Taking a song out of a section: done at once, with an Undo on the notice; the library's change refreshes Home.
  fun outOfPicks(track: TrackDto) =
    MenuAction(Icons.Close, "Remove from Quick picks") {
      scope.launch {
        if (runCatching { engine.picksHide(track.key) }.isSuccess)
          notices.post("Removed ${track.title} from Quick picks") { engine.picksUnhide(track.key) }
      }
    }
  fun outOfLately(track: TrackDto) =
    MenuAction(Icons.Close, "Remove from Played lately") {
      scope.launch {
        val plays = runCatching { engine.historyRemove(track.key) }.getOrNull() ?: return@launch
        notices.post("Removed ${track.title} from Played lately") { engine.historyRestore(plays) }
      }
    }

  LazyColumn(Modifier.fillMaxSize(), state = list, contentPadding = screenPadding(top = 12.dp)) {
    item(key = "title", contentType = "title") {
      Row(verticalAlignment = Alignment.CenterVertically) {
        Text(partOfDay(), style = Pyxee.Type.screen, color = Pyxee.room.text, modifier = Modifier.weight(1f).padding(horizontal = 20.dp, vertical = 8.dp))
        RoundIcon(Icons.Settings, "Settings", onClick = { navigation.open(SettingsRoute) }, modifier = Modifier.padding(end = 8.dp))
      }
    }
    if (home is Loadable.Loading) item(key = "loading") { Waiting() }
    if (home is Loadable.Failed) item(key = "failure") { Trouble(home.message, refreshHome) }
    (home as? Loadable.Ready)?.value?.let { h ->
      if (h.recent.isEmpty() && h.quickPicks.isEmpty()) {
        item(key = "welcome") {
          Text("Search for your first song. Your recent plays and favourites will appear here.",
            style = Pyxee.Type.title, color = Pyxee.room.textDim, modifier = Modifier.padding(20.dp))
        }
      }
      h.recent.firstOrNull()?.let { latest ->
        item(key = "replay") { Replay(h.recent, outOfLately(latest)) }
      }
      val artists = yourArtists(h.recent + h.quickPicks)
      // Artists of one song share its seed, and so its mix: show that mix once (and keep the list's keys unique).
      val mixes = artists.distinctBy { it.seed.key }
      if (h.recent.size > 1) {
        item(key = "recent:title", contentType = "section") { SectionTitle("Played lately") }
        item(key = "recent", contentType = "shelf") {
          LazyRow(contentPadding = PaddingValues(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
            itemsIndexed(h.recent.drop(1), key = { _, t -> t.key }) { i, t -> SongCard(h.recent, i + 1, size = 132.dp, menuExtra = listOf(outOfLately(t))) }
          }
        }
      }
      if (h.quickPicks.isNotEmpty()) {
        item(key = "picks:title", contentType = "section") { SectionTitle("Quick picks") }
        item(key = "picks", contentType = "picks") { QuickPicks(h.quickPicks, ::outOfPicks) }
      }
      if (artists.size >= 2) {
        item(key = "artists:title", contentType = "section") { SectionTitle("Your artists") }
        item(key = "artists", contentType = "artists") { ArtistRow(artists) }
      }
      mixes.firstOrNull()?.let { a -> item(key = "mix:" + a.seed.key, contentType = "mix") { MixShelf(a) } }
      mixes.drop(1).take(2).forEach { a -> item(key = "mix:" + a.seed.key, contentType = "mix") { MixShelf(a) } }
    }
  }
}

@Composable
private fun Replay(recent: List<TrackDto>, remove: MenuAction) {
  val track = recent.first()
  var showMenu by remember { mutableStateOf(false) }
  if (showMenu) TrackMenu(track, onDismiss = { showMenu = false }, extra = listOf(remove))
  val player = LocalPlayer.current
  val room = Pyxee.room
  Row(
    Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)
      .clip(Pyxee.Shape.card).background(room.surface).padding(16.dp),
    verticalAlignment = Alignment.CenterVertically,
    horizontalArrangement = Arrangement.spacedBy(16.dp),
  ) {
    Cover(track.thumbnail, 104.dp, Modifier.size(104.dp).press(
      label = "Play ${track.title}", onLongClick = { showMenu = true },
    ) { player.play(recent) }, shape = Pyxee.Shape.cover)
    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
      Text("Last played", style = Pyxee.Type.label, color = room.accent)
      Text(track.title, style = Pyxee.Type.section, color = room.text, maxLines = 2, overflow = TextOverflow.Ellipsis)
      Text(track.artist, style = Pyxee.Type.body, color = room.textDim, maxLines = 1, overflow = TextOverflow.Ellipsis)
      Row(verticalAlignment = Alignment.CenterVertically) {
        Pill("Replay", onClick = { player.play(recent) }, strong = true)
        RoundIcon(Icons.More, "More for ${track.title}", onClick = { showMenu = true })
      }
    }
  }
}

internal fun pickColumns(widthDp: Int) = when {
  widthDp >= 960 -> 3
  widthDp >= 600 -> 2
  else -> 1
}

/** An artist the listener plays, with the cover of their latest song and the song to seed their mix from. */
private data class YourArtist(val name: String, val cover: String?, val seed: TrackDto, val plays: Int)

/**
 * The artists in [tracks] (most recent first), most often heard first, at most eight. A song by several artists counts
 * for each of them; each artist's newest song is their cover and their mix's seed.
 */
private fun yourArtists(tracks: List<TrackDto>): List<YourArtist> {
  val seen = LinkedHashMap<String, YourArtist>()
  for (t in tracks) {
    for (name in artistsOf(t.artist)) {
      val k = name.lowercase()
      val a = seen[k]
      seen[k] = a?.copy(plays = a.plays + 1) ?: YourArtist(name, t.thumbnail, t, 1)
    }
  }
  return seen.values.sortedByDescending { it.plays }.take(8)
}

/** The listener's artists as round pictures, swiped sideways; a tap opens the artist. */
@Composable
private fun ArtistRow(artists: List<YourArtist>) {
  val room = Pyxee.room
  val engine = LocalEngine.current
  val navigation = LocalNavigation.current
  val scope = rememberCoroutineScope()
  LazyRow(contentPadding = PaddingValues(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
    items(artists, key = { it.name }) { a ->
      Column(
        Modifier.width(92.dp).press(label = "Go to ${a.name}") {
          scope.launch {
            val id = runCatching { engine.artistFind(a.name) }.getOrNull() ?: return@launch
            navigation.open(ArtistRoute(id, a.name))
          }
        },
        horizontalAlignment = Alignment.CenterHorizontally,
      ) {
        Cover(a.cover, 92.dp, Modifier.size(92.dp), shape = CircleShape)
        Text(a.name, style = Pyxee.Type.title, color = room.text, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 8.dp))
      }
    }
  }
}

/**
 * "More like" an artist: YouTube's mix seeded from the listener's newest song by them.
 * Quiet when it cannot load: Home has enough without it.
 */
@Composable
private fun MixShelf(artist: YourArtist) {
  val (mix, _) = rememberLoad("mix:" + artist.seed.key) { it.related(artist.seed.key, 20) }
  val tracks = (mix as? Loadable.Ready)?.value ?: return
  if (tracks.size < 3) return
  Column {
    SectionTitle("More like ${artist.name}")
    LazyRow(contentPadding = PaddingValues(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
      itemsIndexed(tracks, key = { _, t -> t.key }) { i, _ -> SongCard(tracks, i) }
    }
  }
}

/** Quick picks: pages of four songs, swiped sideways, each page snapping into place. */
@Composable
private fun QuickPicks(tracks: List<TrackDto>, remove: (TrackDto) -> MenuAction) {
  val grid = rememberLazyGridState()
  val rows = tracks.size.coerceIn(1, 4)
  BoxWithConstraints(Modifier.fillMaxWidth()) {
    val column = (maxWidth - 56.dp) / pickColumns(maxWidth.value.toInt())
    LazyHorizontalGrid(
      rows = GridCells.Fixed(rows),
      state = grid,
      modifier = Modifier.fillMaxWidth().height(64.dp * rows),
      contentPadding = PaddingValues(horizontal = 12.dp),
      flingBehavior = rememberSnapFlingBehavior(grid, SnapPosition.Start),
    ) {
      itemsIndexed(tracks, key = { _, t -> t.key }) { i, _ -> Pick(tracks, i, Modifier.width(column).animateItem(), remove) }
    }
  }
}

@Composable
private fun Pick(tracks: List<TrackDto>, index: Int, modifier: Modifier, remove: (TrackDto) -> MenuAction) {
  val room = Pyxee.room
  val player = LocalPlayer.current
  val state by LocalEngine.current.state.collectAsStateWithLifecycle()
  val track = tracks[index]
  val current = state?.let { s -> s.queue.firstOrNull { it.id == s.current }?.track?.key } == track.key
  var menu by remember { mutableStateOf(false) }
  Row(
    modifier.height(64.dp).press(pressed = 0.97f, onLongClick = { menu = true }) { player.play(tracks, index) }.padding(horizontal = 8.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    Box {
      Cover(track.thumbnail, 50.dp, Modifier.size(50.dp), shape = Pyxee.Shape.coverSmall)
      if (current) Bars(state?.transport is TransportDto.Playing, Modifier.align(Alignment.Center))
    }
    Column(Modifier.weight(1f).padding(start = 12.dp)) {
      Text(track.title, style = Pyxee.Type.title, color = if (current) room.accent else room.text, maxLines = 1, overflow = TextOverflow.Ellipsis)
      Text(track.artist, style = Pyxee.Type.small, color = room.textDim, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
  }
  if (menu) TrackMenu(track, onDismiss = { menu = false }, extra = listOf(remove(track)))
}

/** The title of Home: the part of the day, said plainly. */
private fun partOfDay(): String =
  when (LocalTime.now().hour) {
    in 5..11 -> "This morning"
    in 12..16 -> "This afternoon"
    in 17..21 -> "This evening"
    else -> "Tonight"
  }
