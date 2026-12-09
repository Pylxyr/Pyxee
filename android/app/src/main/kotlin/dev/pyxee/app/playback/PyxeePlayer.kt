package dev.pyxee.app.playback

import android.os.Looper
import android.os.SystemClock
import androidx.core.net.toUri
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.SimpleBasePlayer
import androidx.media3.common.util.UnstableApi
import com.google.common.util.concurrent.ListenableFuture
import com.google.common.util.concurrent.SettableFuture
import dev.pyxee.engine.CommandDto
import dev.pyxee.engine.Engine
import dev.pyxee.engine.RepeatDto
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/**
 * The engine as a Media3 [Player], for the media session: the notification, the lock screen, headset and Bluetooth
 * buttons, the system's media controls. It shows the engine's state ([SessionView]) and turns Media3's commands into
 * engine commands; the engine stays the one source of truth.
 *
 * The position is extrapolated from the last state the engine published, so the session needs no position ticks (the
 * engine sends none while only the notification shows). Runs on the main thread, as [SimpleBasePlayer] requires.
 */
@UnstableApi
class PyxeePlayer(private val engine: Engine) : SimpleBasePlayer(Looper.getMainLooper()) {
  private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
  private var view = SessionView.Empty
  private var lastSeq = -1L
  /** When [view] arrived, on the elapsed-realtime clock: the position moves on from there while playing. */
  private var viewAtMs = SystemClock.elapsedRealtime()

  init {
    scope.launch {
      engine.state.collect { s ->
        if (s == null || s.seq <= lastSeq) return@collect
        lastSeq = s.seq
        view = SessionView.of(s)
        viewAtMs = SystemClock.elapsedRealtime()
        invalidateState()
      }
    }
  }

  /** The view as the engine last described it (for the service: resumption, focus). */
  val current: SessionView
    get() = view

  override fun getState(): State {
    val v = view
    val anchor = v.positionMs
    val at = viewAtMs
    val moving = v.advancing
    return State.Builder()
      .setAvailableCommands(COMMANDS)
      .setPlaylist(v.items.map { it.toItemData() })
      .setCurrentMediaItemIndex(v.currentIndex)
      .setPlaybackState(if (v.items.isEmpty()) Player.STATE_IDLE else v.playbackState)
      .setPlayWhenReady(v.playWhenReady, Player.PLAY_WHEN_READY_CHANGE_REASON_USER_REQUEST)
      .setIsLoading(v.playbackState == Player.STATE_BUFFERING)
      .setRepeatMode(v.repeatMode)
      .setShuffleModeEnabled(v.shuffle)
      .setContentPositionMs { if (moving) anchor + (SystemClock.elapsedRealtime() - at) else anchor }
      .setPlayerError(
        v.error?.let {
          PlaybackException(
            it.message,
            null,
            if (it.network) PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_FAILED
            else PlaybackException.ERROR_CODE_UNSPECIFIED,
          )
        }
      )
      .build()
  }

  override fun handleSetPlayWhenReady(playWhenReady: Boolean) =
    send(if (playWhenReady) CommandDto.Resume else CommandDto.Pause)

  override fun handlePrepare(): ListenableFuture<*> = done()

  override fun handleStop() = send(CommandDto.Pause)

  override fun handleRelease(): ListenableFuture<*> {
    scope.cancel()
    return done()
  }

  override fun handleSetRepeatMode(repeatMode: Int) =
    send(
      CommandDto.SetRepeat(
        when (repeatMode) {
          Player.REPEAT_MODE_ONE -> RepeatDto.One
          Player.REPEAT_MODE_ALL -> RepeatDto.All
          else -> RepeatDto.Off
        }
      )
    )

  override fun handleSetShuffleModeEnabled(shuffleModeEnabled: Boolean) = send(CommandDto.SetShuffle(shuffleModeEnabled))

