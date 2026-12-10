package dev.pyxee.app.ui.player

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import dev.pyxee.app.ui.common.clock
import dev.pyxee.app.ui.theme.Pyxee
import kotlin.math.PI
import kotlin.math.sin

/**
 * The seek line: the played part ripples while the song plays and lies flat when it is paused or held; the rest is a
 * quiet straight line. Drag or tap to seek; the time under the finger shows while dragging, and the song moves there
 * when the finger lifts. The ripple is driven by frames only while it moves ([moving]); otherwise nothing runs.
 */
@Composable
fun WavySeek(position: () -> Long, durationMs: Long, moving: Boolean, onSeek: (Long) -> Unit, modifier: Modifier = Modifier) {
  val room = Pyxee.room
  val haptics = LocalHapticFeedback.current
  var dragging by remember { mutableStateOf(false) }
  var dragFraction by remember { mutableFloatStateOf(0f) }
  var phase by remember { mutableFloatStateOf(0f) }
  val amplitude by animateFloatAsState(if (moving && !dragging) 1f else 0f, Pyxee.Motion.spatial(), label = "amplitude")
  LaunchedEffect(moving, dragging) {
    if (!moving || dragging) return@LaunchedEffect
    var last = 0L
    while (true) {
      withFrameNanos { now ->
        if (last != 0L) phase = (phase + (now - last) / 1_000_000_000f * 0.9f) % 1f
        last = now
      }
    }
  }
  val pulse = LocalPulse.current
  val duration = durationMs.coerceAtLeast(1L)
  fun fraction(): Float = if (dragging) dragFraction else (position().toFloat() / duration).coerceIn(0f, 1f)

  Column(modifier) {
    Canvas(
      Modifier.fillMaxWidth()
        .height(36.dp)
        .semantics {
          contentDescription = "Position"
          stateDescription = "${clock(position())} of ${clock(duration)}"
          progressBarRangeInfo = ProgressBarRangeInfo(fraction(), 0f..1f)
          setProgress { f ->
            onSeek((f.coerceIn(0f, 1f) * duration).toLong())
            true
          }
        }
        .pointerInput(duration) {
          detectTapGestures { o ->
            haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
            onSeek(((o.x / size.width).coerceIn(0f, 1f) * duration).toLong())
          }
        }
        .pointerInput(duration) {
          detectHorizontalDragGestures(
            onDragStart = { o ->
              dragging = true
              dragFraction = (o.x / size.width).coerceIn(0f, 1f)
              haptics.performHapticFeedback(HapticFeedbackType.GestureThresholdActivate)
            },
            onDragEnd = {
              onSeek((dragFraction * duration).toLong())
              dragging = false
            },
            onDragCancel = { dragging = false },
          ) { change, dx ->
            change.consume()
            dragFraction = (dragFraction + dx / size.width).coerceIn(0f, 1f)
          }
        }
    ) {
      val mid = size.height / 2
      val stroke = 3.dp.toPx()
      val x = fraction() * size.width
      // The rest of the song.
      drawLine(room.line, Offset(x, mid), Offset(size.width, mid), strokeWidth = stroke, cap = StrokeCap.Round)
      // What has played: a sine that rides the music (the mids lift it), settling flat when paused.
      val amp = (2.5.dp.toPx() + 8.dp.toPx() * pulse.mid) * amplitude
      val wave = 26.dp.toPx()
      if (x > 0f) {
        if (amp < 0.2f) drawLine(room.accent, Offset(0f, mid), Offset(x, mid), strokeWidth = stroke, cap = StrokeCap.Round)
        else {
          val path = Path()
          val step = 2.dp.toPx()
          var px = 0f
          path.moveTo(0f, mid)
          while (px < x) {
            px = (px + step).coerceAtMost(x)
            // The ripple settles to flat right at the thumb, so the line meets it cleanly.
            val ease = ((x - px) / wave).coerceIn(0f, 1f)
            path.lineTo(px, mid + amp * ease * sin(2 * PI * (px / wave - phase)).toFloat())
          }
          // A halo on the bass, then the line itself.
          drawPath(path, room.accent.copy(alpha = 0.28f * pulse.low), style = Stroke(stroke * 4f, cap = StrokeCap.Round))
          drawPath(path, room.accent, style = Stroke(stroke, cap = StrokeCap.Round))
        }
      }
      // The thumb: a short upright bar, taller while held.
      val th = (if (dragging) 26.dp else 18.dp).toPx()
      val tw = 5.dp.toPx()
      drawRoundRect(room.text, topLeft = Offset(x - tw / 2, mid - th / 2), size = Size(tw, th), cornerRadius = CornerRadius(tw / 2))
    }
    Row(Modifier.fillMaxWidth().padding(top = 2.dp)) {
      Text(clock(if (dragging) (dragFraction * duration).toLong() else position()), style = Pyxee.Type.time, color = if (dragging) room.text else room.textDim)
      Spacer(Modifier.weight(1f))
      Text(if (durationMs > 0) clock(durationMs) else "–:––", style = Pyxee.Type.time, color = room.textDim)
    }
  }
}
