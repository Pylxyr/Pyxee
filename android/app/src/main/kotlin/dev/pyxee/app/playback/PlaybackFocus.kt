package dev.pyxee.app.playback

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.os.Handler
import android.os.Looper
import androidx.core.content.ContextCompat
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import dev.pyxee.engine.CommandDto

/**
 * Audio focus and "becoming noisy" for the engine's playback, on the platform's own API (minSdk 26 has
 * [AudioFocusRequest]): the decisions are [FocusPolicy]'s, this feeds it and carries them out. Main thread only.
 *
 * - Focus is asked for (usage MEDIA, content MUSIC) when the player's `playWhenReady` turns true.
 * - While playback is wanted, a receiver for `ACTION_AUDIO_BECOMING_NOISY` pauses when headphones are unplugged or a
 *   Bluetooth output drops; it is registered only then.
 */
@UnstableApi
class PlaybackFocus(private val context: Context, private val player: PyxeePlayer) {
  private val policy = FocusPolicy()
  private val audio = context.getSystemService(AudioManager::class.java)
  private val main = Handler(Looper.getMainLooper())

  private val request: AudioFocusRequest =
    AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
      .setAudioAttributes(
        AudioAttributes.Builder()
          .setUsage(AudioAttributes.USAGE_MEDIA)
          .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
          .build()
      )
      // During a call the request is delayed rather than refused, and granted when the call ends.
      .setAcceptsDelayedFocusGain(true)
      // Let the system duck us (Android 8+ does it by itself); "may duck" losses then change nothing here.
      .setWillPauseWhenDucked(false)
      .setOnAudioFocusChangeListener(::onFocusChange, main)
      .build()

  private val noisy =
    object : BroadcastReceiver() {
      override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) apply(policy.onBecomingNoisy())
      }
    }
  private var noisyRegistered = false

  private val listener =
    object : Player.Listener {
      override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) = followPlayWhenReady(playWhenReady)
    }

  init {
    player.addListener(listener)
    followPlayWhenReady(player.playWhenReady)
  }

  /** A controller paused or stopped: see [FocusPolicy.onUserPause]. */
  fun userPaused() = apply(policy.onUserPause())

  /** Gives focus back and stops listening; the service is going away. */
  fun release() {
    player.removeListener(listener)
    setNoisyReceiver(false)
    apply(policy.onRelease())
  }

  private fun followPlayWhenReady(playWhenReady: Boolean) {
    setNoisyReceiver(playWhenReady)
    apply(policy.onPlayWhenReady(playWhenReady))
  }

  private fun onFocusChange(change: Int) {
    val c =
      when (change) {
        AudioManager.AUDIOFOCUS_GAIN -> FocusPolicy.Change.Gain
        AudioManager.AUDIOFOCUS_LOSS -> FocusPolicy.Change.Loss
        AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> FocusPolicy.Change.LossTransient
        AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK -> FocusPolicy.Change.LossTransientCanDuck
        else -> return
      }
    apply(policy.onFocusChange(c))
  }

  private fun apply(actions: List<FocusPolicy.Action>) {
    for (a in actions) {
      when (a) {
        FocusPolicy.Action.Request -> {
          val result =
            when (audio.requestAudioFocus(request)) {
              AudioManager.AUDIOFOCUS_REQUEST_GRANTED -> FocusPolicy.Result.Granted
              AudioManager.AUDIOFOCUS_REQUEST_DELAYED -> FocusPolicy.Result.Delayed
              else -> FocusPolicy.Result.Failed
            }
          apply(policy.onRequestResult(result))
        }
        FocusPolicy.Action.Abandon -> audio.abandonAudioFocusRequest(request)
        FocusPolicy.Action.Pause -> player.command(CommandDto.Pause)
        FocusPolicy.Action.Resume -> player.command(CommandDto.Resume)
      }
    }
  }

  private fun setNoisyReceiver(on: Boolean) {
    if (on == noisyRegistered) return
    noisyRegistered = on
    if (on) {
      // A system broadcast: delivered to a receiver that is not exported.
      ContextCompat.registerReceiver(
        context,
        noisy,
        IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY),
        ContextCompat.RECEIVER_NOT_EXPORTED,
      )
    } else {
      context.unregisterReceiver(noisy)
    }
  }
}
