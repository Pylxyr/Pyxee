package dev.pyxee.app.ui.search

import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.selected
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.text.input.setTextAndPlaceCursorAtEnd
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.pyxee.app.ui.common.Cover
import dev.pyxee.app.ui.common.CoverCard
import dev.pyxee.app.ui.common.Pill
import dev.pyxee.app.ui.common.ExploreFeed
import dev.pyxee.app.ui.common.ScreenHeader
import androidx.compose.foundation.border
import dev.pyxee.app.ui.common.SectionTitle
import dev.pyxee.app.ui.common.LocalEngine
import dev.pyxee.app.ui.common.LocalPlayer
import dev.pyxee.app.ui.common.RoundIcon
import dev.pyxee.app.ui.common.TrackRow
import dev.pyxee.app.ui.common.Trouble
import dev.pyxee.app.ui.common.Waiting
import dev.pyxee.app.ui.common.press
import dev.pyxee.app.ui.shell.ArtistRoute
import dev.pyxee.app.ui.shell.LocalDockClearance
import dev.pyxee.app.ui.shell.LocalNavigation
import dev.pyxee.app.ui.shell.ReleaseRoute
import dev.pyxee.app.ui.shell.SearchRoute
import dev.pyxee.app.ui.theme.Icons
import dev.pyxee.app.ui.theme.Pyxee
import dev.pyxee.engine.SearchFilterDto
import dev.pyxee.engine.SearchItemDto
import dev.pyxee.engine.TrackDto
import dev.pyxee.engine.TransportDto
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay

internal sealed interface Results {
  data object None : Results

  data object Waiting : Results

  data class Ready(val items: List<SearchItemDto>) : Results

  /** "Top": the best artists, songs and albums, asked for side by side and shown in groups. */
  data class Top(val artists: List<SearchItemDto.Artist>, val songs: List<TrackDto>, val albums: List<SearchItemDto.Album>, val missing: List<String>) : Results

  data class Failed(val message: String) : Results
}

private val Filters =
  listOf(
    SearchFilterDto.All to "Top",
    SearchFilterDto.Songs to "Songs",
    SearchFilterDto.Albums to "Albums",
    SearchFilterDto.Artists to "Artists",
    SearchFilterDto.Playlists to "Playlists",
    SearchFilterDto.Videos to "Videos",
  )

/**
 * Search: a large field at the top, YouTube Music's suggestions while typing, results grouped by kind under filter
 * chips. Tapping Search again in the dock puts the cursor back in the field.
 */
