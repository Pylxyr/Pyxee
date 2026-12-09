package dev.pyxee.app.proto

// The toolkit bake-off's vertical slice in Jetpack Compose (see BAKEOFF.md on the dev branch): Explore shelves, search
// and play, a persistent mini player that drags open into Now Playing, and a long cover grid. Same slice, same engine
// calls as the Flutter prototype.

import android.os.Build
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.AnchoredDraggableDefaults
import androidx.compose.foundation.gestures.AnchoredDraggableState
import androidx.compose.foundation.gestures.DraggableAnchors
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.anchoredDraggable
import androidx.compose.foundation.gestures.animateTo
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil3.compose.AsyncImage
import dev.pyxee.engine.CommandDto
import dev.pyxee.engine.Engine
import dev.pyxee.engine.EngineException
import dev.pyxee.engine.ExploreShelfDto
import dev.pyxee.engine.PlayerStateDto
import dev.pyxee.engine.SearchItemDto
import dev.pyxee.engine.TrackDto
import dev.pyxee.engine.TransportDto
import kotlin.math.roundToInt
import kotlinx.coroutines.launch

private enum class Sheet {
  Collapsed,
  Expanded,
}

private enum class Tab(val label: String) {
  Home("Home"),
  Search("Search"),
  Grid("Grid"),
}

private val MiniHeight = 72.dp

