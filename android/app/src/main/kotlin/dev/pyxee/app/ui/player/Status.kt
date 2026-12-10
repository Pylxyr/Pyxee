package dev.pyxee.app.ui.player

import dev.pyxee.engine.FailureDto
import dev.pyxee.engine.PlayerStateDto
import dev.pyxee.engine.TransportDto

/**
 * Why the song is not playing, in a line, when the engine says it failed; with "trying again" when it will retry by
 * itself (offline, YouTube limiting requests). Null while all is well.
 */
fun statusLine(state: PlayerStateDto): String? {
  val failed = state.transport as? TransportDto.Failed ?: return null
  val why =
    when (val f = failed.failure) {
      FailureDto.Offline -> "You're offline."
      FailureDto.RateLimited -> "YouTube asked Pyxee to slow down."
      FailureDto.Unavailable -> "This song isn't available."
      FailureDto.Decode -> "This song's audio couldn't be read."
      is FailureDto.FileMissing -> "The file is gone: ${f.message}"
      is FailureDto.Expired -> "The song's address expired."
      is FailureDto.Other -> f.message
    }
  return if (state.revival != null) "$why Trying again soon." else why
}

/** Loading, or stalled waiting for data: the play shape shows its ring. */
fun isWaiting(transport: TransportDto): Boolean = transport is TransportDto.Loading || transport is TransportDto.Stalled
