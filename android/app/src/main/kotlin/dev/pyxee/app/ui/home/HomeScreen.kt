package dev.pyxee.app.ui.home

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.pyxee.app.ui.common.Bars
import dev.pyxee.app.ui.common.Cover
import dev.pyxee.app.ui.common.ExploreFeed
import dev.pyxee.app.ui.common.LocalEngine
import dev.pyxee.app.ui.common.LocalPlayer
import dev.pyxee.app.ui.common.Loadable
import dev.pyxee.app.ui.common.MenuAction
import dev.pyxee.app.ui.common.RoundIcon
import dev.pyxee.app.ui.common.SectionTitle
import dev.pyxee.app.ui.common.SongCard
import dev.pyxee.app.ui.common.TrackMenu
import dev.pyxee.app.ui.common.Trouble
import dev.pyxee.app.ui.common.artistsOf
import dev.pyxee.app.ui.common.press
import dev.pyxee.app.ui.common.rememberLoad
import dev.pyxee.app.ui.shell.ArtistRoute
import dev.pyxee.app.ui.shell.HomeRoute
import dev.pyxee.app.ui.shell.LocalDockClearance
import dev.pyxee.app.ui.shell.LocalNavigation
import dev.pyxee.app.ui.shell.LocalNotices
import dev.pyxee.app.ui.shell.SettingsRoute
import dev.pyxee.app.ui.theme.Icons
import dev.pyxee.app.ui.theme.Pyxee
import dev.pyxee.engine.ArtistRefDto
import dev.pyxee.engine.ExploreShelfDto
import dev.pyxee.engine.TrackDto
import dev.pyxee.engine.TransportDto
import java.time.LocalDate
import java.time.LocalTime
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import kotlinx.coroutines.launch

/**
 * Home opens on a stage: the last song played, its cover across the top of the screen under the status bar, with Play
 * and Radio (YouTube's mix from that song). Under it, what grows from the listener's own listening, as grids and lists
 * rather than rows to swipe: "More like" the artist just played (four songs, two to a row), the songs to jump back
 * into, the songs on repeat (numbered), the artists they play, and more mixes. All of it but the mixes comes from the
 * library on the phone, so it shows at once.
 *
 * The first start is not left empty: the stage shows the artist the charts play most, and YouTube Music's charts,
 * moods and genres follow. They stay under the listener's own sections until six songs have been played, then go. One
 * song is enough for the page to lean towards it: its mix comes first.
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
    MenuAction(Icons.Close, "Remove from On repeat") {
      scope.launch {
        if (runCatching { engine.picksHide(track.key) }.isSuccess)
          notices.post("Removed ${track.title} from On repeat") { engine.picksUnhide(track.key) }
      }
    }
  fun outOfLately(track: TrackDto) =
    MenuAction(Icons.Close, "Remove from Played lately") {
      scope.launch {
        val plays = runCatching { engine.historyRemove(track.key) }.getOrNull() ?: return@launch
        notices.post("Removed ${track.title} from Played lately") { engine.historyRestore(plays) }
      }
    }

  val h = (home as? Loadable.Ready)?.value
  // The song in the player counts at once, before the history has it (a song is in the history once it has played a while).
  val state by engine.state.collectAsStateWithLifecycle()
  val playing = state?.let { s -> s.queue.firstOrNull { it.id == s.current }?.track }
  val recent = h?.recent.orEmpty().ifEmpty { listOfNotNull(playing) }
  val fresh = h != null && recent.isEmpty() && h.quickPicks.isEmpty()

  LazyColumn(Modifier.fillMaxSize(), state = list, contentPadding = PaddingValues(bottom = LocalDockClearance.current)) {
    item(key = "stage", contentType = "stage") { if (fresh) ChartStage() else Stage(recent, null) }
    if (home is Loadable.Failed) item(key = "failure") { Trouble(home.message, refreshHome) }
    if (h == null) return@LazyColumn
    if (fresh) {
      item(key = "start") { StartHere() }
      item(key = "explore") { ExploreFeed("explore:home", skipFirstArtist = true) }
      return@LazyColumn
    }
    val artists = yourArtists(recent + h.quickPicks)
    // Artists of one song share its seed, and so its mix: show that mix once (and keep the list's keys unique).
    val mixes = artists.distinctBy { it.seed.key }
    mixes.firstOrNull()?.let { a -> item(key = "mix:" + a.seed.key, contentType = "mix") { MixMosaic(a) } }
    val back = recent.drop(1)
    if (back.isNotEmpty()) {
      item(key = "recent:title", contentType = "section") { SectionTitle("Jump back in") }
      item(key = "recent", contentType = "recent") { JumpBackIn(back.take(6), back, ::outOfLately) }
    }
    if (h.quickPicks.size >= 2) {
      item(key = "picks:title", contentType = "section") { SectionTitle("On repeat") }
      item(key = "picks", contentType = "picks") { OnRepeat(h.quickPicks.take(5), ::outOfPicks) }
    }
    // Artists from at least two songs: the credits of one song alone would be one cover, repeated.
    if (artists.distinctBy { it.seed.key }.size >= 2) {
      item(key = "artists:title", contentType = "section") { SectionTitle("Your artists") }
      item(key = "artists", contentType = "artists") { ArtistRow(artists) }
    }
    mixes.drop(1).take(2).forEach { a -> item(key = "mix:" + a.seed.key, contentType = "mix") { MixMosaic(a) } }
    // Little listening yet: Home would end after a few rows, so YouTube Music's charts and genres follow until there is more.
    if (recent.size < 6) item(key = "explore") { ExploreFeed("explore:home") }
    if (back.size > 6) {
      item(key = "lately:title", contentType = "section") { SectionTitle("Played lately") }
      item(key = "lately", contentType = "shelf") {
        LazyRow(contentPadding = PaddingValues(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
          itemsIndexed(back.drop(6), key = { _, t -> t.key }) { i, t -> SongCard(back, i + 6, size = 128.dp, menuExtra = listOf(outOfLately(t))) }
        }
      }
    }
  }
}

/** The first start's stage: the artist the charts play most (the same answer, and request, as the charts below). */
@Composable
private fun ChartStage() {
  val (charts, _) = rememberLoad("explore:home:charts") { it.charts() }
  val artist = (charts as? Loadable.Ready)?.value?.shelves?.filterIsInstance<ExploreShelfDto.Artists>()?.firstOrNull()?.artists?.firstOrNull()
  Stage(emptyList(), artist)
}

