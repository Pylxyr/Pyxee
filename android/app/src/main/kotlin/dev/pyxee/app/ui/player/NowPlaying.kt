package dev.pyxee.app.ui.player

import android.os.Build
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.basicMarquee
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import coil3.compose.AsyncImage
import dev.pyxee.app.ui.common.Cover
import dev.pyxee.app.ui.common.LocalEngine
import dev.pyxee.app.ui.common.LocalPlayer
import dev.pyxee.app.ui.common.RoundIcon
import dev.pyxee.app.ui.common.Thumb
import dev.pyxee.app.ui.common.TrackMenu
import dev.pyxee.app.ui.common.likedKeys
import dev.pyxee.app.ui.common.press
import dev.pyxee.app.ui.shell.ArtistRoute
import dev.pyxee.app.ui.shell.LocalNavigation
import dev.pyxee.app.ui.theme.Icons
import dev.pyxee.app.ui.theme.Pyxee
import dev.pyxee.engine.CommandDto
import dev.pyxee.engine.EntryDto
import dev.pyxee.engine.PlayerStateDto
import dev.pyxee.engine.RepeatDto
import kotlin.math.abs
import kotlinx.coroutines.launch

/**
 * Now Playing: the cover, large, glowing into the room; the song and its artist; the seek line; the controls under
 * the thumb; what plays next. Swipe the cover sideways for the next or the previous song.
 */
@Composable
fun NowPlaying(
  state: PlayerStateDto,
  entry: EntryDto,
  playing: Boolean,
  loading: Boolean,
  progress: () -> Float,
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

  Box(Modifier.fillMaxSize().graphicsLayer { alpha = ((progress() - 0.12f) / 0.55f).coerceIn(0f, 1f) }) {
    Backdrop(track.thumbnail)
    Column(
      Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().padding(horizontal = 24.dp),
      horizontalAlignment = Alignment.CenterHorizontally,
    ) {
      Row(Modifier.fillMaxWidth().padding(top = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        RoundIcon(Icons.Down, "Collapse", onClick = onCollapse, modifier = Modifier.padding(start = 0.dp))
        Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) {
          Text("NOW PLAYING", style = Pyxee.Type.label, color = room.textDim)
          if (index >= 0 && state.queue.size > 1)
            Text("${index + 1} of ${state.queue.size}", style = Pyxee.Type.small, color = room.textDim.copy(alpha = 0.8f))
        }
        RoundIcon(Icons.More, "More for ${track.title}", onClick = { menu = true })
      }
      Spacer(Modifier.weight(1f))
      CoverStage(track.thumbnail, onNext = player::next, onPrevious = player::previous)
      Spacer(Modifier.weight(1f))
      Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
          AnimatedContent(track.title, transitionSpec = { fadeIn(Pyxee.Motion.fade()) togetherWith fadeOut(Pyxee.Motion.fade()) }, label = "title") { t ->
            Text(t, style = Pyxee.Type.song, color = room.text, maxLines = 1, modifier = Modifier.basicMarquee(iterations = Int.MAX_VALUE, initialDelayMillis = 2500))
          }
          Text(
            track.artist,
            style = Pyxee.Type.title,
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
      statusLine(state)?.let { line ->
        Text(line, style = Pyxee.Type.body, color = room.accent, modifier = Modifier.fillMaxWidth().padding(top = 8.dp))
      }
      Spacer(Modifier.height(14.dp))
      WavySeek(position = { position }, durationMs = track.durationMs ?: 0L, moving = playing && settled, onSeek = player::seek, modifier = Modifier.fillMaxWidth())
      Spacer(Modifier.height(10.dp))
      Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
        Toggle(Icons.Shuffle, "Shuffle", on = state.shuffle) { player.command(CommandDto.SetShuffle(!state.shuffle)) }
        RoundIcon(Icons.Previous, "Previous", onClick = player::previous, size = 30.dp)
        PlayShape(playing = playing, loading = loading, onClick = player::toggle)
        RoundIcon(Icons.Next, "Next", onClick = player::next, size = 30.dp)
        val nextRepeat = when (state.repeat) { RepeatDto.Off -> RepeatDto.All; RepeatDto.All -> RepeatDto.One; RepeatDto.One -> RepeatDto.Off }
        Toggle(
          if (state.repeat == RepeatDto.One) Icons.RepeatOne else Icons.Repeat,
          when (state.repeat) { RepeatDto.Off -> "Repeat"; RepeatDto.All -> "Repeat all"; RepeatDto.One -> "Repeat one" },
          on = state.repeat != RepeatDto.Off,
        ) { player.command(CommandDto.SetRepeat(nextRepeat)) }
      }
      Spacer(Modifier.height(18.dp))
      UpNext(upNext, onClick = { queue = true })
      Spacer(Modifier.height(12.dp))
    }
  }
  if (menu) TrackMenu(track, onDismiss = { menu = false })
  if (queue) QueueSheet(state, onDismiss = { queue = false })
}

