package dev.pyxee.app.ui.player

import android.os.Build
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.basicMarquee
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.util.lerp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import coil3.compose.AsyncImage
import dev.pyxee.app.ui.common.Cover
import dev.pyxee.app.ui.common.LocalEngine
import dev.pyxee.app.ui.common.LocalPlayer
import dev.pyxee.app.ui.common.Thumb
import dev.pyxee.app.ui.common.TrackMenu
import dev.pyxee.app.ui.common.likedKeys
import dev.pyxee.app.ui.common.press
import dev.pyxee.app.ui.shell.ArtistRoute
import dev.pyxee.app.ui.shell.LocalNavigation
import dev.pyxee.app.ui.theme.Backdrop
import dev.pyxee.app.ui.theme.Glass
import dev.pyxee.app.ui.theme.Icons
import dev.pyxee.app.ui.theme.Pyxee
import dev.pyxee.engine.CommandDto
import dev.pyxee.engine.EntryDto
import dev.pyxee.engine.LyricsDto
import dev.pyxee.engine.PlayerStateDto
import dev.pyxee.engine.RepeatDto
import dev.pyxee.engine.TrackDto
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.launch

/**
 * Behind Now Playing: the cover blurred into light over the whole screen (Android 12+), deepening into the room toward
 * the controls. The cover itself is [HeroCover], drawn over this.
 */
@Composable
fun NowPlayingStage(track: TrackDto, progress: () -> Float) {
  val room = Pyxee.room
  Box(Modifier.fillMaxSize().graphicsLayer { alpha = (progress() * 1.6f).coerceIn(0f, 1f) }) {
    Box(Modifier.fillMaxSize().background(room.background))
    val cover = track.thumbnail
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && cover != null) {
      AsyncImage(
        model = Thumb.candidates(cover, 256).last(),
        contentDescription = null,
        contentScale = ContentScale.Crop,
        modifier = Modifier.fillMaxSize().graphicsLayer { alpha = 0.7f; scaleX = 1.6f; scaleY = 1.6f }.blur(70.dp),
      )
    }
    Box(
      Modifier.fillMaxSize().background(
        Brush.verticalGradient(0f to Color.Transparent, 0.4f to room.background.copy(alpha = 0.35f), 1f to room.background.copy(alpha = 0.92f))
      )
    )
  }
}

/**
 * The cover, one element from dock to Now Playing: a thumbnail in the dock, it flies up and opens to the full width of
 * the screen as the player opens, its foot melting into the blurred light under it. [rect] is where it stands for the
 * player's progress, in the player surface's coordinates. Open, drag it sideways past a third of its width for the
 * next or previous song.
 */
@Composable
fun HeroCover(track: TrackDto, rect: () -> Rect, progress: () -> Float, swipeable: Boolean, onNext: () -> Unit, onPrevious: () -> Unit) {
  val haptics = LocalHapticFeedback.current
  val scope = rememberCoroutineScope()
  val density = LocalDensity.current
  val shift = remember { Animatable(0f) }
  val small = with(density) { 14.dp.toPx() }
  Box(
    Modifier
      .layout { m, c ->
        val r = rect()
        val p = m.measure(Constraints.fixed(r.width.roundToInt().coerceAtLeast(1), r.height.roundToInt().coerceAtLeast(1)))
        layout(c.maxWidth, c.maxHeight) { p.placeRelative(r.left.roundToInt(), r.top.roundToInt()) }
      }
      .graphicsLayer {
        val p = progress()
        shape = RoundedCornerShape(lerp(small, 0f, (p * 1.4f).coerceIn(0f, 1f)))
        clip = true
        compositingStrategy = CompositingStrategy.Offscreen
        translationX = shift.value
        alpha = 1f - (abs(shift.value) / (size.width.coerceAtLeast(1f))).coerceIn(0f, 0.6f)
      }
      .drawWithContent {
        drawContent()
        val p = progress()
        if (p > 0f) {
          // The foot of the art fades out, so the cover melts into its own blurred light instead of ending on a line.
          drawRect(
            Brush.verticalGradient(0f to Color.Black, (1f - 0.42f * p) to Color.Black, 1f to Color.Black.copy(alpha = 1f - p)),
            blendMode = BlendMode.DstIn,
          )
          // A little shade under the status bar and the buttons over the art.
          drawRect(Brush.verticalGradient(0f to Color.Black.copy(alpha = 0.32f * p), 0.22f to Color.Transparent))
        }
      }
      .then(
        if (!swipeable) Modifier
        else
          Modifier.pointerInput(Unit) {
            val threshold = size.width / 3f
            detectHorizontalDragGestures(
              onDragEnd = {
                val v = shift.value
                scope.launch {
                  when {
                    v <= -threshold -> { haptics.performHapticFeedback(HapticFeedbackType.Confirm); onNext() }
                    v >= threshold -> { haptics.performHapticFeedback(HapticFeedbackType.Confirm); onPrevious() }
                  }
                  shift.animateTo(0f, Pyxee.Motion.spatial())
                }
              },
              onDragCancel = { scope.launch { shift.animateTo(0f, Pyxee.Motion.spatial()) } },
            ) { change, dx ->
              change.consume()
              scope.launch { shift.snapTo(shift.value + dx * 0.85f) }
            }
          }
      )
  ) {
    AnimatedContent(track.thumbnail, transitionSpec = { fadeIn(Pyxee.Motion.fade()) togetherWith fadeOut(Pyxee.Motion.fade()) }, label = "cover") { c ->
      Cover(c, 720.dp, Modifier.fillMaxSize(), shape = RoundedCornerShape(0.dp))
    }
  }
}

