package dev.pyxee.app.ui.detail

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.pyxee.app.ui.common.Cover
import dev.pyxee.app.ui.common.LocalEngine
import dev.pyxee.app.ui.common.LocalPlayer
import dev.pyxee.app.ui.common.Loadable
import dev.pyxee.app.ui.common.Pill
import dev.pyxee.app.ui.common.RoundIcon
import dev.pyxee.app.ui.common.TrackRow
import dev.pyxee.app.ui.common.Trouble
import dev.pyxee.app.ui.common.Waiting
import dev.pyxee.app.ui.shell.LocalDockClearance
import dev.pyxee.app.ui.shell.LocalNavigation
import dev.pyxee.app.ui.theme.Icons
import dev.pyxee.app.ui.theme.Pyxee
import dev.pyxee.app.ui.theme.PyxeeTheme
import dev.pyxee.app.ui.theme.rememberCoverRoom
import dev.pyxee.engine.TrackDto
import dev.pyxee.engine.TransportDto

/**
 * A page of songs (an album, a playlist, an artist): it takes the room's colour from its own cover while open, so
 * each page has its own light; the dock keeps the playing song's.
 */
@Composable
fun Page(cover: String?, content: LazyListScope.() -> Unit) {
  val room = rememberCoverRoom(cover, initial = Pyxee.room)
  PyxeeTheme(room) {
    val r = Pyxee.room
    LazyColumn(
      Modifier.fillMaxSize()
        .background(r.background)
        .drawBehind {
          drawRect(Brush.verticalGradient(listOf(r.glow.copy(alpha = 0.7f), r.glow.copy(alpha = 0.15f), Color.Transparent), endY = 520.dp.toPx()))
        },
      contentPadding = PaddingValues(bottom = LocalDockClearance.current),
      content = content,
    )
  }
}

/**
 * The top of a page: back, the cover (round for an artist) with its halo, the title large, a second line, then
 * the page's actions (Play first).
 */
@Composable
fun Hero(title: String, subtitle: String, cover: String?, round: Boolean = false, actions: @Composable RowScope.() -> Unit) {
  val room = Pyxee.room
  val navigation = LocalNavigation.current
  Column(Modifier.fillMaxWidth().statusBarsPadding(), horizontalAlignment = Alignment.CenterHorizontally) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp)) { RoundIcon(Icons.Back, "Back", onClick = { navigation.back() }) }
    Box(
      Modifier.padding(top = 4.dp).size(228.dp).drawBehind {
        drawCircle(Brush.radialGradient(listOf(room.glow.copy(alpha = 0.8f), Color.Transparent), center = center, radius = size.minDimension * 0.8f), radius = size.minDimension * 0.8f)
      }
    ) {
      Cover(cover, 228.dp, Modifier.fillMaxSize(), shape = if (round) CircleShape else Pyxee.Shape.surface, placeholder = if (round) Icons.Person else Icons.Disc)
    }
    Text(
      title,
      style = Pyxee.Type.screen.copy(fontSize = 34.sp, lineHeight = 38.sp),
      color = room.text,
      textAlign = TextAlign.Center,
      maxLines = 3,
      overflow = TextOverflow.Ellipsis,
      modifier = Modifier.padding(start = 24.dp, end = 24.dp, top = 20.dp),
    )
    if (subtitle.isNotBlank())
      Text(subtitle, style = Pyxee.Type.body, color = room.textDim, textAlign = TextAlign.Center, maxLines = 2, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(horizontal = 32.dp, vertical = 6.dp))
    Row(Modifier.padding(top = 14.dp, bottom = 10.dp), horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically, content = actions)
  }
}

/** Play and Shuffle for a list of songs. */
@Composable
fun RowScope.PlayActions(tracks: List<TrackDto>) {
  val player = LocalPlayer.current
  Pill("Play", onClick = { player.play(tracks, 0) }, icon = Icons.Play, strong = true)
  Pill("Shuffle", onClick = { player.shuffle(tracks) }, icon = Icons.Shuffle)
}

/** The songs of a page, or why they are not there. */
fun LazyListScope.songs(tracks: Loadable<List<TrackDto>>, onRetry: () -> Unit, empty: String = "No songs here yet.") {
  when (tracks) {
    Loadable.Loading -> item(key = "wait") { Waiting() }
    is Loadable.Failed -> item(key = "trouble") { Trouble(tracks.message, onRetry) }
    is Loadable.Ready -> {
      if (tracks.value.isEmpty()) item(key = "empty") { Text(empty, style = Pyxee.Type.body, color = Pyxee.room.textDim, modifier = Modifier.padding(24.dp)) }
      itemsIndexed(tracks.value, key = { i, t -> "$i:${t.key}" }) { i, t -> SongRow(tracks.value, i) }
      item(key = "end") { Spacer(Modifier.height(8.dp)) }
    }
  }
}

@Composable
fun SongRow(tracks: List<TrackDto>, index: Int) {
  val player = LocalPlayer.current
  val state by LocalEngine.current.state.collectAsStateWithLifecycle()
  val currentKey = state?.let { s -> s.queue.firstOrNull { it.id == s.current }?.track?.key }
  val t = tracks[index]
  TrackRow(t, onClick = { player.play(tracks, index) }, current = t.key == currentKey, playing = state?.transport is TransportDto.Playing)
}

/** "12 songs · 48 min". */
fun summary(tracks: List<TrackDto>): String {
  val minutes = tracks.sumOf { it.durationMs ?: 0L } / 60_000
  val count = if (tracks.size == 1) "1 song" else "${tracks.size} songs"
  return if (minutes > 0) "$count · ${if (minutes >= 60) "${minutes / 60} h ${minutes % 60} min" else "$minutes min"}" else count
}

/**
 * An artist's header: their picture across the full width, fading into the page, with the name set large over its
 * foot; back floats over the picture.
 */
@Composable
fun ArtistHero(name: String, subtitle: String, picture: String?, actions: @Composable RowScope.() -> Unit) {
  val room = Pyxee.room
  val navigation = LocalNavigation.current
  Column(Modifier.fillMaxWidth()) {
    Box(Modifier.fillMaxWidth().aspectRatio(1f)) {
      Cover(picture, 480.dp, Modifier.fillMaxSize(), shape = androidx.compose.ui.graphics.RectangleShape, placeholder = Icons.Person)
      Box(
        Modifier.fillMaxSize().background(
          Brush.verticalGradient(0f to room.background.copy(alpha = 0.35f), 0.25f to Color.Transparent, 0.55f to Color.Transparent, 1f to room.background)
        )
      )
      RoundIcon(Icons.Back, "Back", onClick = { navigation.back() }, modifier = Modifier.statusBarsPadding().padding(4.dp))
      Column(Modifier.align(Alignment.BottomStart).padding(horizontal = 20.dp)) {
        Text(
          name,
          style = Pyxee.Type.screen.copy(lineHeight = androidx.compose.ui.unit.TextUnit.Unspecified),
          autoSize = TextAutoSize.StepBased(minFontSize = 28.sp, maxFontSize = 52.sp, stepSize = 2.sp),
          color = room.text,
          maxLines = 2,
          overflow = TextOverflow.Ellipsis,
        )
        if (subtitle.isNotBlank()) Text(subtitle, style = Pyxee.Type.body, color = room.textDim, modifier = Modifier.padding(top = 2.dp))
      }
    }
    Row(Modifier.padding(start = 20.dp, top = 16.dp, bottom = 6.dp), horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically, content = actions)
  }
}
