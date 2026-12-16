package dev.pyxee.app.ui.common

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.tween
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.pyxee.app.ui.theme.Icons
import dev.pyxee.app.ui.theme.Pyxee
import dev.pyxee.engine.TrackDto

/**
 * A song in a list: cover, title, artist and length, a menu at the end. The song that is playing shows three bars
 * moving in place of its cover's corner and its title in the accent.
 */
@Composable
fun TrackRow(
  track: TrackDto,
  onClick: () -> Unit,
  modifier: Modifier = Modifier,
  playing: Boolean = false,
  current: Boolean = false,
  leading: (@Composable () -> Unit)? = null,
  trailing: (@Composable () -> Unit)? = null,
  menuExtra: List<MenuAction> = emptyList(),
) {
  val room = Pyxee.room
  var menu by remember { mutableStateOf(false) }
  Row(
    modifier.fillMaxWidth().press(pressed = 0.98f, onLongClick = { menu = true }, onClick = onClick).padding(start = 20.dp, end = 4.dp, top = 6.dp, bottom = 6.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    if (leading != null) leading()
    else
      Box {
        Cover(track.thumbnail, 52.dp, Modifier.size(52.dp), shape = Pyxee.Shape.coverSmall)
        if (current) Bars(playing, Modifier.align(Alignment.Center))
      }
    Column(Modifier.weight(1f).padding(start = 14.dp, end = 4.dp)) {
      Text(track.title, style = Pyxee.Type.title, color = if (current) room.accent else room.text, maxLines = 1, overflow = TextOverflow.Ellipsis)
      Spacer(Modifier.height(2.dp))
      Text(
        listOfNotNull(track.artist.takeIf { it.isNotBlank() }, track.durationMs?.let(::clock)).joinToString(" · "),
        style = Pyxee.Type.small,
        color = room.textDim,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
      )
    }
    if (trailing != null) trailing()
    RoundIcon(Icons.More, "More for ${track.title}", onClick = { menu = true }, tint = room.textDim)
  }
  if (menu) TrackMenu(track, onDismiss = { menu = false }, extra = menuExtra)
}

/** Three bars that rise and fall while the song plays, and rest when it is paused. */
@Composable
fun Bars(playing: Boolean, modifier: Modifier = Modifier) {
  val room = Pyxee.room
  val t = rememberInfiniteTransition(label = "bars")
  val phase by t.animateFloat(0f, 1f, infiniteRepeatable(tween(900), RepeatMode.Restart), label = "phase")
  val amount by animateFloatAsState(if (playing) 1f else 0f, Pyxee.Motion.effects(), label = "amount")
  Canvas(modifier.size(28.dp).clip(Pyxee.Shape.coverSmall).semantics { contentDescription = if (playing) "Playing" else "Paused" }) {
    drawRect(Color.Black.copy(alpha = 0.45f))
    val w = size.width / 9f
    for (i in 0 until 3) {
      val p = if (amount == 0f) 0f else phase
      val wave = (kotlin.math.sin((p + i * 0.27f) * 2 * Math.PI).toFloat() + 1f) / 2f
      val h = size.height * (0.22f + 0.5f * wave * amount)
      drawRoundRect(
        room.accent,
        topLeft = Offset(w * (2 + i * 2), (size.height - h) / 2),
        size = Size(w, h),
        cornerRadius = CornerRadius(w / 2),
      )
    }
  }
}

/** A round icon button, 48 dp to touch. */
@Composable
fun RoundIcon(icon: ImageVector, label: String, onClick: () -> Unit, modifier: Modifier = Modifier, tint: Color = Pyxee.room.text, size: Dp = 24.dp) {
  Box(modifier.size(48.dp).clip(Pyxee.Shape.pill).press(pressed = 0.88f, label = label, onClick = onClick), contentAlignment = Alignment.Center) {
    Icon(icon, label, Modifier.size(size), tint = tint)
  }
}

/** A screen's head: a quiet line over the title (the date, what a page is), the title, its actions at the end. */
@Composable
fun ScreenHeader(title: String, eyebrow: String? = null, actions: @Composable androidx.compose.foundation.layout.RowScope.() -> Unit = {}) {
  val room = Pyxee.room
  Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 8.dp, top = 12.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
    Column(Modifier.weight(1f)) {
      if (eyebrow != null) Text(eyebrow, style = Pyxee.Type.eyebrow, color = room.accent, maxLines = 1, overflow = TextOverflow.Ellipsis)
      Text(title, style = Pyxee.Type.screen, color = room.text, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.semantics { heading() })
    }
    actions()
  }
}

/** A shelf's title, with an optional action at its end. */
@Composable
fun SectionTitle(text: String, modifier: Modifier = Modifier, action: (@Composable () -> Unit)? = null) {
  Row(modifier.fillMaxWidth().heightIn(min = 48.dp).padding(start = 20.dp, end = 8.dp, top = 18.dp, bottom = 6.dp), verticalAlignment = Alignment.CenterVertically) {
    Text(text, style = Pyxee.Type.section, color = Pyxee.room.text, modifier = Modifier.weight(1f).semantics { heading() })
    action?.invoke()
  }
}

/** While a screen waits for the engine. */
@Composable
fun Waiting(modifier: Modifier = Modifier) {
  Box(modifier.fillMaxWidth().padding(48.dp), contentAlignment = Alignment.Center) {
    CircularProgressIndicator(Modifier.size(28.dp), color = Pyxee.room.accent, strokeWidth = 2.5.dp, trackColor = Pyxee.room.line)
  }
}

/** When it gave no answer: why, and a way to ask again. */
@Composable
fun Trouble(message: String, onRetry: () -> Unit, modifier: Modifier = Modifier) {
  val room = Pyxee.room
  Column(modifier.fillMaxWidth().padding(32.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp)) {
    Text(message, style = Pyxee.Type.body, color = room.textDim)
    Pill("Try again", onClick = onRetry)
  }
}

/** A pill-shaped button: filled with the accent ([strong]) or a quiet raised one. */
@Composable
fun Pill(text: String, onClick: () -> Unit, modifier: Modifier = Modifier, icon: ImageVector? = null, strong: Boolean = false) {
  val room = Pyxee.room
  val fg = if (strong) room.onAccent else room.text
  Row(
    modifier
      .clip(Pyxee.Shape.pill)
      .background(if (strong) room.accent else room.raised)
      .press(onClick = onClick)
      .padding(horizontal = 18.dp, vertical = 11.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    if (icon != null) {
      Icon(icon, null, Modifier.size(20.dp), tint = fg)
      Spacer(Modifier.width(8.dp))
    }
    Text(text, style = Pyxee.Type.label.copy(fontSize = Pyxee.Type.title.fontSize), color = fg)
  }
}

/** 3:07, 1:02:45. */
fun clock(ms: Long): String {
  val s = (ms / 1000).coerceAtLeast(0)
  val h = s / 3600
  val m = (s % 3600) / 60
  val sec = s % 60
  return if (h > 0) "%d:%02d:%02d".format(h, m, sec) else "%d:%02d".format(m, sec)
}
