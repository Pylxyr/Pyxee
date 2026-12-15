package dev.pyxee.app.ui.player

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.pyxee.app.ui.common.press
import dev.pyxee.app.ui.theme.Icons
import dev.pyxee.app.ui.theme.Pyxee

/**
 * The play button as a shape that changes with the state: round while paused (press to start), a rounded square
 * while playing, by spring, so the state is felt as well as seen. A thin ring turns around it while the song loads.
 */
@Composable
fun PlayShape(playing: Boolean, loading: Boolean, onClick: () -> Unit, modifier: Modifier = Modifier, size: Dp = 76.dp) {
  val room = Pyxee.room
  val corner by animateFloatAsState(if (playing) 0.3f else 0.5f, Pyxee.Motion.spatialFast(), label = "corner")
  val shape = RoundedCornerShape(percent = (corner * 100).toInt())
  Box(modifier.size(size), contentAlignment = Alignment.Center) {
    Box(
      Modifier.size(size)
        .clip(shape)
        .drawBehind { drawRoundRect(room.accent, cornerRadius = CornerRadius(this.size.minDimension * corner)) }
        .press(pressed = 0.9f, label = if (playing) "Pause" else "Play", onClick = onClick),
      contentAlignment = Alignment.Center,
    ) {
      AnimatedContent(
        playing,
        transitionSpec = { (scaleIn(initialScale = 0.6f) + fadeIn()) togetherWith (scaleOut(targetScale = 0.6f) + fadeOut()) },
        label = "glyph",
      ) { p ->
        Icon(if (p) Icons.Pause else Icons.Play, null, Modifier.size(size * 0.42f), tint = room.onAccent)
      }
    }
    if (loading) CircularProgressIndicator(Modifier.size(size + 10.dp), color = room.accent, strokeWidth = 2.dp, trackColor = room.line.copy(alpha = 0.4f))
  }
}
