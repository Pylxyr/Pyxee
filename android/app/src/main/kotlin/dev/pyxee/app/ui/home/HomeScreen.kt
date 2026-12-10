package dev.pyxee.app.ui.home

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
import dev.pyxee.app.ui.common.Trouble
import dev.pyxee.app.ui.common.Waiting
import dev.pyxee.app.ui.common.press
import dev.pyxee.app.ui.common.rememberLoad
import dev.pyxee.app.ui.common.screenPadding
import dev.pyxee.app.ui.common.shelf
import dev.pyxee.app.ui.shell.HomeRoute
import dev.pyxee.app.ui.shell.LocalNavigation
import dev.pyxee.app.ui.theme.Pyxee
import dev.pyxee.engine.TrackDto
import dev.pyxee.engine.TransportDto
import java.time.LocalTime

/**
 * Home: the time of day as its title, then the listener's own (quick picks, recently played), then what YouTube
 * Music offers today. The listener's part comes from the library on the phone, so it shows at once; Explore follows.
 */
@Composable
fun HomeScreen(onDrawn: () -> Unit) {
  val (home, refreshHome) = rememberLoad("home") { it.home() }
  val (explore, refreshExplore) = rememberLoad("explore") { it.explore() }
  val list = rememberLazyListState()
  val navigation = LocalNavigation.current
  LaunchedEffect(explore) { if (explore !is Loadable.Loading) onDrawn() }
  LaunchedEffect(navigation) { navigation.reselected.collect { if (it == HomeRoute) list.animateScrollToItem(0) } }
  // A change in the library (a song liked, one played) refreshes the listener's part.
  val library by LocalEngine.current.library.collectAsStateWithLifecycle()
  LaunchedEffect(library?.revision) { if (library != null) refreshHome() }

  LazyColumn(Modifier.fillMaxSize(), state = list, contentPadding = screenPadding(top = 12.dp)) {
    item(key = "title", contentType = "title") {
      Text(partOfDay(), style = Pyxee.Type.screen, color = Pyxee.room.text, modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp))
    }
    (home as? Loadable.Ready)?.value?.let { h ->
      if (h.quickPicks.isNotEmpty()) {
        item(key = "picks:title", contentType = "section") { SectionTitle("Quick picks") }
        item(key = "picks", contentType = "picks") { QuickPicks(h.quickPicks) }
      }
      if (h.recent.isNotEmpty()) {
        item(key = "recent:title", contentType = "section") { SectionTitle("Played lately") }
        item(key = "recent", contentType = "shelf") {
          LazyRow(contentPadding = PaddingValues(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
            itemsIndexed(h.recent, key = { _, t -> t.key }) { i, _ -> SongCard(h.recent, i, size = 172.dp) }
          }
        }
      }
    }
    when (val e = explore) {
      Loadable.Loading -> item(key = "explore:wait") { Waiting() }
      is Loadable.Failed -> item(key = "explore:trouble") { Trouble("Couldn't reach YouTube Music. ${e.message}", onRetry = refreshExplore) }
      is Loadable.Ready -> e.value.forEach { shelf(it) }
    }
  }
}

/** Quick picks: pages of four songs, swiped sideways, each page snapping into place. */
@Composable
private fun QuickPicks(tracks: List<TrackDto>) {
  val grid = rememberLazyGridState()
  val rows = tracks.size.coerceIn(1, 4)
  BoxWithConstraints(Modifier.fillMaxWidth()) {
    val column = maxWidth - 56.dp
    LazyHorizontalGrid(
      rows = GridCells.Fixed(rows),
      state = grid,
      modifier = Modifier.fillMaxWidth().height(64.dp * rows),
      contentPadding = PaddingValues(horizontal = 12.dp),
      flingBehavior = rememberSnapFlingBehavior(grid, SnapPosition.Start),
    ) {
      itemsIndexed(tracks, key = { _, t -> t.key }) { i, t -> Pick(tracks, i, Modifier.width(column)) }
    }
  }
}

@Composable
private fun Pick(tracks: List<TrackDto>, index: Int, modifier: Modifier) {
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
  if (menu) TrackMenu(track, onDismiss = { menu = false })
}

/** The title of Home: the part of the day, said plainly. */
private fun partOfDay(): String =
  when (LocalTime.now().hour) {
    in 5..11 -> "This morning"
    in 12..16 -> "This afternoon"
    in 17..21 -> "This evening"
    else -> "Tonight"
  }