/**
 * Now Playing, over the stage and the hero cover: the song set large where the art melts away, the artist, the seek
 * line, the controls on a slab of glass that bends the cover's light, and what plays next.
 */
@Composable
fun NowPlaying(
  state: PlayerStateDto,
  entry: EntryDto,
  playing: Boolean,
  loading: Boolean,
  progress: () -> Float,
  artHeight: Dp,
  glass: Backdrop,
  onCollapse: () -> Unit,
) {
  val room = Pyxee.room
  val track = entry.track
  val player = LocalPlayer.current
  val engine = LocalEngine.current
  val navigation = LocalNavigation.current
  val scope = rememberCoroutineScope()
  val liked = track.key in likedKeys()
  val position by engine.positionMs.collectAsStateWithLifecycle()
  var menu by remember { mutableStateOf(false) }
  var queue by remember { mutableStateOf(false) }
  val settled by remember { derivedStateOf { progress() > 0.99f } }
  val index = state.queue.indexOfFirst { it.id == entry.id }
  val upNext = state.queue.getOrNull(index + 1)

  Box(Modifier.fillMaxSize().graphicsLayer { alpha = ((progress() - 0.35f) / 0.5f).coerceIn(0f, 1f) }) {
    Row(Modifier.fillMaxWidth().statusBarsPadding().padding(horizontal = 14.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
      GlassButton(glass, Icons.Down, "Collapse", onCollapse)
      Spacer(Modifier.weight(1f))
      GlassButton(glass, Icons.More, "More for ${track.title}") { menu = true }
    }
    Column(Modifier.fillMaxSize().navigationBarsPadding().padding(top = artHeight - 76.dp).padding(horizontal = 22.dp)) {
      Row(verticalAlignment = Alignment.Bottom) {
        Column(Modifier.weight(1f)) {
          AnimatedContent(track.title, transitionSpec = { fadeIn(Pyxee.Motion.fade()) togetherWith fadeOut(Pyxee.Motion.fade()) }, label = "title") { t ->
            Text(
              t,
              style = Pyxee.Type.screen.copy(fontSize = 36.sp, lineHeight = 40.sp, shadow = Shadow(Color.Black.copy(alpha = 0.5f), blurRadius = 28f)),
              color = room.text,
              maxLines = 1,
              modifier = Modifier.basicMarquee(iterations = Int.MAX_VALUE, initialDelayMillis = 2500),
            )
          }
          Text(
            track.artist,
            style = Pyxee.Type.title.copy(fontSize = 17.sp),
            color = room.accent,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier =
              Modifier.padding(top = 2.dp).clip(RoundedCornerShape(8.dp)).press(label = "Go to ${track.artist}") {
                scope.launch {
                  val id = runCatching { engine.artistFind(track.artist) }.getOrNull() ?: return@launch
                  navigation.open(ArtistRoute(id, track.artist))
                }
              },
          )
        }
        LikeButton(liked) { player.setLiked(track, !liked) }
      }
      statusLine(state)?.let { line -> Text(line, style = Pyxee.Type.body, color = room.accent, modifier = Modifier.padding(top = 6.dp)) }
      LyricLines(track, position = { position }, modifier = Modifier.weight(2f).fillMaxWidth())
      WavySeek(position = { position }, durationMs = track.durationMs ?: 0L, moving = playing && settled, onSeek = player::seek, modifier = Modifier.fillMaxWidth())
      Spacer(Modifier.weight(1f))
      Controls(glass, state, playing, loading)
      Spacer(Modifier.weight(1f))
      UpNext(upNext, index, state.queue.size, onClick = { queue = true })
      Spacer(Modifier.height(10.dp))
    }
  }
  if (menu) TrackMenu(track, onDismiss = { menu = false })
  if (queue) QueueSheet(state, onDismiss = { queue = false })
}

/**
 * The line being sung, large, and the one after it, quiet; nothing at all for a song without synced lyrics. The lyrics
 * come from the engine (a local .lrc, or LRCLIB) once per song.
 */
@Composable
private fun LyricLines(track: TrackDto, position: () -> Long, modifier: Modifier) {
  val room = Pyxee.room
  val engine = LocalEngine.current
  val lyrics by produceState<LyricsDto?>(null, track.key) {
    value = null
    value = runCatching { engine.lyrics(track.key, track.title, track.artist, track.durationMs) }.getOrNull()
  }
  val lines = (lyrics as? LyricsDto.Synced)?.lines.orEmpty()
  val at by remember(lines) { derivedStateOf { lines.indexOfLast { it.timeMs <= position() } } }
  Box(modifier, contentAlignment = Alignment.CenterStart) {
    if (lines.isEmpty()) return@Box
    AnimatedContent(
      at,
      transitionSpec = {
        (fadeIn(Pyxee.Motion.fade()) + slideInVertically { it / 3 }) togetherWith (fadeOut(Pyxee.Motion.fade()) + slideOutVertically { -it / 3 })
      },
      label = "lyric",
    ) { i ->
      Column {
        Text(
          lines.getOrNull(i)?.text?.ifBlank { "♪" } ?: "♪",
          style = Pyxee.Type.song.copy(fontSize = 22.sp, lineHeight = 28.sp),
          color = room.text,
          maxLines = 2,
          overflow = TextOverflow.Ellipsis,
        )
        lines.getOrNull(i + 1)?.text?.takeIf { it.isNotBlank() }?.let {
          Text(it, style = Pyxee.Type.title, color = room.textDim, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 6.dp))
        }
      }
    }
  }
}

