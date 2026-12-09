package dev.pyxee.app.playback

import androidx.media3.common.ForwardingPlayer
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi

/**
 * The player the media session is given: [PyxeePlayer], with next and previous sent straight to the engine.
 *
 * Media3's `seekToNext`, `seekToPrevious` and their `MediaItem` variants are final in `BasePlayer` and skip the seek
 * (it never reaches `handleSeek`) whenever the timeline has no next or previous item, which with shuffle, radio or
 * autoplay is often the case though the engine has a next song. Here they go to the engine's `Next` and `Previous`,
 * which decide what those mean.
 *
 * It also tells [onUserPause] when a controller (the notification, a headset, the lock screen) pauses or stops, so
 * playback paused for a focus loss does not resume by itself afterwards.
 */
@UnstableApi
class SessionPlayer(private val pyxee: PyxeePlayer, private val onUserPause: () -> Unit) : ForwardingPlayer(pyxee) {
  override fun seekToNext() {
    if (isCommandAvailable(Player.COMMAND_SEEK_TO_NEXT)) pyxee.skipToNext()
  }

  override fun seekToNextMediaItem() {
    if (isCommandAvailable(Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM)) pyxee.skipToNext()
  }

  override fun seekToPrevious() {
    if (isCommandAvailable(Player.COMMAND_SEEK_TO_PREVIOUS)) pyxee.skipToPrevious()
  }

  override fun seekToPreviousMediaItem() {
    if (isCommandAvailable(Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM)) pyxee.skipToPrevious()
  }

  override fun pause() {
    onUserPause()
    super.pause()
  }

  override fun setPlayWhenReady(playWhenReady: Boolean) {
    if (!playWhenReady) onUserPause()
    super.setPlayWhenReady(playWhenReady)
  }

  override fun stop() {
    onUserPause()
    super.stop()
  }
}
