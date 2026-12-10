package dev.pyxee.app.playback

import android.app.PendingIntent
import android.content.Intent
import android.util.Log
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.DefaultMediaNotificationProvider
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSession.ConnectionResult
import androidx.media3.session.MediaSession.ControllerInfo
import androidx.media3.session.MediaSession.MediaItemsWithStartPosition
import androidx.media3.session.MediaSessionService
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import com.google.common.util.concurrent.SettableFuture
import dev.pyxee.app.settings.Settings
import dev.pyxee.app.MainActivity
import dev.pyxee.app.R
import dev.pyxee.engine.Engine
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch

/**
 * The media session's home: the notification and the foreground service (Media3 runs both), the lock screen, headset
 * and Bluetooth buttons, the system's media controls and playback resumption. The UI does not go through it; it reads
 * the [Engine] itself (ARCHITECTURE-ANDROID.md).
 *
 * The session is made in [onCreate], at once, since a media button or a resumption request may be what started the
 * service and is waiting for it. The engine opens its library and session from disk, so it is fetched off the main
 * thread and the player waits for it.
 */
@UnstableApi
class PlaybackService : MediaSessionService() {
  private val scope = MainScope()
  private lateinit var engine: Deferred<Engine>
  /** The engine once it is there, for [onDestroy], which cannot wait for it. */
  private var started: Engine? = null
  private lateinit var player: PyxeePlayer
  private lateinit var focus: PlaybackFocus
  private var session: MediaSession? = null

  override fun onCreate() {
    super.onCreate()
    engine = scope.async(Dispatchers.IO) { Engine.get(applicationContext).also { Settings.get(applicationContext).apply(it) } }
    scope.launch { started = engine.await() }
    player = PyxeePlayer(engine)
    focus = PlaybackFocus(this, player)
    // The status bar shows the logo, not Media3's generic play glyph.
    setMediaNotificationProvider(
      DefaultMediaNotificationProvider.Builder(this).build().apply { setSmallIcon(R.drawable.ic_stat_pyxee) }
    )
    session =
      MediaSession.Builder(this, SessionPlayer(player, onUserPause = focus::userPaused))
        .setCallback(Callback())
        .setSessionActivity(openApp())
        .build()
  }

  override fun onGetSession(controllerInfo: ControllerInfo): MediaSession? = session

  /**
   * Swiped away from recents: playback that is going on (the service is in the foreground and playback is wanted)
   * keeps going; otherwise everything stops. Media3's default, written out so it stays this way. It differs in one
   * point: "going on" counts a song that is loading (Media3 checks `isPlaying`, which is false while buffering), so a
   * swipe during a song change does not stop the music.
   */
  override fun onTaskRemoved(rootIntent: Intent?) {
    if (!isPlaybackOngoing || !player.playWhenReady) pauseAllPlayersAndStopSelf()
  }

  override fun onDestroy() {
    // The service ends (playback stopped, the app swiped away): where the song is goes to disk.
    started?.saveSessionSoon()
    focus.release()
    session?.run {
      player.release()
      release()
    }
    session = null
    scope.cancel()
    super.onDestroy()
  }

  /** Opens the app as its launcher icon does: back to the task that is there, or a new one. */
  private fun openApp(): PendingIntent =
    PendingIntent.getActivity(
      this,
      0,
      Intent(this, MainActivity::class.java)
        .setAction(Intent.ACTION_MAIN)
        .addCategory(Intent.CATEGORY_LAUNCHER)
        .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
      PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

  private inner class Callback : MediaSession.Callback {
    /**
     * Who may do what: Media3's defaults (trusted controllers, such as the system and apps allowed to control
     * media, get every command; others read only), without changing the queue. The queue is the engine's; the
     * player has `COMMAND_SET_MEDIA_ITEM` and `COMMAND_CHANGE_MEDIA_ITEMS` only so the session can apply playback
     * resumption, which it does on the player itself, not through a controller.
     */
    override fun onConnectAsync(session: MediaSession, controller: ControllerInfo): ListenableFuture<ConnectionResult> {
      val defaults = ConnectionResult.AcceptedResultBuilder(session, controller).build()
      val commands =
        defaults.availablePlayerCommands
          .buildUpon()
          .removeAll(Player.COMMAND_SET_MEDIA_ITEM, Player.COMMAND_CHANGE_MEDIA_ITEMS)
          .build()
      return Futures.immediateFuture(
        ConnectionResult.AcceptedResultBuilder(session, controller).setAvailablePlayerCommands(commands).build()
      )
    }

    /**
     * Play was asked for with nothing loaded (a headset or Bluetooth button after the process had gone, the
     * system's resume control): the engine's queue, the selected entry and where it was, as the engine restored
     * them from its saved session when it started. Also asked without playing ([isForPlayback] false) for what to
     * show.
     */
    override fun onPlaybackResumption(
      mediaSession: MediaSession,
      controller: ControllerInfo,
      isForPlayback: Boolean,
    ): ListenableFuture<MediaItemsWithStartPosition> {
      val future = SettableFuture.create<MediaItemsWithStartPosition>()
      scope.launch {
        try {
          // The engine restores its session while it starts; the state it gives after that is the restored one.
          val state = engine.await().playerState()
          val r = SessionCommands.resumption(state)
          future.set(MediaItemsWithStartPosition(r.entries.map { it.toMediaItem() }, r.startIndex, r.startPositionMs))
        } catch (e: Exception) {
          if (e is CancellationException) {
            future.cancel(false)
            throw e
          }
          Log.w("pyxee", "playback resumption: ${e.message}")
          future.setException(e)
        }
      }
      return future
    }
  }
}
