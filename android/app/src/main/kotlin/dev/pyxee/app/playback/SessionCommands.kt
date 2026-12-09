package dev.pyxee.app.playback

import androidx.media3.common.Player
import dev.pyxee.engine.CommandDto
import dev.pyxee.engine.EntryDto
import dev.pyxee.engine.PlayerStateDto
import dev.pyxee.engine.RepeatDto

/**
 * What a Media3 request means in engine commands: plain functions over the engine's state, with no Android classes, so
 * the mapping is tested on the JVM. [PyxeePlayer] sends what these return; an empty list means "nothing to do", `null`
 * means "refused".
 */
object SessionCommands {
  /** `C.TIME_UNSET`: Media3's "no position given". */
  const val TIME_UNSET = Long.MIN_VALUE + 1

  /** `C.INDEX_UNSET`: Media3's "no item given". */
  const val INDEX_UNSET = -1

  fun repeat(repeatMode: Int): CommandDto =
    CommandDto.SetRepeat(
      when (repeatMode) {
        Player.REPEAT_MODE_ONE -> RepeatDto.One
        Player.REPEAT_MODE_ALL -> RepeatDto.All
        else -> RepeatDto.Off
      }
    )

  fun playWhenReady(playWhenReady: Boolean): CommandDto = if (playWhenReady) CommandDto.Resume else CommandDto.Pause

  /**
   * A seek from [SimpleBasePlayer.handleSeek][androidx.media3.common.SimpleBasePlayer]. Next and previous go to the
   * engine, which decides what they mean (shuffle, Up next, radio; previous restarts a song past its first seconds).
   * A seek to another entry plays it; a seek within the current one moves the position. `null` for an index outside
   * the queue.
   */
  fun seek(view: SessionView, mediaItemIndex: Int, positionMs: Long, seekCommand: Int): CommandDto? =
    when (seekCommand) {
      Player.COMMAND_SEEK_TO_NEXT,
      Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM -> CommandDto.Next
      Player.COMMAND_SEEK_TO_PREVIOUS,
      Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM -> CommandDto.Previous
      else -> {
        val target = view.items.getOrNull(mediaItemIndex)
        when {
          target == null -> null
          mediaItemIndex == view.currentIndex ->
            CommandDto.Seek(if (positionMs == TIME_UNSET) 0 else positionMs.coerceAtLeast(0))
          else -> CommandDto.PlayEntry(target.id)
        }
      }
    }

  /**
   * `setMediaItems` from the session, which happens for playback resumption: the items are the ones
   * [resumption] gave, so they are the engine's own queue entries. Only those are taken (by entry id, the `mediaId`);
   * anything else (an empty list, a foreign or unknown id) is refused with `null`, since the queue is the engine's
   * and nothing outside may replace it. The engine's queue stays as it is: what is taken is which entry is selected
   * and where in it to start.
   */
  fun setItems(state: PlayerStateDto?, mediaIds: List<String>, startIndex: Int, startPositionMs: Long): List<CommandDto>? {
    if (state == null || mediaIds.isEmpty()) return null
    val queued = state.queue.mapTo(HashSet()) { it.id }
    val ids = mediaIds.map { it.toLongOrNull()?.takeIf(queued::contains) ?: return null }
    val target = if (startIndex == INDEX_UNSET) state.current else ids.getOrNull(startIndex) ?: return null
    val at = startPositionMs.takeIf { it != TIME_UNSET }?.coerceAtLeast(0)
    return when {
      target == null -> emptyList()
      target == state.current -> if (at == null || at == state.positionMs) emptyList() else listOf(CommandDto.Seek(at))
      at == null || at == 0L -> listOf(CommandDto.PlayEntry(target))
      else -> listOf(CommandDto.PlayEntry(target), CommandDto.Seek(at))
    }
  }

  /** What playback resumption offers: the engine's queue, the selected entry and where it was (as [SessionView]). */
  fun resumption(state: PlayerStateDto?): Resumption {
    val view = SessionView.of(state)
    return if (view.items.isEmpty()) Resumption.Nothing
    else Resumption(view.items, view.currentIndex, view.positionMs)
  }

  /** The queue in order, the index of the entry to start with, and the position in it. */
  data class Resumption(val entries: List<EntryDto>, val startIndex: Int, val startPositionMs: Long) {
    companion object {
      val Nothing = Resumption(emptyList(), INDEX_UNSET, TIME_UNSET)
    }
  }
}
