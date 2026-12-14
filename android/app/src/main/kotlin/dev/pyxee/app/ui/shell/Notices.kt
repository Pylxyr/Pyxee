package dev.pyxee.app.ui.shell

import androidx.compose.foundation.layout.Row
import kotlinx.coroutines.launch
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.staticCompositionLocalOf
import kotlinx.coroutines.flow.MutableSharedFlow
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.windowInsetsBottomHeight
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.pyxee.app.ui.common.LocalEngine
import dev.pyxee.app.ui.common.press
import dev.pyxee.app.ui.theme.Pyxee
import dev.pyxee.engine.EngineEvent
import kotlinx.coroutines.delay

/** A notice the UI posts: what just happened, and how to take it back. */
class Notice(val text: String, val undo: (suspend () -> Unit)? = null)

/** Where screens post their notices ("Removed from Quick picks", with Undo); shown by [Notices]. */
class NoticeBoard {
  internal val posted = MutableSharedFlow<Notice>(extraBufferCapacity = 4)

  fun post(text: String, undo: (suspend () -> Unit)? = null) {
    posted.tryEmit(Notice(text, undo))
  }
}

val LocalNotices = staticCompositionLocalOf { NoticeBoard() }

/**
 * The engine's notices and the screens' ([NoticeBoard]: with an Undo button) ("… can't be played, so it was skipped"), one at a time, as a pill above the dock for a few
 * seconds (longer for longer ones); a tap puts it away. TalkBack reads it out.
 */
@Composable
fun BoxScope.Notices(clearance: androidx.compose.ui.unit.Dp) {
  val room = Pyxee.room
  val engine = LocalEngine.current
  val board = LocalNotices.current
  val scope = rememberCoroutineScope()
  var shown by remember { mutableStateOf<Notice?>(null) }
  var serial by remember { mutableIntStateOf(0) }
  LaunchedEffect(engine) {
    engine.events.collect { e ->
      if (e is EngineEvent.Notice) {
        shown = Notice(e.notice.message)
        serial++
      }
    }
  }
  LaunchedEffect(board) {
    board.posted.collect {
      shown = it
      serial++
    }
  }
  LaunchedEffect(serial) {
    val n = shown ?: return@LaunchedEffect
    // Long enough to read; an Undo stays a little longer, so it can be reached.
    delay(3500L + n.text.length * 35L + (if (n.undo != null) 2500L else 0L))
    shown = null
  }
  AnimatedVisibility(
    visible = shown != null,
    enter = slideInVertically { it } + fadeIn(),
    exit = slideOutVertically { it / 2 } + fadeOut(),
    modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = clearance - 8.dp).padding(horizontal = 16.dp),
  ) {
    val n = shown
    Row(
      Modifier.fillMaxWidth()
        .clip(Pyxee.Shape.card)
        .background(room.raised)
        .press(pressed = 0.98f, onClick = { shown = null })
        .semantics { liveRegion = LiveRegionMode.Polite }
        .padding(start = 18.dp, end = 6.dp),
      verticalAlignment = Alignment.CenterVertically,
    ) {
      Text(n?.text.orEmpty(), style = Pyxee.Type.body, color = room.text, maxLines = 3, modifier = Modifier.weight(1f).padding(vertical = 14.dp))
      val undo = n?.undo
      if (undo != null)
        Text(
          "Undo",
          style = Pyxee.Type.title,
          color = room.accent,
          modifier =
            Modifier.clip(Pyxee.Shape.pill)
              .press(label = "Undo") {
                shown = null
                scope.launch { undo() }
              }
              .padding(horizontal = 14.dp, vertical = 12.dp),
        )
    }
  }
}

/** Lets what scrolls under the dock fade into the room instead of showing in full around it. */
@Composable
fun BoxScope.DockScrim(height: androidx.compose.ui.unit.Dp) {
  val room = Pyxee.room
  Box(
    Modifier.align(Alignment.BottomCenter)
      .fillMaxWidth()
      .height(height)
      .background(Brush.verticalGradient(listOf(Color.Transparent, room.background.copy(alpha = 0.85f), room.background)))
  )
}
