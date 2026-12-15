package dev.pyxee.app.ui.library

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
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
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.pyxee.app.ui.common.RoundIcon
import dev.pyxee.app.ui.common.Cover
import dev.pyxee.app.ui.common.CoverCard
import dev.pyxee.app.ui.common.LocalEngine
import dev.pyxee.app.ui.common.quietly
import dev.pyxee.app.ui.common.Pill
import dev.pyxee.app.ui.common.SectionTitle
import dev.pyxee.app.ui.common.press
import dev.pyxee.app.ui.common.screenPadding
import dev.pyxee.app.ui.shell.SettingsRoute
import dev.pyxee.app.ui.shell.HistoryRoute
import dev.pyxee.app.ui.shell.LibraryRoute
import dev.pyxee.app.ui.shell.LikedRoute
import dev.pyxee.app.ui.shell.LocalNavigation
import dev.pyxee.app.ui.shell.PlaylistRoute
import dev.pyxee.app.ui.shell.ReleaseRoute
import dev.pyxee.app.ui.theme.Icons
import dev.pyxee.app.ui.theme.Pyxee
import kotlinx.coroutines.launch

/**
 * Library: liked songs and history as two large tiles, the listener's playlists, then the albums and playlists of
 * YouTube Music they saved. All of it from the library on the phone: no network.
 */
@Composable
fun LibraryScreen() {
  val room = Pyxee.room
  val engine = LocalEngine.current
  val navigation = LocalNavigation.current
  val library by engine.library.collectAsStateWithLifecycle()
  val list = rememberLazyListState()
  var naming by remember { mutableStateOf(false) }
  LaunchedEffect(navigation) { navigation.reselected.collect { if (it == LibraryRoute) list.animateScrollToItem(0) } }
  LaunchedEffect(Unit) { quietly("library") { engine.librarySnapshot() } }
  val snapshot = library
  var query by androidx.compose.runtime.saveable.rememberSaveable { mutableStateOf("") }
  val all = snapshot?.playlists.orEmpty()
  val playlists = remember(all, query) { all.filter { it.name.contains(query.trim(), ignoreCase = true) } }

  LazyColumn(Modifier.fillMaxSize(), state = list, contentPadding = screenPadding(top = 12.dp)) {
    item(key = "title") {
      Row(verticalAlignment = Alignment.CenterVertically) {
        Text("Library", style = Pyxee.Type.screen, color = room.text, modifier = Modifier.weight(1f).padding(horizontal = 20.dp, vertical = 8.dp))
        RoundIcon(Icons.Settings, "Settings", onClick = { navigation.open(SettingsRoute) }, modifier = Modifier.padding(end = 8.dp))
      }
    }
    item(key = "tiles") {
      Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Tile(Icons.HeartFilled, "Liked songs", "${snapshot?.likedKeys?.size ?: 0} songs", strong = true, modifier = Modifier.weight(1f)) { navigation.open(LikedRoute) }
        Tile(Icons.Clock, "History", "${snapshot?.historyCount ?: 0} plays", modifier = Modifier.weight(1f)) { navigation.open(HistoryRoute) }
      }
    }
    item(key = "playlists:title") { SectionTitle("Playlists") { Pill("New", onClick = { naming = true }, icon = Icons.Plus) } }
    if (all.size >= 6 || query.isNotEmpty()) item(key = "playlists:filter") {
      OutlinedTextField(query, { query = it }, singleLine = true, label = { Text("Filter playlists") },
        modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp),
        trailingIcon = if (query.isEmpty()) null else ({ RoundIcon(Icons.Close, "Clear filter", onClick = { query = "" }) }))
    }
    if (playlists.isEmpty())
      item(key = "playlists:none") {
        Text(if (query.isNotBlank()) "No matching playlists." else "Playlists you make show here. Add a song to one from its menu.", style = Pyxee.Type.body, color = room.textDim, modifier = Modifier.padding(horizontal = 20.dp, vertical = 4.dp))
      }
    items(playlists, key = { "p" + it.id }) { p ->
      Row(Modifier.fillMaxWidth().press(pressed = 0.98f) { navigation.open(PlaylistRoute(p.id, p.name)) }.padding(horizontal = 20.dp, vertical = 7.dp), verticalAlignment = Alignment.CenterVertically) {
        Cover(p.thumbnail, 56.dp, Modifier.size(56.dp), shape = Pyxee.Shape.coverSmall, placeholder = Icons.ListIcon)
        Column(Modifier.weight(1f).padding(start = 14.dp)) {
          Text(p.name, style = Pyxee.Type.title, color = room.text, maxLines = 1, overflow = TextOverflow.Ellipsis)
          Text("${p.trackCount} songs", style = Pyxee.Type.small, color = room.textDim)
        }
      }
    }
    val saved = snapshot?.savedReleases.orEmpty()
    if (saved.isNotEmpty()) {
      item(key = "saved:title") { SectionTitle("Saved from YouTube Music") }
      item(key = "saved") {
        LazyRow(contentPadding = PaddingValues(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
          items(saved, key = { it.id }) { r ->
            CoverCard(r.title, r.subtitle.ifBlank { r.artist }, r.thumbnail, onClick = { navigation.open(ReleaseRoute(r.id, r.title, r.subtitle.ifBlank { r.artist }, r.thumbnail, r.artist)) })
          }
        }
      }
    }
    snapshot?.error?.let { e -> item(key = "error") { Text("The library couldn't be opened: $e", style = Pyxee.Type.body, color = room.textDim, modifier = Modifier.padding(20.dp)) } }
  }
  if (naming) NewPlaylist(onDismiss = { naming = false })
}

/** A large tile: liked songs in the accent's gradient, history quieter. */
@Composable
private fun Tile(icon: ImageVector, title: String, subtitle: String, modifier: Modifier = Modifier, strong: Boolean = false, onClick: () -> Unit) {
  val room = Pyxee.room
  val fg = if (strong) room.onAccent else room.text
  Box(
    modifier
      .height(132.dp)
      .clip(Pyxee.Shape.surface)
      .background(if (strong) Brush.linearGradient(listOf(room.accent, room.glow)) else Brush.linearGradient(listOf(room.raised, room.surface)))
      .press(pressed = 0.96f, onClick = onClick)
      .padding(18.dp)
  ) {
    Icon(icon, null, Modifier.size(28.dp).align(Alignment.TopStart), tint = fg)
    Column(Modifier.align(Alignment.BottomStart)) {
      Text(title, style = Pyxee.Type.section, color = fg)
      Text(subtitle, style = Pyxee.Type.small, color = fg.copy(alpha = 0.8f))
    }
  }
}

@Composable
private fun NewPlaylist(onDismiss: () -> Unit) {
  val room = Pyxee.room
  val engine = LocalEngine.current
  val navigation = LocalNavigation.current
  val scope = rememberCoroutineScope()
  var name by remember { mutableStateOf("") }
  AlertDialog(
    onDismissRequest = onDismiss,
    containerColor = room.surface,
    title = { Text("New playlist", style = Pyxee.Type.section, color = room.text) },
    text = { OutlinedTextField(name, { name = it }, singleLine = true, placeholder = { Text("Name") }) },
    confirmButton = {
      TextButton(
        enabled = name.isNotBlank(),
        onClick = {
          scope.launch {
            val id = runCatching { engine.playlistCreate(name.trim()) }.getOrNull()
            onDismiss()
            if (id != null) navigation.open(PlaylistRoute(id, name.trim()))
          }
        },
      ) { Text("Make", color = room.accent) }
    },
    dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel", color = room.textDim) } },
  )
  Spacer(Modifier)
}
