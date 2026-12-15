package dev.pyxee.app.ui.common

import android.util.Log
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.pyxee.engine.CommandDto
import dev.pyxee.engine.Engine
import dev.pyxee.engine.TrackDto
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/**
 * What the screens ask of playback and the library, sent to the engine off the main thread. A failure is logged and
 * shown by the engine's own state (a song that cannot play says so in the player), not thrown at the screen.
 */
@Stable
class PlayerActions(private val engine: Engine, private val scope: CoroutineScope) {
  private fun send(command: CommandDto) {
    scope.launch { runCatching { engine.dispatch(command) }.onFailure { Log.w("pyxee", "dispatch: ${it.message}") } }
  }

  fun play(tracks: List<TrackDto>, start: Int = 0) = send(CommandDto.PlayTracks(tracks, start.toLong()))

  fun shuffle(tracks: List<TrackDto>) {
    if (tracks.isEmpty()) return
    send(CommandDto.SetShuffle(true))
    send(CommandDto.PlayTracks(tracks, tracks.indices.random().toLong()))
  }

  fun playNext(track: TrackDto) = send(CommandDto.PlayNext(track))

  fun addToQueue(track: TrackDto) = send(CommandDto.AddToQueue(track))

  fun toggle() = send(CommandDto.Toggle)

  fun next() = send(CommandDto.Next)

  fun previous() = send(CommandDto.Previous)

  fun seek(ms: Long) = send(CommandDto.Seek(ms))

  fun command(command: CommandDto) = send(command)

  fun setLiked(track: TrackDto, liked: Boolean) {
    scope.launch { runCatching { engine.setLiked(track, liked) }.onFailure { Log.w("pyxee", "like: ${it.message}") } }
  }

  /** A radio from [track]: it, then songs like it. */
  fun radio(track: TrackDto) {
    scope.launch {
      runCatching { engine.related(track.key, 40) }
        .onSuccess { engine.dispatch(CommandDto.PlayTracks(listOf(track) + it.filter { t -> t.key != track.key }, 0)) }
        .onFailure { Log.w("pyxee", "radio: ${it.message}") }
    }
  }
}

val LocalPlayer = staticCompositionLocalOf<PlayerActions> { error("no player") }

@Composable
fun rememberPlayerActions(engine: Engine): PlayerActions {
  val scope = rememberCoroutineScope()
  return remember(engine, scope) { PlayerActions(engine, scope) }
}

/** The keys of the liked songs, from the engine's library snapshot (it pushes a new one on every change). */
@Composable
fun likedKeys(): Set<String> {
  val library by LocalEngine.current.library.collectAsStateWithLifecycle()
  return remember(library?.revision) { library?.likedKeys?.toHashSet() ?: emptySet() }
}

/**
 * Runs [block], logging a failure instead of throwing it: for asks whose failure the screen already shows another
 * way (an empty list, the engine's own state). Cancellation still cancels.
 */
inline fun quietly(what: String, block: () -> Unit) {
  try {
    block()
  } catch (e: kotlinx.coroutines.CancellationException) {
    throw e
  } catch (e: Exception) {
    Log.w("pyxee", "$what: ${e.message}")
  }
}
