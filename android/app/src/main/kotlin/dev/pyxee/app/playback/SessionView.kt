package dev.pyxee.app.playback

import androidx.media3.common.Player
import dev.pyxee.engine.EntryDto
import dev.pyxee.engine.FailureDto
import dev.pyxee.engine.PlayerStateDto
import dev.pyxee.engine.RepeatDto
import dev.pyxee.engine.TransportDto

/**
 * What the media session shows of the engine's player: plain values, worked out from one [PlayerStateDto] with no
 * Android classes, so the mapping is tested on the JVM. [PyxeePlayer] turns it into Media3's `State`.
 */
data class SessionView(
  /** The queue in order; a song's `mediaId` is its entry id. */
  val items: List<EntryDto>,
  /** Index into [items] of the selected song; 0 when there is none (Media3 wants an index even then). */
  val currentIndex: Int,
  /** One of `Player.STATE_*`. */
  val playbackState: Int,
  /** Whether playback is wanted: playing, or loading/stalled on the way to playing. */
  val playWhenReady: Boolean,
  /** Where the song was when the engine published this state. */
  val positionMs: Long,
  /** Whether the position moves on its own from [positionMs] (extrapolated by the session until the next state). */
  val advancing: Boolean,
  /** One of `Player.REPEAT_MODE_*`. */
  val repeatMode: Int,
  val shuffle: Boolean,
  /** Why the selected song does not play, for the system's controls; `null` when nothing failed. */
  val error: SessionError?,
) {
  /** The selected entry, if any. */
  val current: EntryDto?
    get() = items.getOrNull(currentIndex)

  companion object {
    /** Nothing to play: before the engine has answered, or with an empty queue. */
    val Empty =
      SessionView(
        items = emptyList(),
        currentIndex = 0,
        playbackState = Player.STATE_IDLE,
        playWhenReady = false,
        positionMs = 0,
        advancing = false,
        repeatMode = Player.REPEAT_MODE_OFF,
        shuffle = false,
        error = null,
      )

    fun of(state: PlayerStateDto?): SessionView {
      if (state == null || state.queue.isEmpty()) return Empty
      val index = state.current?.let { id -> state.queue.indexOfFirst { it.id == id } }?.takeIf { it >= 0 } ?: 0
      val t = state.transport
      val playbackState =
        when (t) {
          is TransportDto.Loading,
          is TransportDto.Stalled -> Player.STATE_BUFFERING
          is TransportDto.Playing,
          is TransportDto.Paused -> Player.STATE_READY
          is TransportDto.Failed -> Player.STATE_IDLE
          // Stopped with songs queued: the queue has run out (or was never started).
          TransportDto.Idle -> if (state.current == null) Player.STATE_ENDED else Player.STATE_READY
        }
      return SessionView(
        items = state.queue,
        currentIndex = index,
        playbackState = playbackState,
        playWhenReady = t is TransportDto.Playing || t is TransportDto.Loading || t is TransportDto.Stalled,
        positionMs = state.positionMs,
        advancing = t is TransportDto.Playing,
        repeatMode =
          when (state.repeat) {
            RepeatDto.Off -> Player.REPEAT_MODE_OFF
            RepeatDto.All -> Player.REPEAT_MODE_ALL
            RepeatDto.One -> Player.REPEAT_MODE_ONE
          },
        shuffle = state.shuffle,
        error = (t as? TransportDto.Failed)?.let { SessionError.of(it.failure, retrying = state.revival != null) },
      )
    }
  }
}

/** A failure as the system's controls can show it: a sentence, and whether it is the network's doing. */
data class SessionError(val message: String, val network: Boolean) {
  companion object {
    fun of(failure: FailureDto, retrying: Boolean): SessionError {
      val again = if (retrying) " Pyxee will try again." else ""
      return when (failure) {
        FailureDto.Offline -> SessionError("No connection.$again", network = true)
        FailureDto.RateLimited -> SessionError("YouTube is limiting requests for now.$again", network = true)
        FailureDto.Unavailable -> SessionError("This song is not available.", network = false)
        FailureDto.Decode -> SessionError("This song could not be decoded.", network = false)
        is FailureDto.FileMissing -> SessionError("The file is no longer there.", network = false)
        is FailureDto.Expired -> SessionError("The link to this song expired.$again", network = true)
        is FailureDto.Other -> SessionError("This song could not be played.", network = false)
      }
    }
  }
}
