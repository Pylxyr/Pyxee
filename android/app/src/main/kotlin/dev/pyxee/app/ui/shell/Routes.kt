package dev.pyxee.app.ui.shell

import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSerializable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.navigation3.runtime.NavBackStack
import androidx.navigation3.runtime.NavKey
import androidx.navigation3.runtime.rememberNavBackStack
import androidx.navigation3.runtime.serialization.NavKeySerializer
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.serialization.Serializable

/** The three destinations in the dock. */
@Serializable data object HomeRoute : NavKey

@Serializable data object SearchRoute : NavKey

@Serializable data object LibraryRoute : NavKey

/** An artist's page on YouTube Music. */
@Serializable data class ArtistRoute(val id: String, val name: String) : NavKey

/**
 * An album or playlist of YouTube Music: its songs come from `playlistTracks(id)`. The rest is what the card that
 * opened it knew, shown at once while the songs load.
 */
@Serializable
data class ReleaseRoute(
  val id: String,
  val title: String,
  val subtitle: String,
  val thumbnail: String?,
  val artist: String = "",
  /** [id] is an album's page (a browse id), not its playlist: the playlist is looked up first. */
  val albumPage: Boolean = false,
) : NavKey

/** One of the listener's playlists. */
@Serializable data class PlaylistRoute(val id: Long, val name: String) : NavKey

@Serializable data object LikedRoute : NavKey

@Serializable data object HistoryRoute : NavKey

@Serializable data object SettingsRoute : NavKey

val Destinations: List<NavKey> = listOf(HomeRoute, SearchRoute, LibraryRoute)

/**
 * Where the app is: one back stack per destination, each kept while another is shown, and which destination is in
 * front. Saved with the activity (turning the phone, the process ended in the background). Back leaves a stack to its
 * root, then goes to Home, then leaves the app ("exit through home").
 */
class Navigation(private val current: MutableState<NavKey>, val stacks: Map<NavKey, NavBackStack<NavKey>>) {
  var destination: NavKey by current
    private set

  private val _reselected = MutableSharedFlow<NavKey>(extraBufferCapacity = 1)

  /** A destination tapped while already in front: its screen scrolls to the top, or its stack returns to its root. */
  val reselected: SharedFlow<NavKey> = _reselected

  /** The stacks shown, in order: Home's always first, so back ends there. */
  val inUse: List<NavKey>
    get() = if (destination == HomeRoute) listOf(HomeRoute) else listOf(HomeRoute, destination)

  fun select(to: NavKey) {
    if (to == destination) {
      val stack = stacks.getValue(to)
      if (stack.size > 1) stack.subList(1, stack.size).clear() else _reselected.tryEmit(to)
    } else destination = to
  }

  /** Search was asked for from another screen's search field: Search puts the cursor in its own, then clears this. */
  var wantsTyping by androidx.compose.runtime.mutableStateOf(false)

  /** Opens Search ready to type. */
  fun startSearch() {
    wantsTyping = true
    open(SearchRoute)
  }

  /** Set by the shell: what to do before a screen opens (Now Playing gets out of the way). */
  var beforeOpen: () -> Unit = {}

  fun open(route: NavKey) {
    beforeOpen()
    if (route in stacks) select(route) else stacks.getValue(destination).add(route)
  }

  fun back() {
    val stack = stacks.getValue(destination)
    if (stack.size > 1) stack.removeAt(stack.lastIndex) else destination = HomeRoute
  }
}

@Composable
fun rememberNavigation(start: NavKey = HomeRoute): Navigation {
  val current = rememberSerializable(stateSerializer = NavKeySerializer()) { mutableStateOf(start) }
  val home = rememberNavBackStack(HomeRoute)
  val search = rememberNavBackStack(SearchRoute)
  val library = rememberNavBackStack(LibraryRoute)
  return remember(current, home, search, library) {
    Navigation(current, mapOf(HomeRoute to home, SearchRoute to search, LibraryRoute to library))
  }
}

val LocalNavigation = staticCompositionLocalOf<Navigation> { error("no navigation") }

/**
 * A scope as long-lived as the app's UI, for work a short-lived surface starts and must not cancel by closing: a menu
 * that looks up an artist's page and then closes itself.
 */
val LocalAppScope = staticCompositionLocalOf<kotlinx.coroutines.CoroutineScope> { error("no app scope") }
