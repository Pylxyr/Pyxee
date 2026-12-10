package dev.pyxee.app.ui.theme

import dev.pyxee.app.settings.Colouring
import android.graphics.Bitmap
import android.util.LruCache
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import coil3.SingletonImageLoader
import coil3.request.ImageRequest
import coil3.request.SuccessResult
import coil3.request.allowHardware
import coil3.size.Size
import coil3.toBitmap
import dev.pyxee.app.ui.common.Thumb
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Seeds already worked out, by cover address: going back to a song finds its room at once. */
private val seeds = LruCache<String, Oklch>(128)

/**
 * The room for a cover, made by [style]: [initial] (or the default room) until the cover is loaded (a small copy, 48 px, from the same cache the covers
 * use), then the cover's. Keeps the last room while the next is worked out, so a song change glides from one to the
 * next instead of passing through the default.
 */
@Composable
fun rememberCoverRoom(cover: String?, initial: Room? = null, style: RoomStyle = LocalRoomStyle.current): Room {
  val context = LocalContext.current
  // The seed is the cover's; the style (Settings) decides what room it makes, so a change there recolours at once.
  var seed by remember { mutableStateOf<Oklch?>(null) }
  var known by remember { mutableStateOf(false) }
  LaunchedEffect(cover) {
    if (cover == null) {
      seed = null
      known = false
      return@LaunchedEffect
    }
    val url = Thumb.small(cover)
    seed =
      seeds.get(url)
        ?: run {
          val request = ImageRequest.Builder(context).data(url).size(Size(48, 48)).allowHardware(false).build()
          val result = SingletonImageLoader.get(context).execute(request) as? SuccessResult ?: return@LaunchedEffect
          withContext(Dispatchers.Default) {
            val bitmap = result.image.toBitmap(48, 48, Bitmap.Config.ARGB_8888)
            val pixels = IntArray(bitmap.width * bitmap.height)
            bitmap.getPixels(pixels, 0, bitmap.width, 0, 0, bitmap.width, bitmap.height)
            Room.seedOf(pixels)
          }.also { seeds.put(url, it) }
        }
    known = true
  }
  // Until the first cover is in, the room it is shown in (a page opened from Now Playing keeps its colours).
  return remember(seed, known, style, initial) {
    if (!known && initial != null && style.colouring == Colouring.Cover) initial else style.room(seed)
  }
}
