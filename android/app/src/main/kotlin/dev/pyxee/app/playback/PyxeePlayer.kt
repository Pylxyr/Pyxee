package dev.pyxee.app.playback

import android.os.Looper
import android.os.SystemClock
import android.util.Log
import androidx.core.net.toUri
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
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
import dev.pyxee.engine.PlayerStateDto
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.isActive
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/**
 * The engine as a Media3 [Player], for the media session: the notification, the lock screen, headset and Bluetooth
 * buttons, the system's media controls. It shows the engine's state ([SessionView]) and turns Media3's commands into
 * engine commands ([SessionCommands]); the engine stays the one source of truth.
 *
 * The engine comes as a [Deferred]: the service creates the session at once (a media button or resumption may be
 * waiting for it), while the engine opens its library and session off the main thread. Until it is there the player
 * is empty, and commands wait for it.
 *
 * The position is extrapolated from the last state the engine published, so the session needs no position ticks (the
 * engine sends none while only the notification shows). Runs on the main thread, as [SimpleBasePlayer] requires.
 *
 * Next and previous: Media3's `seekToNext`/`seekToPrevious` (final in `BasePlayer`) reach [handleSeek] only when its
 * timeline has a next or previous item, which with shuffle, radio or autoplay it often does not. [SessionPlayer]
 * sends them to [skipToNext] and [skipToPrevious] instead.
 */
@UnstableApi
class PyxeePlayer(private val engine: Deferred<Engine>) : SimpleBasePlayer(Looper.getMainLooper()) {
  private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
  private var view = SessionView.Empty
  private var lastSeq = -1L
  /** When [view] arrived, on the elapsed-realtime clock: the position moves on from there while playing. */
  private var viewAtMs = SystemClock.elapsedRealtime()

  init {
    scope.launch {
      val e =
        try {
          engine.await()
        } catch (ex: Exception) {
          if (ex is CancellationException) throw ex
          Log.e(TAG, "the engine did not start: ${ex.message}")
          return@launch
        }
      // The engine publishes states as they change; ask for the current one so a session made after a change
      // shows it at once.
      try {
        e.playerState()
      } catch (ex: Exception) {
        if (ex is CancellationException) throw ex
        Log.w(TAG, "session state: ${ex.message}")
      }
      e.state.collect(::take)
    }
  }

  /** Shows [s] if it is newer than what the session shows. Main thread. */
  private fun take(s: PlayerStateDto?) {
    if (s == null || s.seq <= lastSeq) return
    lastSeq = s.seq
    view = SessionView.of(s)
    viewAtMs = SystemClock.elapsedRealtime()
    invalidateState()
  }

  /** The view as the engine last described it. */
  val current: SessionView
    get() = view

  /** The engine's next song (whatever Media3's timeline says is next). */
  fun skipToNext() {
    send(CommandDto.Next)
  }

  /** The engine's previous song, or the start of this one past its first seconds. */
  fun skipToPrevious() {
    send(CommandDto.Previous)
  }

  /** Sends [command] as it is: for the service's own pauses and resumes (focus, noisy), which are not a user's. */
  fun command(command: CommandDto) {
    send(command)
  }

