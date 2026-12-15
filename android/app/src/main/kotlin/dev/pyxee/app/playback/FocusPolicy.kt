package dev.pyxee.app.playback

/**
 * When Pyxee takes, keeps and gives back audio focus, and when focus changes pause or resume playback. Plain logic
 * with no Android classes, so every rule is tested on the JVM; [PlaybackFocus] feeds it the platform's events and
 * carries out the [Action]s it returns.
 *
 * The engine plays through AAudio, which takes no focus by itself. The rules:
 * - Focus is asked for when playback is wanted (`playWhenReady` turns true), however it was started (the app, the
 *   notification, a headset).
 * - Refused: pause. Delayed (during a call): pause, and play when it is granted.
 * - Lost for good: pause, and give the request up.
 * - Lost for a moment: pause, and resume when it comes back, unless the user paused or played meanwhile.
 * - Lost "may duck": nothing; Android 8+ lowers the volume itself (the request does not ask to pause instead).
 * - The user pauses: focus is given back. A pause this policy asked for keeps the request, so the return is heard.
 */
class FocusPolicy {
  enum class Action {
    /** Ask for focus. Answer with [onRequestResult]. */
    Request,

    /** Give the focus request up. */
    Abandon,

    /** Pause playback (the engine's `Pause`). */
    Pause,

    /** Resume playback (the engine's `Resume`). */
    Resume,
  }

  enum class Result {
    Granted,
    Delayed,
    Failed,
  }

  enum class Change {
    Gain,
    Loss,
    LossTransient,
    LossTransientCanDuck,
  }

  /** A request is registered with the platform (granted, delayed or lost for a moment): it must be abandoned. */
  private var requested = false
  /** Focus is held now. */
  private var held = false
  /** Playback is wanted, as the player last said. */
  private var playing = false
  /** Resume when focus comes back. */
  private var resumeOnGain = false
  /** A pause this policy sent and the player has not shown yet; that `playWhenReady = false` is not the user's. */
  private var ownPause = false

  /** The player's `playWhenReady` changed (or was first seen). */
  fun onPlayWhenReady(wanted: Boolean): List<Action> {
    if (wanted == playing) return emptyList()
    playing = wanted
    if (wanted) {
      // Playback was started by someone (the user, a headset): what was waiting for focus is replaced by this.
      resumeOnGain = false
      ownPause = false
      return if (held) emptyList() else listOf(Action.Request)
    }
    if (ownPause) {
      ownPause = false
      return emptyList()
    }
    resumeOnGain = false
    return abandon()
  }

  /** The user asked to pause (a controller's pause or stop), whether or not playback was still going. */
  fun onUserPause(): List<Action> {
    resumeOnGain = false
    // Already paused by a focus loss: the request is kept only to resume, which is now off.
    return if (playing) emptyList() else abandon()
  }

  /** The answer to [Action.Request]. */
  fun onRequestResult(result: Result): List<Action> =
    when (result) {
      Result.Granted -> {
        requested = true
        held = true
        // The user may have paused while the request was out.
        if (playing) emptyList() else abandon()
      }
      Result.Delayed -> {
        requested = true
        held = false
        if (playing) pauseFor(resume = true) else emptyList()
      }
      Result.Failed -> {
        requested = false
        held = false
        if (playing) pauseFor(resume = false) else emptyList()
      }
    }

  /** A focus change the platform reported. */
  fun onFocusChange(change: Change): List<Action> =
    when (change) {
      Change.Gain -> {
        held = true
        when {
          resumeOnGain -> {
            resumeOnGain = false
            listOf(Action.Resume)
          }
          playing -> emptyList()
          // Nothing to resume (the user paused meanwhile): do not sit on focus.
          else -> abandon()
        }
      }
      Change.Loss -> {
        resumeOnGain = false
        val pause = if (playing) pauseFor(resume = false) else emptyList()
        pause + abandon()
      }
      Change.LossTransient -> {
        held = false
        if (playing) pauseFor(resume = true) else emptyList()
      }
      Change.LossTransientCanDuck -> emptyList()
    }

  /** Headphones were unplugged or a Bluetooth output dropped (`ACTION_AUDIO_BECOMING_NOISY`). */
  fun onBecomingNoisy(): List<Action> {
    resumeOnGain = false
    // The user's pause in effect: when it shows, focus is given back (onPlayWhenReady).
    return if (playing) listOf(Action.Pause) else emptyList()
  }

  /** The service is going away. */
  fun onRelease(): List<Action> {
    resumeOnGain = false
    return abandon()
  }

  private fun pauseFor(resume: Boolean): List<Action> {
    resumeOnGain = resume
    ownPause = true
    return listOf(Action.Pause)
  }

  private fun abandon(): List<Action> {
    held = false
    if (!requested) return emptyList()
    requested = false
    return listOf(Action.Abandon)
  }
}