/** Shuffle, previous, play, next and repeat on one slab of glass: the cover's light shows through it, bent at the rim. */
@Composable
private fun Controls(glass: Backdrop, state: PlayerStateDto, playing: Boolean, loading: Boolean) {
  val room = Pyxee.room
  val player = LocalPlayer.current
  val corner = with(LocalDensity.current) { 34.dp.toPx() }
  Box(Modifier.fillMaxWidth().height(96.dp)) {
    Glass(glass, corner = { corner }, tint = room.surface, modifier = Modifier.matchParentSize())
    Row(Modifier.fillMaxSize().padding(horizontal = 10.dp), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
      Toggle(Icons.Shuffle, "Shuffle", on = state.shuffle) { player.command(CommandDto.SetShuffle(!state.shuffle)) }
      Transport(Icons.Previous, "Previous", player::previous)
      PlayShape(playing = playing, loading = loading, onClick = player::toggle, size = 72.dp)
      Transport(Icons.Next, "Next", player::next)
      val nextRepeat = when (state.repeat) { RepeatDto.Off -> RepeatDto.All; RepeatDto.All -> RepeatDto.One; RepeatDto.One -> RepeatDto.Off }
      Toggle(
        if (state.repeat == RepeatDto.One) Icons.RepeatOne else Icons.Repeat,
        when (state.repeat) { RepeatDto.Off -> "Repeat"; RepeatDto.All -> "Repeat all"; RepeatDto.One -> "Repeat one" },
        on = state.repeat != RepeatDto.Off,
      ) { player.command(CommandDto.SetRepeat(nextRepeat)) }
    }
  }
}

