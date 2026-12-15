package dev.pyxee.app.ui.player

import androidx.compose.runtime.rememberCoroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.delay
import dev.pyxee.engine.EntryDto
import dev.pyxee.app.ui.common.press
import dev.pyxee.app.ui.common.MenuAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.draw.clip
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.background
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.material3.Icon
import androidx.compose.material3.rememberSwipeToDismissBoxState
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.SwipeToDismissBox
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
  val scope = rememberCoroutineScope()
  LaunchedEffect(Unit) { if (state.queue.isNotEmpty()) list.scrollToItem(currentIndex) }
  val rowPx = with(LocalDensity.current) { 64.dp.toPx() }
  var dragging by remember { mutableStateOf<Long?>(null) }
  var dragOffset by remember { mutableFloatStateOf(0f) }
  val playing = state.transport is TransportDto.Playing
  // The last song taken out, for the Undo line at the sheet's foot (the app's notices sit under the sheet).
  var removed by remember { mutableStateOf<String?>(null) }
  var removals by remember { mutableIntStateOf(0) }
  fun remove(e: EntryDto) {
    player.command(CommandDto.Remove(e.id))
    removed = e.track.title
    removals++
  }
  LaunchedEffect(removals) {
    delay(6000)
    removed = null
  }

  ModalBottomSheet(onDismissRequest = onDismiss, sheetState = sheet, containerColor = room.surface, contentColor = room.text) {
    Column(Modifier.fillMaxHeight(0.88f)) {
      Row(Modifier.fillMaxWidth().padding(start = 24.dp, end = 16.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).press(label = "Jump to current song") {
          if (state.queue.isNotEmpty()) scope.launch { list.animateScrollToItem(currentIndex) }
        }.padding(vertical = 6.dp)) {
          Text("Queue", style = Pyxee.Type.section, color = room.text)
          Text(queuePosition(state.queue.size, state.queue.indexOfFirst { it.id == state.current }), style = Pyxee.Type.small, color = room.accent)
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
          val swipe = rememberSwipeToDismissBoxState()
          // Swiped away: the entry goes, and the swipe is reset. Its state is saved under the entry's key, so without the
          // reset an Undo would bring the entry back already dismissed, and remove it again.
          var gone by remember { mutableStateOf(false) }
          LaunchedEffect(swipe.currentValue) {
            if (swipe.currentValue != SwipeToDismissBoxValue.Settled) {
              gone = true
              remove(e)
              swipe.snapTo(SwipeToDismissBoxValue.Settled)
            }
          }
          // Still here a moment later: it came back (Undo), so it shows again.
          LaunchedEffect(gone) {
            if (gone) {
              delay(800)
              gone = false
            }
          }
          SwipeToDismissBox(
            state = swipe,
            gesturesEnabled = !current && dragging == null,
            modifier = Modifier.animateItem().graphicsLayer { alpha = if (gone) 0f else 1f },
            backgroundContent = {
              val start = swipe.dismissDirection == SwipeToDismissBoxValue.StartToEnd
              Row(
                Modifier.fillMaxSize().background(room.raised).padding(horizontal = 24.dp),
                horizontalArrangement = if (start) Arrangement.Start else Arrangement.End,
                verticalAlignment = Alignment.CenterVertically,
              ) {
                Icon(Icons.Close, null, tint = room.accent.copy(alpha = swipe.progress.coerceIn(0.3f, 1f)), modifier = Modifier.size(22.dp))
              }
            },
          ) {
          TrackRow(
            track = e.track,
            menuExtra = if (current) emptyList() else listOf(MenuAction(Icons.Close, "Remove from queue") { remove(e) }),
            onClick = { player.command(CommandDto.PlayEntry(e.id)) },
            playing = playing,
            current = current,
            modifier =
              Modifier.zIndex(if (isDragged) 1f else 0f)
                .background(room.surface)
                .graphicsLayer {
                  translationY = if (isDragged) dragOffset else 0f
                  shadowElevation = if (isDragged) 12.dp.toPx() else 0f
                },
            trailing = {
              if (!current) {
                RoundIcon(Icons.Close, "Remove ${e.track.title}", onClick = { remove(e) }, tint = room.textDim, size = 20.dp)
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
      }
      AnimatedVisibility(removed != null) {
        Row(
          Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp).clip(Pyxee.Shape.card).background(room.raised).padding(start = 18.dp, end = 6.dp),
          verticalAlignment = Alignment.CenterVertically,
        ) {
          Text("Removed ${removed.orEmpty()}", style = Pyxee.Type.body, color = room.text, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f).padding(vertical = 14.dp))
          Text(
            "Undo",
            style = Pyxee.Type.title,
            color = room.accent,
            modifier =
              Modifier.clip(Pyxee.Shape.pill)
                .press(label = "Undo") {
                  player.command(CommandDto.Undo)
                  removed = null
                }
                .padding(horizontal = 14.dp, vertical = 12.dp),
          )
        }
      }
      Spacer(Modifier.windowInsetsBottomHeight(WindowInsets.navigationBars))
      Spacer(Modifier.height(8.dp))
    }
  }
}

internal fun queuePosition(size: Int, index: Int): String =
  if (index in 0 until size) "Now playing · ${index + 1} of $size" else if (size == 1) "1 song" else "$size songs"