@Composable
fun ProtoApp(engine: Engine?, onDrawn: () -> Unit, startTab: String? = null) {
  MaterialTheme(colorScheme = darkColorScheme()) {
    Box(Modifier.fillMaxSize().background(Color(0xFF0E0E11))) {
      if (engine == null) {
        Text("Starting…", Modifier.align(Alignment.Center), color = Color.White)
      } else {
        Shell(engine, onDrawn, startTab)
      }
    }
  }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Shell(engine: Engine, onDrawn: () -> Unit, startTab: String?) {
  // `startTab` comes from the launch intent (`-e tab grid`): the benchmarks open a tab without tapping.
  var tab by remember { mutableStateOf(Tab.entries.firstOrNull { it.name.equals(startTab, ignoreCase = true) } ?: Tab.Home) }
  val state by engine.state.collectAsStateWithLifecycle()
  val scope = rememberCoroutineScope()
  val play: (List<TrackDto>, Int) -> Unit = { tracks, start ->
    scope.launch { runCatching { engine.dispatch(CommandDto.PlayTracks(tracks, start.toLong())) } }
  }
  LaunchedEffect(Unit) { runCatching { engine.playerState() } }

  BoxWithConstraints(Modifier.fillMaxSize()) {
    val density = LocalDensity.current
    val sheet = remember { AnchoredDraggableState(Sheet.Collapsed) }
    val navBar = with(density) { 56.dp.toPx() }
    val collapsedAt = with(density) { maxHeight.toPx() - MiniHeight.toPx() - navBar - 24.dp.toPx() }
    LaunchedEffect(collapsedAt) {
      sheet.updateAnchors(
        DraggableAnchors {
          Sheet.Collapsed at collapsedAt
          Sheet.Expanded at 0f
        }
      )
    }
    // `-e tab nowplaying`: plays the first song shelf and opens Now Playing (the idle-cost benchmark).
    if (startTab == "nowplaying") {
      LaunchedEffect(Unit) {
        val songs = runCatching { engine.explore() }.getOrNull()?.firstNotNullOfOrNull { it as? ExploreShelfDto.Songs }
        if (songs != null) {
          play(songs.tracks, 0)
          sheet.animateTo(Sheet.Expanded)
        }
      }
    }
    val progress by remember {
      derivedStateOf {
        val o = sheet.offset
        if (o.isNaN() || collapsedAt <= 0f) 0f else (1f - o / collapsedAt).coerceIn(0f, 1f)
      }
    }

    Column(Modifier.fillMaxSize().statusBarsPadding()) {
      Box(Modifier.weight(1f)) {
        when (tab) {
          Tab.Home -> Home(engine, play, onDrawn)
          Tab.Search -> Search(engine, play)
          Tab.Grid -> CoverGrid(engine)
        }
      }
      Spacer(Modifier.height(MiniHeight + 24.dp))
      Row(
        Modifier.fillMaxWidth().navigationBarsPadding().height(56.dp),
        horizontalArrangement = Arrangement.SpaceEvenly,
        verticalAlignment = Alignment.CenterVertically,
      ) {
        Tab.entries.forEach { t ->
          Text(
            t.label,
            Modifier.clip(CircleShape).clickable { tab = t }.padding(horizontal = 18.dp, vertical = 8.dp),
            color = if (t == tab) Color.White else Color(0xFF8A8A93),
            fontWeight = if (t == tab) FontWeight.SemiBold else FontWeight.Normal,
          )
        }
      }
    }

    if (state?.current != null) {
      PlayerSheet(
        engine = engine,
        state = state!!,
        progress = { progress },
        modifier =
          Modifier.offset { IntOffset(0, sheet.offset.takeUnless { it.isNaN() }?.roundToInt() ?: 0) }
            .anchoredDraggable(
              sheet,
              Orientation.Vertical,
              flingBehavior = AnchoredDraggableDefaults.flingBehavior(sheet, positionalThreshold = { it * 0.4f }),
            ),
        onTap = { scope.launch { sheet.animateTo(if (sheet.currentValue == Sheet.Collapsed) Sheet.Expanded else Sheet.Collapsed) } },
      )
    }
  }
}

@Composable
private fun Home(engine: Engine, play: (List<TrackDto>, Int) -> Unit, onDrawn: () -> Unit) {
  var shelves by remember { mutableStateOf<List<ExploreShelfDto>?>(null) }
  var error by remember { mutableStateOf<String?>(null) }
  LaunchedEffect(Unit) {
    try {
      shelves = engine.explore()
    } catch (e: EngineException) {
      error = e.message
    }
  }
  LaunchedEffect(shelves, error) { if (shelves != null || error != null) onDrawn() }
  when {
    error != null -> Text("Explore failed: $error", Modifier.padding(24.dp), color = Color.White)
    shelves == null -> Text("Loading…", Modifier.padding(24.dp), color = Color(0xFF8A8A93))
    else ->
      LazyColumn(contentPadding = PaddingValues(vertical = 16.dp)) {
        items(shelves!!, key = { it.shelfId() }) { shelf -> Shelf(shelf, play) }
      }
  }
}

private fun ExploreShelfDto.shelfId() =
  when (this) {
    is ExploreShelfDto.Albums -> id
    is ExploreShelfDto.Artists -> id
    is ExploreShelfDto.Playlists -> id
    is ExploreShelfDto.Songs -> id
  }

private data class Card(val title: String, val subtitle: String, val cover: String?)

@Composable
private fun Shelf(shelf: ExploreShelfDto, play: (List<TrackDto>, Int) -> Unit) {
  val (title, cards) =
    when (shelf) {
      is ExploreShelfDto.Songs -> shelf.title to shelf.tracks.map { Card(it.title, it.artist, it.thumbnail) }
      is ExploreShelfDto.Albums -> shelf.title to shelf.albums.map { Card(it.title, it.artist, it.thumbnail) }
      is ExploreShelfDto.Playlists -> shelf.title to shelf.playlists.map { Card(it.title, it.subtitle, it.thumbnail) }
      is ExploreShelfDto.Artists -> shelf.title to shelf.artists.map { Card(it.name, it.subtitle, it.thumbnail) }
    }
  Column(Modifier.padding(bottom = 20.dp)) {
    Text(title, Modifier.padding(horizontal = 20.dp, vertical = 8.dp), color = Color.White, fontSize = 20.sp, fontWeight = FontWeight.Bold)
    LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
      itemsIndexed(cards) { i, card ->
        Column(
          Modifier.width(148.dp).clip(RoundedCornerShape(12.dp)).clickable(enabled = shelf is ExploreShelfDto.Songs) {
            if (shelf is ExploreShelfDto.Songs) play(shelf.tracks, i)
          }
        ) {
          Cover(card.cover, Modifier.size(148.dp))
          Text(card.title, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 6.dp))
          Text(card.subtitle, color = Color(0xFF8A8A93), maxLines = 1, overflow = TextOverflow.Ellipsis, fontSize = 13.sp)
        }
      }
    }
  }
}

