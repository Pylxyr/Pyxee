package dev.pyxee.app.playback

import dev.pyxee.app.playback.FocusPolicy.Action.Abandon
import dev.pyxee.app.playback.FocusPolicy.Action.Pause
import dev.pyxee.app.playback.FocusPolicy.Action.Request
import dev.pyxee.app.playback.FocusPolicy.Action.Resume
import dev.pyxee.app.playback.FocusPolicy.Change
import dev.pyxee.app.playback.FocusPolicy.Result
import org.junit.Assert.assertEquals
import org.junit.Test

class FocusPolicyTest {
  private val p = FocusPolicy()

  /** Playback was started and focus granted. */
  private fun playing() {
    assertEquals(listOf(Request), p.onPlayWhenReady(true))
    assertEquals(emptyList<FocusPolicy.Action>(), p.onRequestResult(Result.Granted))
  }

  @Test
  fun focusIsAskedForWhenPlaybackIsWantedAndOnlyThen() {
    assertEquals(emptyList<FocusPolicy.Action>(), p.onPlayWhenReady(false))
    playing()
    // Already held: a repeated "wanted" asks nothing.
    assertEquals(emptyList<FocusPolicy.Action>(), p.onPlayWhenReady(true))
  }

  @Test
  fun theUsersPauseGivesFocusBack() {
    playing()
    assertEquals(listOf(Abandon), p.onPlayWhenReady(false))
    assertEquals(listOf(Request), p.onPlayWhenReady(true))
  }

  @Test
  fun refusedFocusPausesForGood() {
    assertEquals(listOf(Request), p.onPlayWhenReady(true))
    assertEquals(listOf(Pause), p.onRequestResult(Result.Failed))
    // The pause shows; nothing to give back, nothing to resume.
    assertEquals(emptyList<FocusPolicy.Action>(), p.onPlayWhenReady(false))
    assertEquals(emptyList<FocusPolicy.Action>(), p.onFocusChange(Change.Gain).filter { it == Resume })
  }

  @Test
  fun delayedFocusPausesAndPlaysWhenGranted() {
    assertEquals(listOf(Request), p.onPlayWhenReady(true))
    assertEquals(listOf(Pause), p.onRequestResult(Result.Delayed))
    assertEquals(emptyList<FocusPolicy.Action>(), p.onPlayWhenReady(false))
    assertEquals(listOf(Resume), p.onFocusChange(Change.Gain))
    assertEquals(emptyList<FocusPolicy.Action>(), p.onPlayWhenReady(true))
  }

  @Test
  fun aPermanentLossPausesAndGivesUp() {
    playing()
    assertEquals(listOf(Pause, Abandon), p.onFocusChange(Change.Loss))
    assertEquals(emptyList<FocusPolicy.Action>(), p.onPlayWhenReady(false))
    // Playing again asks again.
    assertEquals(listOf(Request), p.onPlayWhenReady(true))
  }

  @Test
  fun aTransientLossPausesAndResumes() {
    playing()
    assertEquals(listOf(Pause), p.onFocusChange(Change.LossTransient))
    assertEquals(emptyList<FocusPolicy.Action>(), p.onPlayWhenReady(false))
    assertEquals(listOf(Resume), p.onFocusChange(Change.Gain))
    assertEquals(emptyList<FocusPolicy.Action>(), p.onPlayWhenReady(true))
    // Resumed once only.
    assertEquals(emptyList<FocusPolicy.Action>(), p.onFocusChange(Change.Gain))
  }

  @Test
  fun aTransientLossDoesNotResumeAfterTheUserPaused() {
    playing()
    assertEquals(listOf(Pause), p.onFocusChange(Change.LossTransient))
    assertEquals(emptyList<FocusPolicy.Action>(), p.onPlayWhenReady(false))
    // The user presses pause on the notification while already paused: no resume, and focus is let go.
    assertEquals(listOf(Abandon), p.onUserPause())
    assertEquals(emptyList<FocusPolicy.Action>(), p.onFocusChange(Change.Gain))
  }

  @Test
  fun aTransientLossDoesNotResumeAfterTheUserPlayedAndPausedAgain() {
    playing()
    p.onFocusChange(Change.LossTransient)
    p.onPlayWhenReady(false)
    // The user plays during the loss: focus is asked for again (and refused, say, during a call).
    assertEquals(listOf(Request), p.onPlayWhenReady(true))
    assertEquals(listOf(Pause), p.onRequestResult(Result.Failed))
    p.onPlayWhenReady(false)
    assertEquals(emptyList<FocusPolicy.Action>(), p.onFocusChange(Change.Gain).filter { it == Resume })
  }

  @Test
  fun aPauseThatArrivesWithTheLossStillCountsAsOurs() {
    playing()
    p.onFocusChange(Change.LossTransient)
    // The engine's paused state arrives; it is the policy's own pause, so the request is kept.
    assertEquals(emptyList<FocusPolicy.Action>(), p.onPlayWhenReady(false))
    assertEquals(listOf(Resume), p.onFocusChange(Change.Gain))
  }

  @Test
  fun duckingChangesNothing() {
    playing()
    assertEquals(emptyList<FocusPolicy.Action>(), p.onFocusChange(Change.LossTransientCanDuck))
    assertEquals(emptyList<FocusPolicy.Action>(), p.onFocusChange(Change.Gain))
    assertEquals(listOf(Abandon), p.onPlayWhenReady(false))
  }

  @Test
  fun becomingNoisyPausesLikeTheUser() {
    playing()
    assertEquals(listOf(Pause), p.onBecomingNoisy())
    assertEquals(listOf(Abandon), p.onPlayWhenReady(false))
    assertEquals(emptyList<FocusPolicy.Action>(), p.onBecomingNoisy())
  }

  @Test
  fun noisyDuringATransientLossCancelsTheResume() {
    playing()
    p.onFocusChange(Change.LossTransient)
    p.onPlayWhenReady(false)
    assertEquals(emptyList<FocusPolicy.Action>(), p.onBecomingNoisy())
    assertEquals(listOf(Abandon), p.onFocusChange(Change.Gain))
  }

  @Test
  fun focusGrantedAfterTheUserPausedIsGivenBack() {
    assertEquals(listOf(Request), p.onPlayWhenReady(true))
    p.onPlayWhenReady(false)
    assertEquals(listOf(Abandon), p.onRequestResult(Result.Granted))
  }

  @Test
  fun releaseGivesBackWhatIsHeldOnce() {
    assertEquals(emptyList<FocusPolicy.Action>(), p.onRelease())
    playing()
    assertEquals(listOf(Abandon), p.onRelease())
    assertEquals(emptyList<FocusPolicy.Action>(), p.onRelease())
  }
}