/** The cover blurred far behind everything (Android 12+), fading into the room; the room's glow alone before. */
@Composable
private fun Backdrop(cover: String?) {
  val room = Pyxee.room
  if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && cover != null) {
    AsyncImage(
      model = Thumb.candidates(cover, 256).last(),
      contentDescription = null,
      contentScale = ContentScale.Crop,
      modifier = Modifier.fillMaxSize().graphicsLayer { alpha = 0.55f; scaleX = 1.3f; scaleY = 1.3f }.blur(90.dp),
    )
  }
  Box(
    Modifier.fillMaxSize().background(
      Brush.verticalGradient(
        0f to room.glow.copy(alpha = 0.35f),
        0.45f to room.background.copy(alpha = 0.55f),
        1f to room.background,
      )
    )
  )
}

/** The cover, as large as fits; drag it sideways past a third of its width for the next or previous song. */
@Composable
private fun CoverStage(cover: String?, onNext: () -> Unit, onPrevious: () -> Unit) {
  val room = Pyxee.room
  val haptics = LocalHapticFeedback.current
  val scope = rememberCoroutineScope()
  val shift = remember { Animatable(0f) }
  BoxWithConstraints(Modifier.fillMaxWidth().widthIn(max = 520.dp), contentAlignment = Alignment.Center) {
    val side = minOf(maxWidth, 520.dp)
    val threshold = with(androidx.compose.ui.platform.LocalDensity.current) { (side / 3).toPx() }
    Box(
      Modifier.size(side)
        .graphicsLayer {
          translationX = shift.value
          rotationZ = shift.value / threshold * 2.5f
          alpha = 1f - (abs(shift.value) / (threshold * 3)).coerceIn(0f, 0.5f)
        }
        .drawBehind {
          // A soft halo in the room's colour: the cover lights the room.
          drawCircle(Brush.radialGradient(listOf(room.glow.copy(alpha = 0.55f), Color.Transparent), center = center, radius = size.minDimension * 0.72f), radius = size.minDimension * 0.72f)
        }
        .pointerInput(threshold) {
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
    ) {
      AnimatedContent(cover, transitionSpec = { (fadeIn(Pyxee.Motion.fade()) + scaleIn(initialScale = 0.94f)) togetherWith fadeOut(Pyxee.Motion.fade()) }, label = "cover") { c ->
        Cover(c, side, Modifier.fillMaxSize(), shape = RoundedCornerShape(28.dp))
      }
    }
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

/** What plays next, as a quiet pill: opens the queue. */
@Composable
private fun UpNext(next: EntryDto?, onClick: () -> Unit) {
  val room = Pyxee.room
  Row(
    Modifier.fillMaxWidth()
      .clip(RoundedCornerShape(20.dp))
      .background(room.surface.copy(alpha = 0.7f))
      .press(pressed = 0.98f, label = "Open the queue", onClick = onClick)
      .padding(horizontal = 14.dp, vertical = 10.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    Icon(Icons.Queue, null, Modifier.size(20.dp), tint = room.textDim)
    Column(Modifier.weight(1f).padding(start = 12.dp)) {
      Text("UP NEXT", style = Pyxee.Type.label, color = room.textDim)
      Text(next?.let { "${it.track.title} · ${it.track.artist}" } ?: "Nothing queued", style = Pyxee.Type.body, color = room.text, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
    if (next != null) Cover(next.track.thumbnail, 36.dp, Modifier.size(36.dp), shape = RoundedCornerShape(10.dp))
  }
}
