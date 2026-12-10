package dev.pyxee.app.ui.player

import androidx.compose.runtime.setValue
import androidx.compose.runtime.mutableStateOf
import dev.pyxee.app.ui.common.TrackMenu
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.SideEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.navigationevent.NavigationEventInfo
import androidx.navigationevent.NavigationEventTransitionState
import androidx.navigationevent.compose.NavigationBackHandler
import androidx.navigationevent.compose.rememberNavigationEventState
import dev.pyxee.app.ui.common.LocalEngine
import dev.pyxee.app.ui.common.LocalPlayer
import dev.pyxee.app.ui.common.RoundIcon
import dev.pyxee.app.ui.common.press
import dev.pyxee.app.ui.shell.Destinations
import dev.pyxee.app.ui.shell.Dock
import dev.pyxee.app.ui.shell.HomeRoute
import dev.pyxee.app.ui.shell.LibraryRoute
import dev.pyxee.app.ui.shell.Navigation
import dev.pyxee.app.ui.shell.SearchRoute
import dev.pyxee.app.ui.theme.Glass
import dev.pyxee.app.ui.theme.Icons
import dev.pyxee.app.ui.theme.LocalBackdrop
import dev.pyxee.app.ui.theme.backdropSource
import androidx.compose.foundation.layout.statusBars
import dev.pyxee.app.settings.LocalSettings
import dev.pyxee.app.settings.Look
import dev.pyxee.app.ui.theme.LocalGlassOn
import dev.pyxee.app.ui.theme.rememberBackdrop
import dev.pyxee.app.ui.theme.Pyxee
import dev.pyxee.engine.PlayerStateDto
import dev.pyxee.engine.TransportDto
import kotlin.math.roundToInt
import kotlinx.coroutines.launch

private enum class Sheet {
  Collapsed,
  Expanded,
}

