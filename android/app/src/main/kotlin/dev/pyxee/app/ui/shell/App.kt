package dev.pyxee.app.ui.shell

import androidx.compose.animation.ContentTransform
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.windowInsetsTopHeight
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.navigation3.rememberViewModelStoreNavEntryDecorator
import androidx.navigation3.runtime.NavKey
import androidx.navigation3.runtime.entryProvider
import androidx.navigation3.runtime.rememberDecoratedNavEntries
import androidx.navigation3.runtime.rememberSaveableStateHolderNavEntryDecorator
import androidx.navigation3.ui.NavDisplay
import dev.pyxee.app.ui.common.LocalEngine
import dev.pyxee.app.ui.common.quietly
import dev.pyxee.app.ui.common.LocalPlayer
import dev.pyxee.app.ui.common.rememberPlayerActions
import dev.pyxee.app.ui.detail.ArtistScreen
import dev.pyxee.app.ui.detail.HistoryScreen
import dev.pyxee.app.ui.detail.LikedScreen
import dev.pyxee.app.ui.detail.PlaylistScreen
import dev.pyxee.app.ui.detail.ReleaseScreen
import dev.pyxee.app.ui.home.HomeScreen
import dev.pyxee.app.ui.settings.SettingsScreen
import dev.pyxee.app.ui.library.LibraryScreen
import dev.pyxee.app.ui.player.PlayerLayer
import dev.pyxee.app.ui.search.SearchScreen
import dev.pyxee.app.ui.theme.Pyxee
import dev.pyxee.app.ui.theme.PyxeeTheme
import dev.pyxee.app.ui.theme.LocalBackdrop
import dev.pyxee.app.ui.theme.backdropSource
import dev.pyxee.app.ui.theme.rememberBackdrop
import androidx.compose.ui.platform.LocalContext
import dev.pyxee.app.settings.LocalSettings
import dev.pyxee.app.settings.Look
import dev.pyxee.app.settings.Settings
import dev.pyxee.app.ui.theme.LocalGlassOn
import dev.pyxee.app.ui.theme.LocalLook
import dev.pyxee.app.ui.theme.LocalRoomStyle
import dev.pyxee.app.ui.theme.RoomStyle
import dev.pyxee.app.ui.theme.rememberCoverRoom
import dev.pyxee.engine.Engine

/** How far the dock reaches up from the bottom of the screen: lists end this far up, so their last row clears it. */
val LocalDockClearance = staticCompositionLocalOf { 0.dp }

/**
 * The dock's sizes: one sheet across the bottom of the screen, its top corners rounded, the song over the destinations.
 * [margin] is the room left at its sides (none: the sheet is the bottom edge of the app, the gesture bar on it).
 */
object Dock {
  val nav = 60.dp
  val mini = 64.dp
  val margin = 0.dp
}

/**
 * The app: the room (colours from the playing cover), the three destinations with their own back stacks, and the
 * dock that drags up into Now Playing. Edge to edge: screens scroll under the status bar (a scrim keeps its icons
 * readable) and under the dock.
 */