  override fun getState(): State {
    val v = view
    val anchor = v.positionMs
    val at = viewAtMs
    val moving = v.advancing
    return State.Builder()
      .setAvailableCommands(COMMANDS)
      .setAudioAttributes(MUSIC)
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

  override fun handleSetPlayWhenReady(playWhenReady: Boolean) = send(SessionCommands.playWhenReady(playWhenReady))

  override fun handlePrepare(): ListenableFuture<*> = done()

  override fun handleStop() = send(CommandDto.Pause)

  override fun handleRelease(): ListenableFuture<*> {
    scope.cancel()
    return done()
  }

  override fun handleSetRepeatMode(repeatMode: Int) = send(SessionCommands.repeat(repeatMode))

  override fun handleSetShuffleModeEnabled(shuffleModeEnabled: Boolean) = send(CommandDto.SetShuffle(shuffleModeEnabled))

  override fun handleSeek(mediaItemIndex: Int, positionMs: Long, seekCommand: Int): ListenableFuture<*> =
    SessionCommands.seek(view, mediaItemIndex, positionMs, seekCommand)?.let(::send) ?: done()

  /**
   * Playback resumption: the session sets the items [SessionCommands.resumption] offered, which are the engine's own
   * entries. Anything else is refused (see [SessionCommands.setItems]); the session's connection rules
   * ([PlaybackService]) keep controllers from asking in the first place. Judged against the engine's newest state,
   * not [view], which may not have caught up with the state resumption read.
   */
  override fun handleSetMediaItems(mediaItems: List<MediaItem>, startIndex: Int, startPositionMs: Long): ListenableFuture<*> {
    val ids = mediaItems.map { it.mediaId }
    return sendAll { e ->
      SessionCommands.setItems(e.state.value, ids, startIndex, startPositionMs)
        ?: emptyList<CommandDto>().also { Log.w(TAG, "setMediaItems refused: not this queue's entries") }
    }
  }

  // The queue is the engine's: changing it from the session is not offered to controllers (PlaybackService.onConnectAsync
  // takes COMMAND_CHANGE_MEDIA_ITEMS away), and the player only has it for resumption's setMediaItems. Should a call
  // come anyway, nothing changes and the state shows the engine's queue again.
  override fun handleAddMediaItems(index: Int, mediaItems: List<MediaItem>): ListenableFuture<*> = refused("add")

  override fun handleMoveMediaItems(fromIndex: Int, toIndex: Int, newIndex: Int): ListenableFuture<*> = refused("move")

  override fun handleReplaceMediaItems(fromIndex: Int, toIndex: Int, mediaItems: List<MediaItem>): ListenableFuture<*> =
    refused("replace")

  override fun handleRemoveMediaItems(fromIndex: Int, toIndex: Int): ListenableFuture<*> = refused("remove")

  private fun refused(what: String): ListenableFuture<*> {
    Log.w(TAG, "session: $what media items refused; the queue is the engine's")
    return done()
  }

  /**
   * Sends [command] and completes once the engine has published a newer state (or after a moment, if the command
   * changed nothing), so Media3 shows its placeholder until then rather than the old state.
   */
  private fun send(command: CommandDto): ListenableFuture<*> = sendAll { listOf(command) }

  /**
   * Sends the commands [commands] works out once the engine is there, in order; then as [send].
   *
   * Before the future completes, the engine's newest state is taken: completing it makes [SimpleBasePlayer] read
   * [getState] at once, and the collector in `init` may not have run yet (both wait for the main thread), which would
   * show the state from before the command for a moment.
   */
  private fun sendAll(commands: (Engine) -> List<CommandDto>): ListenableFuture<*> {
    val future = SettableFuture.create<Any?>()
    scope.launch {
      var e: Engine? = null
      try {
        e = engine.await()
        val list = commands(e)
        if (list.isNotEmpty()) {
          // The newest state there is, shown or not: the answer to these commands comes after it.
          val before = maxOf(lastSeq, e.state.value?.seq ?: -1)
          for (c in list) e.dispatch(c)
          withTimeoutOrNull(SETTLE_MS) { e.state.first { (it?.seq ?: -1) > before } }
        }
      } catch (ex: Exception) {
        if (ex is CancellationException) throw ex
        Log.w(TAG, "session command: ${ex.message}")
      } finally {
        // Not after release: the player shows nothing more then.
        if (scope.isActive) e?.let { take(it.state.value) }
        future.set(null)
      }
    }
    return future
  }

  private fun done(): ListenableFuture<*> = SettableFuture.create<Any?>().also { it.set(null) }

  /** What the session tells the system it plays: music, for the lock screen, Bluetooth and OEM sound profiles. */
  private val MUSIC = AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MUSIC).build()

  private companion object {
    const val TAG = "pyxee"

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
          // For playback resumption only: the session needs one of these to set the queue it gets back. Controllers
          // are not given them (PlaybackService.onConnectAsync).
          Player.COMMAND_SET_MEDIA_ITEM,
          Player.COMMAND_CHANGE_MEDIA_ITEMS,
          Player.COMMAND_SET_REPEAT_MODE,
          Player.COMMAND_SET_SHUFFLE_MODE,
          Player.COMMAND_GET_CURRENT_MEDIA_ITEM,
          Player.COMMAND_GET_TIMELINE,
          Player.COMMAND_GET_METADATA,
          // So the session passes on that this is music (setAudioAttributes in getState).
          Player.COMMAND_GET_AUDIO_ATTRIBUTES,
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
