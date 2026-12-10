package dev.pyxee.app.ui.player

import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.windowInsetsBottomHeight
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.SheetValue
import androidx.compose.material3.rememberBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import dev.pyxee.app.ui.common.LocalPlayer
import dev.pyxee.app.ui.common.RoundIcon
import dev.pyxee.app.ui.common.TrackRow
import dev.pyxee.app.ui.theme.Icons
import dev.pyxee.app.ui.theme.Pyxee
import dev.pyxee.engine.CommandDto
import dev.pyxee.engine.PlayerStateDto
import dev.pyxee.engine.TransportDto
import kotlin.math.roundToInt

/**
 * The queue, as a sheet over Now Playing: the song playing, what comes after it (drag the handle to move a song, the
 * cross to take it out), and whether similar songs follow when the queue runs out.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun QueueSheet(state: PlayerStateDto, onDismiss: () -> Unit) {
  val room = Pyxee.room
  val player = LocalPlayer.current
  val haptics = LocalHapticFeedback.current
  val sheet = rememberBottomSheetState(SheetValue.Hidden, setOf(SheetValue.Hidden, SheetValue.Expanded))
  val list = rememberLazyListState()
  val currentIndex = state.queue.indexOfFirst { it.id == state.current }.coerceAtLeast(0)
  LaunchedEffect(Unit) { list.scrollToItem(currentIndex) }
  val rowPx = with(LocalDensity.current) { 64.dp.toPx() }
  var dragging by remember { mutableStateOf<Long?>(null) }
  var dragOffset by remember { mutableFloatStateOf(0f) }
  val playing = state.transport is TransportDto.Playing

  ModalBottomSheet(onDismissRequest = onDismiss, sheetState = sheet, containerColor = room.surface, contentColor = room.text) {
    Column(Modifier.fillMaxHeight(0.88f)) {
      Row(Modifier.fillMaxWidth().padding(start = 24.dp, end = 16.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
          Text("Queue", style = Pyxee.Type.section, color = room.text)
          Text("${state.queue.size} songs", style = Pyxee.Type.small, color = room.textDim)
        }
        Text("Autoplay", style = Pyxee.Type.label, color = room.textDim, modifier = Modifier.padding(end = 8.dp))
        Switch(
          checked = state.autoplay,
          onCheckedChange = { player.command(CommandDto.SetAutoplay(it)) },
          colors = SwitchDefaults.colors(checkedTrackColor = room.accent, checkedThumbColor = room.onAccent, uncheckedTrackColor = room.raised, uncheckedBorderColor = room.line),
        )
      }
      LazyColumn(state = list, modifier = Modifier.weight(1f)) {
        itemsIndexed(state.queue, key = { _, e -> e.id }) { i, e ->
          val isDragged = dragging == e.id
          val current = e.id == state.current
          TrackRow(
            track = e.track,
            onClick = { player.command(CommandDto.PlayEntry(e.id)) },
            playing = playing,
            current = current,
            modifier =
              Modifier.zIndex(if (isDragged) 1f else 0f)
                .graphicsLayer {
                  translationY = if (isDragged) dragOffset else 0f
                  shadowElevation = if (isDragged) 12.dp.toPx() else 0f
                }
                .animateItem(),
            trailing = {
              if (!current) {
                RoundIcon(Icons.Close, "Remove ${e.track.title}", onClick = { player.command(CommandDto.Remove(e.id)) }, tint = room.textDim, size = 20.dp)
                RoundIcon(
                  Icons.Drag,
                  "Move ${e.track.title}",
                  onClick = {},
                  tint = room.textDim,
                  modifier =
                    Modifier.pointerInput(e.id) {
                      detectVerticalDragGestures(
                        onDragStart = {
                          dragging = e.id
                          dragOffset = 0f
                          haptics.performHapticFeedback(HapticFeedbackType.GestureThresholdActivate)
                        },
                        onDragEnd = {
                          val to = (i + (dragOffset / rowPx).roundToInt()).coerceIn(currentIndex + 1, state.queue.lastIndex)
                          if (to != i) player.command(CommandDto.Move(e.id, to.toLong()))
                          dragging = null
                          dragOffset = 0f
                        },
                        onDragCancel = {
                          dragging = null
                          dragOffset = 0f
                        },
                      ) { change, dy ->
                        change.consume()
                        dragOffset += dy
                      }
                    },
                )
              }
            },
          )
        }
      }
      Spacer(Modifier.windowInsetsBottomHeight(WindowInsets.navigationBars))
      Spacer(Modifier.height(8.dp))
    }
  }
}
