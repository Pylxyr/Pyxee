package dev.pyxee.app

import android.media.AudioManager

/**
 * What the player does when audio focus changes. Pure, so it is unit tested on the JVM (`FocusPolicyTest`).
 *
 * - A permanent loss (another music app started) pauses and stays paused.
 * - A transient loss (a call, an alarm, a voice assistant) pauses, and playback resumes when focus comes back, but only
 *   if it was playing when the loss came and the listener did not press anything in between.
 * - A loss that "may duck" (a navigation prompt, a notification sound) lowers the music to [DUCK_GAIN] until focus
 *   comes back. Focus is requested with `setWillPauseWhenDucked(true)`, so the system leaves the ducking to the app
 *   instead of lowering the stream itself: the engine's volume ramps over one buffer and never clicks.
 */
class FocusPolicy {
    /** What the bridge does in answer. */
    sealed interface Action {
        data object Pause : Action
        data object Resume : Action
        data class Duck(val gain: Float) : Action
        data object Unduck : Action
        /** The loss is permanent: give focus back so the system does not keep calling. */
        data object Abandon : Action
    }

    private var resumeOnGain = false
    private var ducked = false

    /** The listener pressed play or pause themselves: a pending resume after a call no longer applies. */
    fun listenerActed() {
        resumeOnGain = false
    }

    /** A focus change, as `AudioManager` reports it, while the player was (or was not) playing. */
    fun onFocusChange(change: Int, playing: Boolean): List<Action> {
        val actions = mutableListOf<Action>()
        when (change) {
            AudioManager.AUDIOFOCUS_GAIN -> {
                if (ducked) {
                    ducked = false
                    actions += Action.Unduck
                }
                if (resumeOnGain) {
                    resumeOnGain = false
                    actions += Action.Resume
                }
            }
            AudioManager.AUDIOFOCUS_LOSS -> {
                resumeOnGain = false
                if (ducked) {
                    ducked = false
                    actions += Action.Unduck
                }
                if (playing) actions += Action.Pause
                actions += Action.Abandon
            }
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> {
                if (playing) {
                    resumeOnGain = true
                    actions += Action.Pause
                }
            }
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK -> {
                if (!ducked) {
                    ducked = true
                    actions += Action.Duck(DUCK_GAIN)
                }
            }
        }
        return actions
    }

    /** Focus was given back by the app (playback stopped): nothing is pending any more. */
    fun reset(): List<Action> {
        resumeOnGain = false
        return if (ducked) {
            ducked = false
            listOf(Action.Unduck)
        } else {
            emptyList()
        }
    }

    companion object {
        /** About -14 dB: the prompt is clear over the music, which stays audible. Android ducks to a similar level. */
        const val DUCK_GAIN = 0.2f
    }
}
