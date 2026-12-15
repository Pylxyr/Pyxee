package dev.pyxee.app.ui.common

import android.widget.Toast
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.SheetValue
import androidx.compose.material3.rememberBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.pyxee.app.ui.shell.ArtistRoute
import dev.pyxee.app.ui.shell.LocalAppScope
import dev.pyxee.app.ui.shell.LocalNavigation
import dev.pyxee.app.ui.shell.ReleaseRoute
import dev.pyxee.app.ui.theme.Icons
import dev.pyxee.app.ui.theme.Pyxee
import dev.pyxee.engine.TrackDto
import kotlinx.coroutines.launch

/** A line a list adds to the song menu for its songs ("Remove from queue"). */
class MenuAction(val icon: ImageVector, val label: String, val run: () -> Unit)

/**
 * A song's menu, as a sheet from the bottom (within the thumb's reach): what to do with it next, its artist and
 * album, a radio from it, a playlist to put it in.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TrackMenu(track: TrackDto, onDismiss: () -> Unit, extra: List<MenuAction> = emptyList()) {
  val room = Pyxee.room
  val player = LocalPlayer.current
  val engine = LocalEngine.current
  val navigation = LocalNavigation.current
  val context = LocalContext.current
  val scope = rememberCoroutineScope()
  // Lookups that outlive the menu: it closes first, and its own scope ends with it.
  val appScope = LocalAppScope.current
  val sheet = rememberBottomSheetState(SheetValue.Hidden, setOf(SheetValue.Hidden, SheetValue.Expanded))
  val liked = track.key in likedKeys()
  var choosingPlaylist by remember { mutableStateOf(false) }
  fun close(then: () -> Unit = {}) {
    scope.launch { sheet.hide() }.invokeOnCompletion {
      onDismiss()
      then()
    }
  }
  fun say(text: String) = Toast.makeText(context, text, Toast.LENGTH_SHORT).show()

  ModalBottomSheet(onDismissRequest = onDismiss, sheetState = sheet, containerColor = room.surface, contentColor = room.text) {
    Column(Modifier.navigationBarsPadding().verticalScroll(rememberScrollState()).padding(bottom = 12.dp)) {
      Row(Modifier.padding(horizontal = 20.dp).padding(bottom = 12.dp), verticalAlignment = Alignment.CenterVertically) {
        Cover(track.thumbnail, 56.dp, Modifier.size(56.dp), shape = Pyxee.Shape.coverSmall)
        Column(Modifier.padding(start = 14.dp)) {
          Text(track.title, style = Pyxee.Type.title, color = room.text, maxLines = 2, overflow = TextOverflow.Ellipsis)
          Text(track.artist, style = Pyxee.Type.small, color = room.textDim, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
      }
      HorizontalDivider(color = room.line.copy(alpha = 0.6f))
      if (!choosingPlaylist) {
        // What the list showing the song adds first: taking it out of that list.
        for (a in extra) Item(a.icon, a.label) { close(a.run) }
        Item(Icons.Next, "Play next") { close { player.playNext(track) } }
        Item(Icons.Queue, "Add to queue") { close { player.addToQueue(track) } }
        Item(if (liked) Icons.HeartFilled else Icons.Heart, if (liked) "Remove from liked songs" else "Add to liked songs") {
          close { player.setLiked(track, !liked) }
        }
        Item(Icons.ListIcon, "Add to a playlist…") { choosingPlaylist = true }
        Item(Icons.Radio, "Start a radio") { close { player.radio(track) } }
        for (name in artistsOf(track.artist))
          Item(Icons.Person, "Go to $name") {
            close {
              appScope.launch {
                val id = runCatching { engine.artistFind(name) }.onFailure { android.util.Log.w("pyxee", "go to artist", it) }.getOrNull()
                if (id != null) navigation.open(ArtistRoute(id, name)) else say("Couldn't find $name's page")
              }
            }
          }
        track.album?.let { album ->
          Item(Icons.Disc, "Go to ${album.title}") {
            close {
              appScope.launch {
                val list = runCatching { engine.albumPlaylist(album.title, track.artist, album.id) }.getOrNull()
                if (list != null) navigation.open(ReleaseRoute(list, album.title, track.artist, track.thumbnail, track.artist))
                else say("Couldn't find this album")
              }
            }
          }
        }
      } else {
        val library by engine.library.collectAsStateWithLifecycle()
        Item(Icons.Plus, "New playlist") {
          close {
            appScope.launch {
              runCatching { engine.playlistCreate(track.title, listOf(track)) }
                .onSuccess { say("Made a playlist with this song") }
                .onFailure { say("Couldn't make the playlist") }
            }
          }
        }
        for (p in library?.playlists.orEmpty()) {
          Item(Icons.ListIcon, p.name) {
            close {
              appScope.launch {
                runCatching { engine.playlistAdd(p.id, listOf(track)) }
                  .onSuccess { r -> say(if (r.added > 0) "Added to ${p.name}" else "Already in ${p.name}") }
                  .onFailure { say("Couldn't add it") }
              }
            }
          }
        }
      }
    }
  }
}

@Composable
private fun Item(icon: ImageVector, label: String, onClick: () -> Unit) {
  val room = Pyxee.room
  Row(
    Modifier.fillMaxWidth().press(pressed = 0.985f, onClick = onClick).padding(horizontal = 24.dp, vertical = 15.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    Icon(icon, null, Modifier.size(22.dp), tint = room.textDim)
    Spacer(Modifier.width(18.dp))
    Text(label, style = Pyxee.Type.title, color = room.text, maxLines = 1, overflow = TextOverflow.Ellipsis)
  }
}

/** The artists named in a song's artist line ("Robin, HOYO-MiX & Chevy"): each has a page of their own. */
fun artistsOf(line: String): List<String> =
  line.split(Regex("""\s*,\s*|\s+&\s+|\s+(?:feat\.?|ft\.|with|x|×)\s+""", RegexOption.IGNORE_CASE))
    .map { it.trim() }
    .filter { it.isNotEmpty() }
    .distinct()
