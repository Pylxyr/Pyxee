package dev.pyxee.app

import android.media.AudioManager
import dev.pyxee.app.FocusPolicy.Action
import org.junit.Assert.assertEquals
import org.junit.Test

class FocusPolicyTest {
    @Test
    fun aCallPausesAndTheMusicComesBackAfterIt() {
        val p = FocusPolicy()
        assertEquals(listOf(Action.Pause), p.onFocusChange(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT, playing = true))
        assertEquals(listOf(Action.Resume), p.onFocusChange(AudioManager.AUDIOFOCUS_GAIN, playing = false))
        // Only once.
        assertEquals(emptyList<Action>(), p.onFocusChange(AudioManager.AUDIOFOCUS_GAIN, playing = true))
    }

    @Test
    fun aCallDuringAPauseDoesNotStartTheMusicAfterwards() {
        val p = FocusPolicy()
        assertEquals(emptyList<Action>(), p.onFocusChange(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT, playing = false))
        assertEquals(emptyList<Action>(), p.onFocusChange(AudioManager.AUDIOFOCUS_GAIN, playing = false))
    }

    @Test
    fun theListenerPressingPauseDuringACallCancelsTheResume() {
        val p = FocusPolicy()
        p.onFocusChange(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT, playing = true)
        p.listenerActed()
        assertEquals(emptyList<Action>(), p.onFocusChange(AudioManager.AUDIOFOCUS_GAIN, playing = false))
    }

    @Test
    fun aNavigationPromptDucksOnceAndRestores() {
        val p = FocusPolicy()
        assertEquals(
            listOf(Action.Duck(FocusPolicy.DUCK_GAIN)),
            p.onFocusChange(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK, playing = true),
        )
        assertEquals(
            emptyList<Action>(),
            p.onFocusChange(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK, playing = true),
        )
        assertEquals(listOf(Action.Unduck), p.onFocusChange(AudioManager.AUDIOFOCUS_GAIN, playing = true))
    }

    @Test
    fun anotherPlayerTakingOverPausesForGoodAndGivesFocusBack() {
        val p = FocusPolicy()
        p.onFocusChange(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK, playing = true)
        assertEquals(
            listOf(Action.Unduck, Action.Pause, Action.Abandon),
            p.onFocusChange(AudioManager.AUDIOFOCUS_LOSS, playing = true),
        )
        assertEquals(emptyList<Action>(), p.onFocusChange(AudioManager.AUDIOFOCUS_GAIN, playing = false))
    }

    @Test
    fun aTransientLossThenAPermanentOneNeverResumes() {
        val p = FocusPolicy()
        p.onFocusChange(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT, playing = true)
        p.onFocusChange(AudioManager.AUDIOFOCUS_LOSS, playing = false)
        assertEquals(emptyList<Action>(), p.onFocusChange(AudioManager.AUDIOFOCUS_GAIN, playing = false))
    }

    @Test
    fun resetUnducksAndForgetsAPendingResume() {
        val p = FocusPolicy()
        p.onFocusChange(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK, playing = true)
        assertEquals(listOf(Action.Unduck), p.reset())
        p.onFocusChange(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT, playing = true)
        assertEquals(emptyList<Action>(), p.reset())
        assertEquals(emptyList<Action>(), p.onFocusChange(AudioManager.AUDIOFOCUS_GAIN, playing = false))
    }
}
