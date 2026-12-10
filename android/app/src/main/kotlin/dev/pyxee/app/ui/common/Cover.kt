package dev.pyxee.app.ui.common

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import coil3.request.ImageRequest
import coil3.request.crossfade
import dev.pyxee.app.ui.theme.Icons
import dev.pyxee.app.ui.theme.Pyxee

/**
 * A cover, asked for at the size it is shown ([Thumb]), falling back through the candidates when one is missing.
 * Without a cover, or until it loads, a raised tile with a quiet glyph ([placeholder]).
 */
@Composable
fun Cover(
  url: String?,
  size: Dp,
  modifier: Modifier = Modifier,
  shape: Shape = Pyxee.Shape.cover,
  placeholder: ImageVector = Icons.Disc,
) {
  val room = Pyxee.room
  val px = with(LocalDensity.current) { size.roundToPx() }
  val candidates = remember(url, px) { url?.let { Thumb.candidates(it, px) } ?: emptyList() }
  var index by remember(candidates) { mutableIntStateOf(0) }
  Box(modifier.clip(shape).background(room.raised), contentAlignment = Alignment.Center) {
    if (index >= candidates.size) {
      Icon(placeholder, null, Modifier.size((size * 0.36f).coerceIn(16.dp, 64.dp)), tint = room.line)
    } else {
      val context = LocalContext.current
      val address = candidates[index]
      AsyncImage(
        model = remember(address) { ImageRequest.Builder(context).data(address).size(px).crossfade(160).build() },
        contentDescription = null,
        contentScale = ContentScale.Crop,
        modifier = Modifier.matchParentSize(),
        onSuccess = { s ->
          if (Thumb.isMissingStill(address, s.result.image.width, s.result.image.height)) index++
        },
        onError = { index++ },
      )
    }
  }
}