@Composable
fun SearchScreen() {
  val room = Pyxee.room
  val engine = LocalEngine.current
  val player = LocalPlayer.current
  val navigation = LocalNavigation.current
  val focus = remember { FocusRequester() }
  val keyboard = LocalSoftwareKeyboardController.current
  val focusManager = LocalFocusManager.current
  val field = rememberTextFieldState()
  val query = field.text.toString()
  var submitted by rememberSaveable { mutableStateOf("") }
  var filter by rememberSaveable { mutableStateOf(SearchFilterDto.All) }
  var results by remember { mutableStateOf<Results>(Results.None) }
  var attempt by remember { mutableIntStateOf(0) }
  var suggestions by remember { mutableStateOf<List<String>>(emptyList()) }
  val state by engine.state.collectAsStateWithLifecycle()
  val currentKey = state?.let { s -> s.queue.firstOrNull { it.id == s.current }?.track?.key }

  fun run(text: String) {
    val q = text.trim()
    if (q.isEmpty()) return
    if (field.text.toString() != q) field.setTextAndPlaceCursorAtEnd(q)
    if (submitted == q) attempt++
    submitted = q
    suggestions = emptyList()
    keyboard?.hide()
    focusManager.clearFocus()
  }
  LaunchedEffect(submitted, filter, attempt) {
    if (submitted.isEmpty()) return@LaunchedEffect
    results = Results.Waiting
    results =
      try {
        if (filter == SearchFilterDto.All) top { engine.search(submitted, it).items } else Results.Ready(engine.search(submitted, filter).items)
      } catch (e: kotlinx.coroutines.CancellationException) {
        throw e
      } catch (e: Exception) {
        Results.Failed(e.message ?: "Search failed")
      }
  }
  // Suggestions follow the typing, a moment after it pauses.
  LaunchedEffect(query) {
    if (query.isBlank() || query == submitted) {
      suggestions = emptyList()
      return@LaunchedEffect
    }
    delay(180)
    suggestions = runCatching { engine.suggest(query) }.getOrDefault(emptyList())
  }
  LaunchedEffect(navigation) { navigation.reselected.collect { if (it == SearchRoute) focus.requestFocus() } }
  // Arrived from Home's search field: the keyboard comes up here.
  LaunchedEffect(navigation.wantsTyping) {
    if (navigation.wantsTyping) {
      navigation.wantsTyping = false
      focus.requestFocus()
    }
  }

  Column(Modifier.fillMaxSize().statusBarsPadding().imePadding()) {
    ScreenHeader("Search")
    Row(
      Modifier.padding(horizontal = 16.dp, vertical = 4.dp).fillMaxWidth().height(52.dp).clip(Pyxee.Shape.pill).background(room.surface)
        .border(1.dp, room.line.copy(alpha = 0.5f), Pyxee.Shape.pill).padding(start = 18.dp, end = 4.dp),
      verticalAlignment = Alignment.CenterVertically,
    ) {
      Icon(Icons.Search, null, Modifier.size(20.dp), tint = room.textDim)
      Box(Modifier.weight(1f).padding(start = 12.dp)) {
        if (query.isEmpty()) Text("Songs, artists, a line you remember", style = Pyxee.Type.body, color = room.textDim, maxLines = 1)
        BasicTextField(
          state = field,
          lineLimits = TextFieldLineLimits.SingleLine,
          textStyle = Pyxee.Type.title.copy(color = room.text),
          cursorBrush = SolidColor(room.accent),
          keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
          onKeyboardAction = { run(field.text.toString()) },
          modifier = Modifier.fillMaxWidth().focusRequester(focus),
        )
      }
      if (query.isNotEmpty())
        RoundIcon(Icons.Close, "Clear", onClick = {
          field.clearText()
          focus.requestFocus()
        }, tint = room.textDim, size = 20.dp)
    }
    if (suggestions.isNotEmpty()) {
      LazyColumn(Modifier.fillMaxWidth().weight(1f), contentPadding = PaddingValues(top = 8.dp, bottom = LocalDockClearance.current)) {
        items(suggestions) { s ->
          Row(Modifier.fillMaxWidth().press(pressed = 0.98f) { run(s) }.padding(horizontal = 24.dp, vertical = 14.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Search, null, Modifier.size(18.dp), tint = room.textDim)
            Spacer(Modifier.width(16.dp))
            Text(s, style = Pyxee.Type.title, color = room.text, maxLines = 1, overflow = TextOverflow.Ellipsis)
          }
        }
      }
      return@Column
    }
    if (submitted.isNotEmpty()) {
      LazyRow(contentPadding = PaddingValues(horizontal = 16.dp, vertical = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        items(Filters) { (f, label) ->
          val on = f == filter
          Text(
            label,
            style = Pyxee.Type.label,
            color = if (on) room.background else room.text,
            modifier = Modifier.semantics { selected = on }.clip(Pyxee.Shape.pill).background(if (on) room.text else room.surface).press(pressed = 0.94f) { filter = f }.padding(horizontal = 16.dp, vertical = 12.dp),
          )
        }
      }
    }
    when (val r = results) {
      Results.None ->
        LazyColumn(Modifier.fillMaxWidth().weight(1f), contentPadding = PaddingValues(bottom = LocalDockClearance.current)) {
          item(key = "hint") { Hint() }
          item(key = "explore") { ExploreFeed("explore:search", charts = false) }
        }
      Results.Waiting -> Waiting()
      is Results.Failed -> Trouble(r.message, onRetry = { attempt++ })
      is Results.Top ->
        LazyColumn(Modifier.fillMaxWidth().weight(1f), contentPadding = PaddingValues(bottom = LocalDockClearance.current)) {
          if (r.missing.isNotEmpty()) {
            item { Trouble("Could not load " + r.missing.joinToString() + ".", onRetry = { attempt++ }) }
          } else if (r.artists.isEmpty() && r.songs.isEmpty() && r.albums.isEmpty())
            item { Text("Nothing found for “$submitted”.", style = Pyxee.Type.body, color = room.textDim, modifier = Modifier.padding(24.dp)) }
          r.artists.firstOrNull()?.let { a ->
            item(key = "best") { BestArtist(a) { navigation.open(ArtistRoute(a.key.removePrefix("yt-channel:"), a.name)) } }
          }
          if (r.songs.isNotEmpty()) {
            item(key = "songs:title") { SectionTitle("Songs") { Pill("All songs", onClick = { filter = SearchFilterDto.Songs }) } }
            itemsIndexed(r.songs.take(6), key = { i, t -> "s$i:${t.key}" }) { i, t ->
              TrackRow(t, onClick = { player.play(r.songs, i) }, current = t.key == currentKey, playing = state?.transport is TransportDto.Playing)
            }
          }
          if (r.albums.isNotEmpty()) {
            item(key = "albums:title") { SectionTitle("Albums") }
            item(key = "albums") {
              LazyRow(contentPadding = PaddingValues(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                items(r.albums, key = { it.key }) { a ->
                  CoverCard(a.title, a.subtitle.ifBlank { a.artist }, a.thumbnail, onClick = {
                    navigation.open(ReleaseRoute(a.key.removePrefix("yt-album:"), a.title, a.subtitle.ifBlank { a.artist }, a.thumbnail, a.artist))
                  })
                }
              }
            }
          }
          if (r.artists.size > 1) {
            item(key = "artists:title") { SectionTitle("Artists") }
            items(r.artists.drop(1).take(4), key = { "a" + it.key }) { a ->
              Result(a.name, "Artist", a.thumbnail, round = true) { navigation.open(ArtistRoute(a.key.removePrefix("yt-channel:"), a.name)) }
            }
          }
        }
      is Results.Ready -> {
        val songs = r.items.filterIsInstance<SearchItemDto.Track>().map { it.track }
        LazyColumn(Modifier.fillMaxWidth().weight(1f), contentPadding = PaddingValues(bottom = LocalDockClearance.current)) {
          if (r.items.isEmpty()) item { Text("Nothing found for “$submitted”.", style = Pyxee.Type.body, color = room.textDim, modifier = Modifier.padding(24.dp)) }
          itemsIndexed(r.items, key = { i, item -> "$i:" + item.hashCode() }) { _, item ->
            when (item) {
              is SearchItemDto.Track -> {
                val i = songs.indexOf(item.track)
                TrackRow(item.track, onClick = { player.play(songs, i) }, current = item.track.key == currentKey, playing = state?.transport is TransportDto.Playing)
              }
              is SearchItemDto.Artist ->
                Result(item.name, "Artist", item.thumbnail, round = true) {
                  navigation.open(ArtistRoute(item.key.removePrefix("yt-channel:"), item.name))
                }
              is SearchItemDto.Album ->
                Result(item.title, item.subtitle.ifBlank { item.artist }, item.thumbnail) {
                  navigation.open(ReleaseRoute(item.key.removePrefix("yt-album:"), item.title, item.subtitle.ifBlank { item.artist }, item.thumbnail, item.artist))
                }
              is SearchItemDto.Playlist ->
                Result(item.title, item.uploader, item.thumbnail) {
                  navigation.open(ReleaseRoute(item.key.removePrefix("yt-playlist:"), item.title, item.uploader, item.thumbnail))
                }
            }
          }
        }
      }
    }
  }
}

/** An artist, album or playlist among the results: opens its page. */
@Composable
private fun Result(title: String, subtitle: String, cover: String?, round: Boolean = false, onClick: () -> Unit) {
  val room = Pyxee.room
  Row(Modifier.fillMaxWidth().press(pressed = 0.98f, onClick = onClick).padding(horizontal = 20.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
    Cover(cover, 52.dp, Modifier.size(52.dp), shape = if (round) CircleShape else Pyxee.Shape.coverSmall, placeholder = if (round) Icons.Person else Icons.Disc)
    Column(Modifier.weight(1f).padding(start = 14.dp)) {
      Text(title, style = Pyxee.Type.title, color = room.text, maxLines = 1, overflow = TextOverflow.Ellipsis)
      Text(subtitle, style = Pyxee.Type.small, color = room.textDim, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
    Icon(Icons.Back, null, Modifier.size(18.dp).graphicsLayer { rotationZ = 180f }, tint = room.line)
  }
}

/** Before a search: what the field takes, then YouTube Music's moods and genres to browse. */
@Composable
private fun Hint() {
  val room = Pyxee.room
  Text(
    "Find a song by its name, a line you remember, or who sings it. Or browse a mood below.",
    style = Pyxee.Type.body,
    color = room.textDim,
    modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 12.dp),
  )
}

/** Retain successful sections and distinguish a failed request from a real empty result. */
internal suspend fun top(search: suspend (SearchFilterDto) -> List<SearchItemDto>): Results = coroutineScope {
  fun section(filter: SearchFilterDto) = async {
    try {
      search(filter)
    } catch (e: kotlinx.coroutines.CancellationException) {
      throw e
    } catch (_: Exception) {
      null
    }
  }
  val songs = section(SearchFilterDto.Songs)
  val artists = section(SearchFilterDto.Artists)
  val albums = section(SearchFilterDto.Albums)
  val missing = buildList {
    if (songs.await() == null) add("songs")
    if (artists.await() == null) add("artists")
    if (albums.await() == null) add("albums")
  }
  if (missing.size == 3) return@coroutineScope Results.Failed("Search failed. Check your connection and try again.")
  Results.Top(
    artists = artists.await().orEmpty().filterIsInstance<SearchItemDto.Artist>(),
    songs = songs.await().orEmpty().filterIsInstance<SearchItemDto.Track>().map { it.track },
    albums = albums.await().orEmpty().filterIsInstance<SearchItemDto.Album>(),
    missing = missing,
  )
}

/** The artist that best matches: a large round picture and the name in the display face. */
@Composable
private fun BestArtist(artist: SearchItemDto.Artist, onClick: () -> Unit) {
  val room = Pyxee.room
  Row(
    Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp).clip(Pyxee.Shape.surface).background(room.surface).press(pressed = 0.98f, onClick = onClick).padding(16.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    Cover(artist.thumbnail, 88.dp, Modifier.size(88.dp), shape = CircleShape, placeholder = Icons.Person)
    Column(Modifier.weight(1f).padding(start = 18.dp)) {
      Text("Artist", style = Pyxee.Type.eyebrow, color = room.accent)
      Text(artist.name, style = Pyxee.Type.section.copy(fontSize = androidx.compose.ui.unit.TextUnit(26f, androidx.compose.ui.unit.TextUnitType.Sp)), color = room.text, maxLines = 2, overflow = TextOverflow.Ellipsis)
    }
  }
}