@Composable
private fun Transport(icon: androidx.compose.ui.graphics.vector.ImageVector, label: String, onClick: () -> Unit) {
  Box(Modifier.size(56.dp).clip(CircleShape).press(pressed = 0.85f, label = label, onClick = onClick), contentAlignment = Alignment.Center) {
    Icon(icon, label, Modifier.size(32.dp), tint = Pyxee.room.text)
  }
}

/** A round button of glass, for the controls that float over the art. */
@Composable
private fun GlassButton(glass: Backdrop, icon: androidx.compose.ui.graphics.vector.ImageVector, label: String, onClick: () -> Unit) {
  val corner = with(LocalDensity.current) { 22.dp.toPx() }
  Box(Modifier.size(44.dp).clip(CircleShape).press(pressed = 0.88f, label = label, onClick = onClick), contentAlignment = Alignment.Center) {
    Glass(glass, corner = { corner }, tint = Pyxee.room.surface, modifier = Modifier.matchParentSize())
    Icon(icon, label, Modifier.size(22.dp), tint = Pyxee.room.text)
  }
}

/** A heart that fills with the accent and gives a little bounce when a song is liked. */
@Composable
private fun LikeButton(liked: Boolean, onClick: () -> Unit) {
  val room = Pyxee.room
  val haptics = LocalHapticFeedback.current
  val scale by animateFloatAsState(if (liked) 1f else 0.92f, androidx.compose.animation.core.spring(dampingRatio = 0.35f, stiffness = 600f), label = "like")
  Box(
    Modifier.size(52.dp).clip(Pyxee.Shape.pill).press(pressed = 0.85f, label = if (liked) "Remove from liked songs" else "Like") {
      haptics.performHapticFeedback(if (liked) HapticFeedbackType.ToggleOff else HapticFeedbackType.ToggleOn)
      onClick()
    },
    contentAlignment = Alignment.Center,
  ) {
    Icon(
      if (liked) Icons.HeartFilled else Icons.Heart,
      null,
      Modifier.size(28.dp).graphicsLayer { scaleX = scale; scaleY = scale },
      tint = if (liked) room.accent else room.text,
    )
  }
}

/** Shuffle or repeat: the icon in the accent with a dot under it when on. */
@Composable
private fun Toggle(icon: androidx.compose.ui.graphics.vector.ImageVector, label: String, on: Boolean, onClick: () -> Unit) {
  val room = Pyxee.room
  Box(
    Modifier.size(48.dp).clip(Pyxee.Shape.pill).press(pressed = 0.88f, label = label, onClick = onClick).drawBehind {
      if (on) drawCircle(room.accent, radius = 2.dp.toPx(), center = androidx.compose.ui.geometry.Offset(center.x, size.height - 7.dp.toPx()))
    },
    contentAlignment = Alignment.Center,
  ) {
    Icon(icon, label, Modifier.size(24.dp), tint = if (on) room.accent else room.textDim)
  }
}

/** What plays next, and where in the queue this song is: opens the queue. */
@Composable
private fun UpNext(next: EntryDto?, index: Int, total: Int, onClick: () -> Unit) {
  val room = Pyxee.room
  Row(
    Modifier.fillMaxWidth().clip(RoundedCornerShape(18.dp)).press(pressed = 0.98f, label = "Open the queue", onClick = onClick).padding(vertical = 8.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    if (next != null) Cover(next.track.thumbnail, 40.dp, Modifier.size(40.dp), shape = RoundedCornerShape(10.dp))
    else Icon(Icons.Queue, null, Modifier.size(24.dp), tint = room.textDim)
    Column(Modifier.weight(1f).padding(start = 12.dp)) {
      Text(if (next != null) "Up next" else "Nothing queued after this", style = Pyxee.Type.small, color = room.textDim)
      if (next != null) Text(next.track.title, style = Pyxee.Type.title, color = room.text, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
    if (index >= 0 && total > 1) Text("${index + 1} of $total", style = Pyxee.Type.time, color = room.textDim)
    Icon(Icons.Queue, "Queue", Modifier.padding(start = 10.dp).size(22.dp), tint = room.text)
  }
}