/**
 * The dock and Now Playing, one surface. Collapsed, it is a capsule above the gesture bar: the song on top, the three
 * destinations under it. Dragged or tapped, the song's part grows to fill the screen and becomes Now Playing while the
 * destinations sink away. Back (with the predictive gesture: the page follows the finger) brings it down again.
 *
 * Positions are read in the layout and draw phases only, so the drag moves frames, not compositions.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun PlayerLayer(state: PlayerStateDto?, navigation: Navigation, openAtStart: Boolean) {
  val room = Pyxee.room
  val scope = rememberCoroutineScope()
  val density = LocalDensity.current
  val entry = state?.let { s -> s.queue.firstOrNull { it.id == s.current } }
  val sheet = remember { AnchoredDraggableState(Sheet.Collapsed) }
  val back = rememberNavigationEventState(NavigationEventInfo.None)
  val backdrop = LocalBackdrop.current
  val light = rememberBackdrop()
  val glassOn = LocalGlassOn.current
  val player = LocalPlayer.current
  val backProgress by remember {
    derivedStateOf { (back.transitionState as? NavigationEventTransitionState.InProgress)?.latestEvent?.progress ?: 0f }
  }
  SideEffect { navigation.beforeOpen = { scope.launch { sheet.animateTo(Sheet.Collapsed) } } }

  val settings = LocalSettings.current
  val look = settings.look
  // Light effects: no blur, no drifting outline, a still seek line.
  val calm = settings.lightEffects
  val pulse = rememberPulse(active = state?.transport is TransportDto.Playing && settings.reactiveSeek && !calm)
  CompositionLocalProvider(LocalPulse provides pulse) {
  BoxWithConstraints(Modifier.fillMaxSize()) {
    val full = constraints.maxHeight.toFloat()
    val width = constraints.maxWidth.toFloat()
    val bottomInset = WindowInsets.navigationBars.getBottom(density).toFloat()
    val statusTop = WindowInsets.statusBars.getTop(density).toFloat()
    val margin = with(density) { Dock.margin.toPx() }
    val navH = with(density) { Dock.nav.toPx() }
    val miniH = with(density) { Dock.mini.toPx() }
    val dockBottom = full - bottomInset - margin
    val collapsedTop = dockBottom - navH - miniH
    LaunchedEffect(collapsedTop) {
      sheet.updateAnchors(
        DraggableAnchors {
          Sheet.Collapsed at collapsedTop
          Sheet.Expanded at 0f
        }
      )
    }
    if (openAtStart && entry != null) LaunchedEffect(Unit) { sheet.animateTo(Sheet.Expanded) }
    // 0: the dock; 1: Now Playing.
    val progress: () -> Float = {
      val o = sheet.offset
      if (o.isNaN() || collapsedTop <= 0f) 0f else (1f - o / collapsedTop).coerceIn(0f, 1f)
    }
    val open by remember { derivedStateOf { progress() > 0.01f } }
    val expanded = sheet.targetValue == Sheet.Expanded
    // The lyrics in place of the cover, kept from song to song until closed; closed with Now Playing.
    var lyricsView by rememberSaveable { mutableStateOf(false) }
    var coverMenu by remember { mutableStateOf(false) }
    LaunchedEffect(expanded) { if (!expanded) lyricsView = false }
    val veil by animateFloatAsState(if (lyricsView) 1f else 0f, Pyxee.Motion.spatial(), label = "veil")

    // One handler: back closes the lyrics first, then Now Playing.
    NavigationBackHandler(
      state = back,
      isBackEnabled = entry != null && expanded,
      onBackCompleted = { if (lyricsView) lyricsView = false else scope.launch { sheet.animateTo(Sheet.Collapsed) } },
    )

    // Nothing playing: the destinations' capsule stands alone.
    if (entry == null) {
      NavCapsule(
        navigation = navigation,
        alone = true,
        modifier =
          Modifier.layout { m, c ->
            val p = m.measure(Constraints.fixed((width - 2 * margin).roundToInt(), navH.roundToInt()))
            layout(c.maxWidth, c.maxHeight) { p.placeRelative(margin.roundToInt(), (dockBottom - navH).roundToInt()) }
          },
      )
    }

    if (entry != null) {
      val corner = with(density) { 26.dp.toPx() }
      val thumb = with(density) { 48.dp.toPx() }
      val thumbLeft = with(density) { 10.dp.toPx() }
      val thumbTop = (miniH - thumb) / 2
      val frame = remember(look, width, statusTop, density) { artFrame(look, width, statusTop, density) }
      Box(
        Modifier.layout { m, c ->
            val p = progress()
            val left = lerp(margin, 0f, p)
            val top = lerp(collapsedTop, 0f, p)
            // Collapsed, the surface reaches under the destinations (one capsule); they are drawn over it.
            val bottom = lerp(dockBottom, full, p)
            val placeable = m.measure(Constraints.fixed((width - 2 * left).roundToInt(), (bottom - top).roundToInt()))
            layout(c.maxWidth, c.maxHeight) { placeable.placeRelative(left.roundToInt(), top.roundToInt()) }
          }
          .graphicsLayer {
            val p = progress()
            val b = backProgress
            shape = RoundedCornerShape(lerp(corner, 0f, p) + b * corner * 1.2f)
            clip = true
            scaleX = 1f - b * 0.08f
            scaleY = 1f - b * 0.08f
            translationY = b * 60.dp.toPx()
            transformOrigin = androidx.compose.ui.graphics.TransformOrigin(0.5f, 1f)
          }
          .drawWithContent {
            val p = progress()
            drawContent()
            if (p < 1f) {
              val r = lerp(corner, 0f, p)
              drawRoundRect(
                room.line.copy(alpha = 0.18f * (1f - p)),
                cornerRadius = androidx.compose.ui.geometry.CornerRadius(r),
                style = androidx.compose.ui.graphics.drawscope.Stroke(1.dp.toPx()),
              )
            }
          }
          .anchoredDraggable(
            sheet,
            Orientation.Vertical,
            flingBehavior = AnchoredDraggableDefaults.flingBehavior(sheet, positionalThreshold = { it * 0.35f }),
          )
      ) {
        val transport = state.transport
        val playing = transport is TransportDto.Playing
        val loading = isWaiting(transport)
        val status = statusLine(state)
        Glass(
          backdrop,
          corner = { lerp(corner, 0f, progress()) },
          tint = room.surface,
          opacity = { (progress() * 2.2f).coerceIn(0f, 1f) },
          modifier = Modifier.matchParentSize(),
        )
        // The light behind Now Playing and the cover, recorded so the glass over them can bend them.
        Box(Modifier.matchParentSize().backdropSource(light, glassOn)) {
          if (open) NowPlayingStage(entry.track, progress, look, calm)
          HeroCover(
            entry.track,
            rect = {
              val p = progress()
              val to = frame.rect
              Rect(lerp(thumbLeft, to.left, p), lerp(thumbTop, to.top, p), lerp(thumbLeft + thumb, to.right, p), lerp(thumbTop + thumb, to.bottom, p))
            },
            progress = progress,
            swipeable = expanded,
            onNext = player::next,
            onPrevious = player::previous,
            look = look,
            playing = playing,
            calm = calm,
            veil = { veil },
            onTap = { lyricsView = !lyricsView },
            onLongPress = { coverMenu = true },
          )
          if (look == Look.Vinyl && open)
            VinylRing(
              rect = { frame.rect },
              alpha = { ((progress() - 0.6f) / 0.4f).coerceIn(0f, 1f) },
              durationMs = entry.track.durationMs ?: 0L,
              modifier = Modifier.matchParentSize(),
            )
        }
        Mini(
          entry.track,
          status = status,
          playing = playing,
          loading = loading,
          durationMs = entry.track.durationMs ?: 0L,
          modifier = Modifier.graphicsLayer { alpha = (1f - progress() * 3f).coerceIn(0f, 1f) },
          enabled = !expanded,
          onOpen = { scope.launch { sheet.animateTo(Sheet.Expanded) } },
        )
        if (open)
          NowPlaying(
            state,
            entry,
            playing,
            loading,
            progress,
            contentTop = with(density) { frame.contentTop.toDp() },
            glass = if (glassOn) light else null,
            onCollapse = { scope.launch { sheet.animateTo(Sheet.Collapsed) } },
            lyricsView = lyricsView,
            onLyricsView = { lyricsView = it },
          )
      }
      if (coverMenu) TrackMenu(entry.track, onDismiss = { coverMenu = false })
      // The destinations, over the surface: one capsule with the song while collapsed, sinking away as it opens.
      NavCapsule(
        navigation = navigation,
        alone = false,
        modifier =
          Modifier.layout { m, c ->
            val p = m.measure(Constraints.fixed((width - 2 * margin).roundToInt(), navH.roundToInt()))
            layout(c.maxWidth, c.maxHeight) {
              val drop = progress() * (navH + margin + bottomInset)
              p.placeRelativeWithLayer(margin.roundToInt(), (dockBottom - navH + drop).roundToInt()) { alpha = (1f - progress() * 2.5f).coerceIn(0f, 1f) }
            }
          },
      )
    }
  }
  }
}

/** The song in the dock: tap to open Now Playing, play or pause at the thumb, and how far it has played along the edge. */
@Composable
private fun Mini(
  track: dev.pyxee.engine.TrackDto,
  status: String?,
  playing: Boolean,
  loading: Boolean,
  durationMs: Long,
  enabled: Boolean,
  onOpen: () -> Unit,
  modifier: Modifier = Modifier,
) {
  val room = Pyxee.room
  val player = LocalPlayer.current
  val position by LocalEngine.current.positionMs.collectAsStateWithLifecycle()
  val pulse = LocalPulse.current
  Row(
    modifier
      .fillMaxWidth()
      .height(Dock.mini)
      .press(pressed = 0.985f, label = "Open Now Playing", onClick = { if (enabled) onOpen() })
      .drawBehind {
        if (durationMs > 0) {
          val f = (position.toFloat() / durationMs).coerceIn(0f, 1f)
          val y = size.height - 1.dp.toPx()
          val inset = 22.dp.toPx()
          drawLine(room.line.copy(alpha = 0.6f), Offset(inset, y), Offset(size.width - inset, y), strokeWidth = 2.dp.toPx())
          val end = Offset(inset + (size.width - 2 * inset) * f, y)
          drawLine(room.accent.copy(alpha = 0.35f * pulse.low), Offset(inset, y), end, strokeWidth = 7.dp.toPx(), cap = androidx.compose.ui.graphics.StrokeCap.Round)
          drawLine(room.accent, Offset(inset, y), end, strokeWidth = 2.dp.toPx())
        }
      }
      .padding(start = 10.dp, end = 6.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    // The cover itself is the hero drawn under this row, so it can fly into Now Playing.
    Spacer(Modifier.size(48.dp))
    Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
      Text(track.title, style = Pyxee.Type.title, color = room.text, maxLines = 1, overflow = TextOverflow.Ellipsis)
      Text(status ?: track.artist, style = Pyxee.Type.small, color = if (status != null) room.accent else room.textDim, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
    PlayShape(playing = playing, loading = loading, onClick = player::toggle, size = 44.dp)
    RoundIcon(Icons.Next, "Next", onClick = player::next, size = 22.dp)
  }
}

/** Home, Search and Library: icon over label; the one in front sits on a pill of the accent. */
@Composable
private fun NavCapsule(navigation: Navigation, alone: Boolean, modifier: Modifier) {
  val room = Pyxee.room
  val backdrop = LocalBackdrop.current
  val corner = with(LocalDensity.current) { 26.dp.toPx() }
  Box(modifier) {
    if (alone) Glass(backdrop, corner = { corner }, tint = room.surface, modifier = Modifier.matchParentSize())
    NavRow(navigation)
  }
}

@Composable
private fun NavRow(navigation: Navigation) {
  val room = Pyxee.room
  Row(
    Modifier.fillMaxSize()
      .padding(horizontal = 8.dp),
    horizontalArrangement = Arrangement.SpaceEvenly,
    verticalAlignment = Alignment.CenterVertically,
  ) {
    for (d in Destinations) {
      val selected = navigation.destination == d
      val (icon, label) =
        when (d) {
          HomeRoute -> Icons.Home to "Home"
          SearchRoute -> Icons.Search to "Search"
          LibraryRoute -> Icons.Library to "Library"
          else -> continue
        }
      val fill by animateFloatAsState(if (selected) 1f else 0f, Pyxee.Motion.spatialFast(), label = "fill")
      Column(
        Modifier.weight(1f)
          .clip(RoundedCornerShape(20.dp))
          .semantics { this.selected = selected }
          .press(pressed = 0.92f, role = Role.Tab, label = label, onClick = { navigation.select(d) })
          .padding(vertical = 6.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
      ) {
        Box(
          Modifier.size(width = 56.dp, height = 30.dp).drawBehind {
            if (fill > 0f) {
              val w = size.width * (0.55f + 0.45f * fill)
              drawRoundRect(
                room.accent.copy(alpha = fill),
                topLeft = Offset((size.width - w) / 2, 0f),
                size = androidx.compose.ui.geometry.Size(w, size.height),
                cornerRadius = androidx.compose.ui.geometry.CornerRadius(size.height / 2),
              )
            }
          },
          contentAlignment = Alignment.Center,
        ) {
          Icon(icon, null, Modifier.size(22.dp), tint = lerp(room.textDim, room.onAccent, fill))
        }
        Text(label, style = Pyxee.Type.label, color = lerp(room.textDim, room.text, fill), modifier = Modifier.padding(top = 3.dp))
      }
    }
  }
}