@Composable
private fun Cover(url: String?, modifier: Modifier) {
  AsyncImage(
    model = url,
    contentDescription = null,
    contentScale = ContentScale.Crop,
    modifier = modifier.clip(RoundedCornerShape(10.dp)).background(Color(0xFF24242B)),
  )
}

@Composable
private fun Search(engine: Engine, play: (List<TrackDto>, Int) -> Unit) {
  var query by remember { mutableStateOf("") }
  var results by remember { mutableStateOf<List<TrackDto>>(emptyList()) }
  var error by remember { mutableStateOf<String?>(null) }
  val scope = rememberCoroutineScope()
  Column(Modifier.fillMaxSize()) {
    OutlinedTextField(
      value = query,
      onValueChange = { query = it },
      singleLine = true,
      placeholder = { Text("Songs, artists, albums") },
      keyboardActions =
        androidx.compose.foundation.text.KeyboardActions(
          onSearch = {
            scope.launch {
              error = null
              try {
                results = engine.search(query).items.filterIsInstance<SearchItemDto.Track>().map { it.track }
              } catch (e: EngineException) {
                error = e.message
              }
            }
          }
        ),
      keyboardOptions = androidx.compose.foundation.text.KeyboardOptions(imeAction = androidx.compose.ui.text.input.ImeAction.Search),
      modifier = Modifier.fillMaxWidth().padding(16.dp),
    )
    error?.let { Text(it, Modifier.padding(horizontal = 20.dp), color = Color(0xFFFF8A80)) }
    LazyColumn {
      itemsIndexed(results, key = { _, t -> t.key }) { i, t ->
        Row(
          Modifier.fillMaxWidth().clickable { play(results, i) }.padding(horizontal = 16.dp, vertical = 8.dp),
          verticalAlignment = Alignment.CenterVertically,
        ) {
          Cover(t.thumbnail, Modifier.size(52.dp))
          Column(Modifier.padding(start = 12.dp)) {
            Text(t.title, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(t.artist, color = Color(0xFF8A8A93), maxLines = 1, fontSize = 13.sp)
          }
        }
      }
    }
  }
}

/** 600 covers, for scrolling at speed (the frame-timing test). */
@Composable
private fun CoverGrid(engine: Engine) {
  var covers by remember { mutableStateOf<List<String>>(emptyList()) }
  LaunchedEffect(Unit) {
    covers =
      runCatching { engine.explore() }
        .getOrDefault(emptyList())
        .flatMap { s ->
          when (s) {
            is ExploreShelfDto.Songs -> s.tracks.mapNotNull { it.thumbnail }
            is ExploreShelfDto.Albums -> s.albums.mapNotNull { it.thumbnail }
            is ExploreShelfDto.Playlists -> s.playlists.mapNotNull { it.thumbnail }
            is ExploreShelfDto.Artists -> s.artists.mapNotNull { it.thumbnail }
          }
        }
  }
  if (covers.isEmpty()) return
  LazyVerticalGrid(
    columns = GridCells.Fixed(4),
    contentPadding = PaddingValues(12.dp),
    horizontalArrangement = Arrangement.spacedBy(8.dp),
    verticalArrangement = Arrangement.spacedBy(8.dp),
    modifier = Modifier.semantics { contentDescription = "cover grid" },
  ) {
    itemsIndexed(List(600) { covers[it % covers.size] }) { _, url -> Cover(url, Modifier.fillMaxWidth().aspectRatio(1f)) }
  }
}

@Composable
private fun PlayerSheet(
  engine: Engine,
  state: PlayerStateDto,
  progress: () -> Float,
  modifier: Modifier,
  onTap: () -> Unit,
) {
  val entry = state.queue.firstOrNull { it.id == state.current } ?: return
  val track = entry.track
  val scope = rememberCoroutineScope()
  val playing = state.transport is TransportDto.Playing || state.transport is TransportDto.Loading
  Box(modifier.fillMaxSize()) {
    // The backdrop fades in as the sheet opens: the cover, blurred (API 31+; a plain scrim before).
    Box(
      Modifier.fillMaxSize().graphicsLayer { alpha = progress() }.background(Color(0xFF0E0E11))
    ) {
      if (Build.VERSION.SDK_INT >= 31) {
        AsyncImage(track.thumbnail, null, Modifier.fillMaxSize().blur(80.dp).graphicsLayer { alpha = 0.55f }, contentScale = ContentScale.Crop)
      }
      Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(Color.Transparent, Color(0xEE0E0E11)))))
    }
    // The mini player: shown while collapsed, gone when open.
    Row(
      Modifier.padding(horizontal = 10.dp)
        .fillMaxWidth()
        .height(MiniHeight)
        .graphicsLayer { alpha = 1f - progress() * 2f }
        .clip(RoundedCornerShape(18.dp))
        .background(Color(0xFF24242B))
        .clickable(onClick = onTap)
        .padding(8.dp),
      verticalAlignment = Alignment.CenterVertically,
    ) {
      Cover(track.thumbnail, Modifier.size(56.dp))
      Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
        Text(track.title, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text(track.artist, color = Color(0xFF8A8A93), maxLines = 1, fontSize = 13.sp)
      }
      Text(
        if (playing) "Pause" else "Play",
        Modifier.clip(CircleShape).clickable { scope.launch { engine.dispatch(CommandDto.Toggle) } }.padding(12.dp),
        color = Color.White,
      )
    }
    // Now Playing.
    Column(
      Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().padding(24.dp).graphicsLayer { alpha = (progress() - 0.3f) / 0.7f },
      horizontalAlignment = Alignment.CenterHorizontally,
    ) {
      Spacer(Modifier.height(32.dp))
      Cover(track.thumbnail, Modifier.fillMaxWidth().aspectRatio(1f))
      Spacer(Modifier.height(28.dp))
      Text(track.title, color = Color.White, fontSize = 24.sp, fontWeight = FontWeight.Bold, maxLines = 2)
      Text(track.artist, color = Color(0xFFB8B8C0), fontSize = 16.sp)
      Spacer(Modifier.height(20.dp))
      Seek(engine, track.durationMs ?: 0L)
      Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
        listOf("Prev" to CommandDto.Previous, (if (playing) "Pause" else "Play") to CommandDto.Toggle, "Next" to CommandDto.Next).forEach { (label, c) ->
          Text(label, Modifier.clip(CircleShape).clickable { scope.launch { engine.dispatch(c) } }.padding(16.dp), color = Color.White, fontSize = 18.sp)
        }
      }
    }
  }
}

@Composable
private fun Seek(engine: Engine, durationMs: Long) {
  val position by engine.positionMs.collectAsStateWithLifecycle()
  var dragging by remember { mutableStateOf(false) }
  var dragValue by remember { mutableFloatStateOf(0f) }
  val scope = rememberCoroutineScope()
  val max = durationMs.coerceAtLeast(1L).toFloat()
  Slider(
    value = if (dragging) dragValue else position.toFloat().coerceIn(0f, max),
    onValueChange = {
      dragging = true
      dragValue = it
    },
    onValueChangeFinished = {
      dragging = false
      scope.launch { engine.dispatch(CommandDto.Seek(dragValue.toLong())) }
    },
    valueRange = 0f..max,
  )
}