/**
 * The top of Home: a picture across the screen (the last song's cover; on a first start the artist the charts play
 * most), fading into the room, with the day and the ways to Search and Settings over it, and what to do at its foot.
 */
@Composable
private fun Stage(recent: List<TrackDto>, chartArtist: ArtistRefDto?) {
  val room = Pyxee.room
  val navigation = LocalNavigation.current
  val player = LocalPlayer.current
  val engine = LocalEngine.current
  val scope = rememberCoroutineScope()
  val track = recent.firstOrNull()
  val (inPlayer, sounding) = track?.let { isCurrent(it) } ?: (false to false)
  val top = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
  val picture = track?.thumbnail ?: chartArtist?.thumbnail
  BoxWithConstraints(Modifier.fillMaxWidth().height(top + 420.dp)) {
    if (picture != null) Cover(picture, maxWidth, Modifier.fillMaxSize(), shape = RectangleShape)
    Box(
      Modifier.matchParentSize().background(
        Brush.verticalGradient(
          0f to room.background.copy(alpha = 0.7f),
          0.22f to room.background.copy(alpha = 0.05f),
          0.5f to room.background.copy(alpha = 0.25f),
          0.82f to room.background.copy(alpha = 0.9f),
          1f to room.background,
        )
      )
    )
    Row(Modifier.fillMaxWidth().padding(top = top + 8.dp, start = 20.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
      Column(Modifier.weight(1f)) {
        Text(today(), style = Pyxee.Type.eyebrow, color = room.text.copy(alpha = 0.8f), maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text(partOfDay(), style = Pyxee.Type.section, color = room.text, modifier = Modifier.semantics { heading() })
      }
      RoundIcon(Icons.Search, "Search", onClick = navigation::startSearch)
      RoundIcon(Icons.Settings, "Settings", onClick = { navigation.open(SettingsRoute) })
    }
    Column(Modifier.align(Alignment.BottomStart).fillMaxWidth().padding(horizontal = 20.dp)) {
      val (eyebrow, title, line) =
        when {
          track != null -> Triple(if (sounding) "Playing now" else "Pick up where you left off", track.title, track.artist)
          chartArtist != null -> Triple("Most played near you", chartArtist.name, chartArtist.subtitle)
          else -> Triple("Welcome", "Pyxee", "Music from YouTube, played your way")
        }
      Text(eyebrow, style = Pyxee.Type.eyebrow, color = room.accent)
      Text(
        title,
        style = Pyxee.Type.poster.copy(fontSize = 38.sp, lineHeight = 40.sp),
        color = room.text,
        maxLines = 2,
        overflow = TextOverflow.Ellipsis,
        modifier = Modifier.padding(top = 4.dp),
      )
      Text(line, style = Pyxee.Type.body, color = room.textDim, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 2.dp))
      Row(Modifier.padding(top = 16.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        when {
          track != null -> {
            // The song already in the player resumes where it stopped instead of starting over.
            if (!sounding) StageButton(Icons.Play, "Play", strong = true) { if (inPlayer) player.toggle() else player.play(recent, 0) }
            StageButton(Icons.Radio, "Radio", strong = sounding) {
              scope.launch {
                val mix = runCatching { engine.related(track.key, 30) }.getOrNull().orEmpty().filter { it.key != track.key }
                player.play(listOf(track) + mix, 0)
              }
            }
          }
          chartArtist != null -> StageButton(Icons.Person, "Open artist", strong = true) { navigation.open(ArtistRoute(chartArtist.id, chartArtist.name)) }
          else -> StageButton(Icons.Search, "Search", strong = true, onClick = navigation::startSearch)
        }
      }
    }
  }
}

@Composable
private fun StageButton(icon: ImageVector, label: String, strong: Boolean = false, onClick: () -> Unit) {
  val room = Pyxee.room
  val fg = if (strong) room.onAccent else room.text
  Row(
    Modifier.height(48.dp).clip(Pyxee.Shape.pill)
      .then(if (strong) Modifier.background(room.accent) else Modifier.border(1.dp, room.text.copy(alpha = 0.35f), Pyxee.Shape.pill))
      .press(pressed = 0.95f, label = label, onClick = onClick)
      .padding(start = 18.dp, end = 22.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    Icon(icon, null, Modifier.size(20.dp), tint = fg)
    Spacer(Modifier.width(8.dp))
    Text(label, style = Pyxee.Type.title.copy(fontWeight = FontWeight.SemiBold), color = fg)
  }
}

/** The first start: what Home will become, said once, above YouTube Music's charts and genres. */
@Composable
private fun StartHere() {
  val room = Pyxee.room
  Text(
    "Play anything here or search for a song. What you play makes this page yours: songs to return to, the ones on repeat and mixes from your artists.",
    style = Pyxee.Type.body,
    color = room.textDim,
    modifier = Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, top = 8.dp),
  )
}

/**
 * Songs played before the last one, two to a row: a small cover and the title, a tap plays from there on. The one
 * playing shows its bars; a long press opens its menu, which can take it out of the history.
 */
@Composable
private fun JumpBackIn(shown: List<TrackDto>, all: List<TrackDto>, remove: (TrackDto) -> MenuAction) {
  Column(Modifier.padding(horizontal = 20.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
    shown.chunked(2).forEachIndexed { row, pair ->
      Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        pair.forEachIndexed { col, _ -> RecentTile(all, row * 2 + col, remove, Modifier.weight(1f)) }
        if (pair.size == 1) Spacer(Modifier.weight(1f))
      }
    }
  }
}

/** Whether [track] is the song in the player. */
@Composable
private fun isCurrent(track: TrackDto): Pair<Boolean, Boolean> {
  val state by LocalEngine.current.state.collectAsStateWithLifecycle()
  val current = state?.let { s -> s.queue.firstOrNull { it.id == s.current }?.track?.key } == track.key
  return current to (state?.transport is TransportDto.Playing)
}

@Composable
private fun RecentTile(tracks: List<TrackDto>, index: Int, remove: (TrackDto) -> MenuAction, modifier: Modifier) {
  val room = Pyxee.room
  val player = LocalPlayer.current
  val track = tracks[index]
  val (current, playing) = isCurrent(track)
  var menu by remember { mutableStateOf(false) }
  Row(
    modifier.height(56.dp).clip(Pyxee.Shape.card).background(room.surface)
      .press(pressed = 0.97f, label = "Play ${track.title}", onLongClick = { menu = true }) { player.play(tracks, index) },
    verticalAlignment = Alignment.CenterVertically,
  ) {
    Box {
      Cover(track.thumbnail, 56.dp, Modifier.size(56.dp), shape = RectangleShape)
      if (current) Bars(playing, Modifier.align(Alignment.Center))
    }
    Text(
      track.title,
      style = Pyxee.Type.small.copy(fontWeight = FontWeight.Medium),
      color = if (current) room.accent else room.text,
      maxLines = 2,
      overflow = TextOverflow.Ellipsis,
      modifier = Modifier.weight(1f).padding(horizontal = 10.dp),
    )
  }
  if (menu) TrackMenu(track, onDismiss = { menu = false }, extra = listOf(remove(track)))
}

/** The songs played most lately, numbered like a chart of the listener's own. */
@Composable
private fun OnRepeat(tracks: List<TrackDto>, remove: (TrackDto) -> MenuAction) {
  Column { tracks.indices.forEach { i -> Numbered(tracks, i, remove) } }
}

@Composable
private fun Numbered(tracks: List<TrackDto>, index: Int, remove: (TrackDto) -> MenuAction) {
  val room = Pyxee.room
  val player = LocalPlayer.current
  val track = tracks[index]
  val (current, playing) = isCurrent(track)
  var menu by remember { mutableStateOf(false) }
  Row(
    Modifier.fillMaxWidth().height(68.dp).press(pressed = 0.98f, label = "Play ${track.title}", onLongClick = { menu = true }) { player.play(tracks, index) }
      .padding(horizontal = 20.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    Text(
      "${index + 1}",
      style = Pyxee.Type.poster.copy(fontSize = 28.sp, lineHeight = 30.sp),
      color = if (current) room.accent else room.textDim.copy(alpha = 0.7f),
      modifier = Modifier.width(36.dp),
    )
    Box {
      Cover(track.thumbnail, 52.dp, Modifier.size(52.dp), shape = Pyxee.Shape.coverSmall)
      if (current) Bars(playing, Modifier.align(Alignment.Center))
    }
    Column(Modifier.weight(1f).padding(start = 14.dp)) {
      Text(track.title, style = Pyxee.Type.title, color = if (current) room.accent else room.text, maxLines = 1, overflow = TextOverflow.Ellipsis)
      Text(track.artist, style = Pyxee.Type.small, color = room.textDim, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
  }
  if (menu) TrackMenu(track, onDismiss = { menu = false }, extra = listOf(remove(track)))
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
 * "More like" an artist: YouTube's mix seeded from the listener's newest song by them, its first four songs two to a
 * row, and Play all for the whole mix. Quiet when it cannot load: Home has enough without it.
 */
@Composable
private fun MixMosaic(artist: YourArtist) {
  val room = Pyxee.room
  val player = LocalPlayer.current
  val (mix, _) = rememberLoad("mix:" + artist.seed.key) { it.related(artist.seed.key, 20) }
  val tracks = (mix as? Loadable.Ready)?.value ?: return
  if (tracks.size < 4) return
  Column {
    SectionTitle("More like ${artist.name}") {
      Text(
        "Play all",
        style = Pyxee.Type.title,
        color = room.accent,
        modifier = Modifier.clip(Pyxee.Shape.pill).press(label = "Play all of More like ${artist.name}") { player.play(tracks, 0) }
          .padding(horizontal = 12.dp, vertical = 14.dp),
      )
    }
    BoxWithConstraints(Modifier.fillMaxWidth().padding(horizontal = 20.dp)) {
      val cell = (maxWidth - 12.dp) / 2
      Column(verticalArrangement = Arrangement.spacedBy(18.dp)) {
        (0 until 4).chunked(2).forEach { pair ->
          Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) { pair.forEach { i -> SongCard(tracks, i, size = cell) } }
        }
      }
    }
  }
}

/** The part of the day, said plainly. */
private fun partOfDay(): String =
  when (LocalTime.now().hour) {
    in 5..11 -> "This morning"
    in 12..16 -> "This afternoon"
    in 17..21 -> "This evening"
    else -> "Tonight"
  }

/** The date over the part of the day, as the phone's language writes it: Wednesday, 16 December 2026. */
private fun today(): String = LocalDate.now().format(DateTimeFormatter.ofLocalizedDate(FormatStyle.FULL))