@Composable
fun PyxeeApp(engine: Engine, start: NavKey = HomeRoute, openPlayer: Boolean = false, onDrawn: () -> Unit = {}) {
  val state by engine.state.collectAsStateWithLifecycle()
  val current = state?.let { s -> s.queue.firstOrNull { it.id == s.current }?.track }
  val settings = Settings.get(LocalContext.current)
  val appScope = rememberCoroutineScope()
  val style = RoomStyle(settings.colouring, settings.hue, black = settings.trueBlack || settings.look == Look.Ink)
  val room = rememberCoverRoom(current?.thumbnail, style = style)
  // Glass only in its own look, and not when the phone needs lighter effects: then nothing is recorded for it.
  val glassOn = settings.look == Look.Glass && !settings.lightEffects
  val navigation = rememberNavigation(start)
  val player = rememberPlayerActions(engine)
  LaunchedEffect(engine) {
    quietly("state") { engine.playerState() }
    quietly("library") { engine.librarySnapshot() }
  }
  PyxeeTheme(room) {
    CompositionLocalProvider(
      LocalEngine provides engine,
      LocalPlayer provides player,
      LocalNavigation provides navigation,
      LocalAppScope provides appScope,
      LocalNotices provides remember { NoticeBoard() },
      LocalSettings provides settings,
      LocalRoomStyle provides style,
      LocalGlassOn provides glassOn,
      LocalLook provides settings.look,
    ) {
      val density = LocalDensity.current
      val bottomInset = with(density) { WindowInsets.navigationBars.getBottom(this).toDp() }
      val clearance: Dp = bottomInset + Dock.margin + Dock.nav + (if (current != null) Dock.mini else 0.dp) + 16.dp
      val backdrop = rememberBackdrop()
      Box(Modifier.fillMaxSize().background(Pyxee.room.background)) {
        // Everything the dock floats over is the backdrop its glass shows.
        Box(Modifier.fillMaxSize().backdropSource(backdrop, glassOn)) {
          Glow()
          CompositionLocalProvider(LocalDockClearance provides clearance) { Screens(navigation, onDrawn) }
          StatusScrim()
          DockScrim(height = clearance - 16.dp - (if (current != null) Dock.mini / 2 else Dock.nav / 2))
        }
        CompositionLocalProvider(LocalBackdrop provides backdrop.takeIf { glassOn }) { PlayerLayer(state, navigation, openAtStart = openPlayer) }
        Notices(clearance)
      }
    }
  }
}

/** The room's light from above: the cover's colour, fading into the background. */
@Composable
private fun Glow() {
  val room = Pyxee.room
  Box(Modifier.fillMaxWidth().height(440.dp).background(Brush.verticalGradient(listOf(room.glow.copy(alpha = 0.55f), room.glow.copy(alpha = 0.12f), Color.Transparent))))
}

/** Keeps the status bar's icons readable over whatever scrolls under it. */
@Composable
private fun StatusScrim() {
  val room = Pyxee.room
  Box(
    Modifier.fillMaxWidth()
      .windowInsetsTopHeight(WindowInsets.statusBars)
      .background(Brush.verticalGradient(listOf(room.background.copy(alpha = 0.9f), room.background.copy(alpha = 0.6f))))
  )
}

@Composable
private fun Screens(navigation: Navigation, onDrawn: () -> Unit) {
  val provider =
    entryProvider<NavKey> {
      entry<HomeRoute> { HomeScreen(onDrawn) }
      entry<SearchRoute> { SearchScreen() }
      entry<LibraryRoute> { LibraryScreen() }
      entry<ArtistRoute> { ArtistScreen(it) }
      entry<ReleaseRoute> { ReleaseScreen(it) }
      entry<PlaylistRoute> { PlaylistScreen(it) }
      entry<LikedRoute> { LikedScreen() }
      entry<HistoryRoute> { HistoryScreen() }
      entry<SettingsRoute> { SettingsScreen() }
    }
  // Each stack keeps its screens' state (scroll, loaded answers) while another destination is in front.
  val decorated =
    navigation.stacks.mapValues { (_, stack) ->
      rememberDecoratedNavEntries(
        backStack = stack,
        entryDecorators = listOf(rememberSaveableStateHolderNavEntryDecorator(), rememberViewModelStoreNavEntryDecorator()),
        entryProvider = provider,
      )
    }
  val entries = navigation.inUse.flatMap { decorated.getValue(it) }
  val forward: ContentTransform =
    (slideInHorizontally(Pyxee.Motion.slide) { it / 4 } + fadeIn(Pyxee.Motion.fade())) togetherWith
      (slideOutHorizontally(Pyxee.Motion.slide) { -it / 10 } + fadeOut(Pyxee.Motion.fade()))
  val backward: ContentTransform =
    (slideInHorizontally(Pyxee.Motion.slide) { -it / 10 } + fadeIn(Pyxee.Motion.fade())) togetherWith
      (slideOutHorizontally(Pyxee.Motion.slide) { it / 4 } + fadeOut(Pyxee.Motion.fade()))
  NavDisplay(
    entries = entries,
    onBack = { navigation.back() },
    transitionSpec = { forward },
    popTransitionSpec = { backward },
    predictivePopTransitionSpec = {
      (fadeIn(Pyxee.Motion.fade())) togetherWith (scaleOut(targetScale = 0.9f) + fadeOut())
    },
  )
}