  override fun handleSeek(mediaItemIndex: Int, positionMs: Long, seekCommand: Int): ListenableFuture<*> {
    val v = view
    val ms = positionMs.coerceAtLeast(0)
    return when (seekCommand) {
      // The engine decides what is next and previous (shuffle, Up next, radio; previous restarts a song past its
      // first seconds), not Media3's reading of the timeline.
      Player.COMMAND_SEEK_TO_NEXT,
      Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM -> send(CommandDto.Next)
      Player.COMMAND_SEEK_TO_PREVIOUS,
      Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM -> send(CommandDto.Previous)
      else -> {
        val target = v.items.getOrNull(mediaItemIndex)
        when {
          target == null -> done()
          mediaItemIndex == v.currentIndex -> send(CommandDto.Seek(if (positionMs == C_TIME_UNSET) 0 else ms))
          else -> send(CommandDto.PlayEntry(target.id))
        }
      }
    }
  }

  /**
   * Sends [command] and completes once the engine has published a newer state (or after a moment, if the command
   * changed nothing), so Media3 shows its placeholder until then rather than the old state.
   */
  private fun send(command: CommandDto): ListenableFuture<*> {
    val future = SettableFuture.create<Any?>()
    val before = lastSeq
    scope.launch {
      try {
        engine.dispatch(command)
        withTimeoutOrNull(SETTLE_MS) { engine.state.first { (it?.seq ?: -1) > before } }
      } catch (e: Exception) {
        if (e is kotlinx.coroutines.CancellationException) throw e
        android.util.Log.w("pyxee", "session command $command: ${e.message}")
      } finally {
        future.set(null)
      }
    }
    return future
  }

  private fun done(): ListenableFuture<*> = SettableFuture.create<Any?>().also { it.set(null) }

  private companion object {
    /** `C.TIME_UNSET`, without importing `C` for one value. */
    const val C_TIME_UNSET = Long.MIN_VALUE + 1

    /** How long a command waits for the engine's answer before letting Media3 read the state again. */
    const val SETTLE_MS = 2_000L

    val COMMANDS: Player.Commands =
      Player.Commands.Builder()
        .addAll(
          Player.COMMAND_PLAY_PAUSE,
          Player.COMMAND_PREPARE,
          Player.COMMAND_STOP,
          Player.COMMAND_SEEK_TO_DEFAULT_POSITION,
          Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM,
          Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM,
          Player.COMMAND_SEEK_TO_PREVIOUS,
          Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM,
          Player.COMMAND_SEEK_TO_NEXT,
          Player.COMMAND_SEEK_TO_MEDIA_ITEM,
          Player.COMMAND_SET_REPEAT_MODE,
          Player.COMMAND_SET_SHUFFLE_MODE,
          Player.COMMAND_GET_CURRENT_MEDIA_ITEM,
          Player.COMMAND_GET_TIMELINE,
          Player.COMMAND_GET_METADATA,
          Player.COMMAND_RELEASE,
        )
        .build()
  }
}

/** One queue entry as the session lists it: the entry id as `mediaId`, the song's title, artist, cover and length. */
@UnstableApi
internal fun dev.pyxee.engine.EntryDto.toMediaItem(): MediaItem =
  MediaItem.Builder()
    .setMediaId(id.toString())
    .setMediaMetadata(
      MediaMetadata.Builder()
        .setTitle(track.title)
        .setArtist(track.artist)
        .setArtworkUri(track.thumbnail?.toUri())
        .setIsPlayable(true)
        .setIsBrowsable(false)
        .setMediaType(MediaMetadata.MEDIA_TYPE_MUSIC)
        .build()
    )
    .build()

@UnstableApi
private fun dev.pyxee.engine.EntryDto.toItemData(): SimpleBasePlayer.MediaItemData =
  SimpleBasePlayer.MediaItemData.Builder(id)
    .setMediaItem(toMediaItem())
    .setIsSeekable(true)
    .apply { track.durationMs?.let { setDurationUs(it * 1_000) } }
    .build()
