package dev.pyxee.app.ui.common

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import dev.pyxee.app.ui.theme.Pyxee

/**
 * A tap target that gives a little under the finger (scales to [pressed]) as well as the ripple, and a long press
 * that answers with a haptic tick.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun Modifier.press(
  pressed: Float = 0.96f,
  role: Role = Role.Button,
  label: String? = null,
  onLongClick: (() -> Unit)? = null,
  onClick: () -> Unit,
): Modifier {
  val source = remember { MutableInteractionSource() }
  val down by source.collectIsPressedAsState()
  val scale by animateFloatAsState(if (down) pressed else 1f, Pyxee.Motion.spatialFast(), label = "press")
  val haptics = LocalHapticFeedback.current
  return this.graphicsLayer {
      scaleX = scale
      scaleY = scale
    }
    .combinedClickable(
      interactionSource = source,
      indication = ripple(),
      role = role,
      onClickLabel = label,
      onLongClick =
        onLongClick?.let {
          {
            haptics.performHapticFeedback(HapticFeedbackType.LongPress)
            it()
          }
        },
      onClick = onClick,
    )
}
