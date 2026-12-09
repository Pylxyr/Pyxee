package dev.pyxee.app.playback

import androidx.media3.common.Player
import dev.pyxee.engine.FailureDto
import dev.pyxee.engine.RepeatDto
import dev.pyxee.engine.RevivalDto
import dev.pyxee.engine.TransportDto
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class SessionViewTest {
  @Test
  fun noStateAndAnEmptyQueueAreEmpty() {
    assertSame(SessionView.Empty, SessionView.of(null))
    assertSame(SessionView.Empty, SessionView.of(state(queue = emptyList(), current = null)))
    assertEquals(Player.STATE_IDLE, SessionView.Empty.playbackState)
    assertFalse(SessionView.Empty.playWhenReady)
    assertNull(SessionView.Empty.current)
  }

  @Test
  fun theCurrentIndexIsTheSelectedEntry() {
    val v = SessionView.of(state(current = 12))
    assertEquals(2, v.currentIndex)
    assertEquals(12L, v.current?.id)
    assertEquals(listOf(10L, 11L, 12L), v.items.map { it.id })
  }

  @Test
  fun noSelectionOrAnUnknownOneIsIndexZero() {
    assertEquals(0, SessionView.of(state(current = null)).currentIndex)
    assertEquals(0, SessionView.of(state(current = 99)).currentIndex)
  }

  @Test
  fun playing() {
    val v = SessionView.of(state(current = 11, transport = TransportDto.Playing(11), positionMs = 4_200))
    assertEquals(Player.STATE_READY, v.playbackState)
    assertTrue(v.playWhenReady)
    assertTrue(v.advancing)
    assertEquals(4_200L, v.positionMs)
    assertNull(v.error)
  }

  @Test
  fun paused() {
    for (loaded in listOf(true, false)) {
      val v = SessionView.of(state(current = 11, transport = TransportDto.Paused(11, loaded), positionMs = 900))
      assertEquals(Player.STATE_READY, v.playbackState)
      assertFalse(v.playWhenReady)
      assertFalse(v.advancing)
      assertEquals(900L, v.positionMs)
    }
  }

  @Test
  fun loadingAndStalledBufferOnTheWayToPlaying() {
    for (t in listOf(TransportDto.Loading(11), TransportDto.Stalled(11))) {
      val v = SessionView.of(state(current = 11, transport = t))
      assertEquals(Player.STATE_BUFFERING, v.playbackState)
      assertTrue(v.playWhenReady)
      assertFalse("the position does not move while $t", v.advancing)
    }
  }

  @Test
  fun idleWithASelectionIsReadyAndWithoutOneHasEnded() {
    val selected = SessionView.of(state(current = 10, transport = TransportDto.Idle))
    assertEquals(Player.STATE_READY, selected.playbackState)
    assertFalse(selected.playWhenReady)
    val ranOut = SessionView.of(state(current = null, transport = TransportDto.Idle))
    assertEquals(Player.STATE_ENDED, ranOut.playbackState)
    assertFalse(ranOut.playWhenReady)
  }

  @Test
  fun failedIsIdleWithTheReason() {
    val v = SessionView.of(state(current = 10, transport = TransportDto.Failed(10, FailureDto.Unavailable)))
    assertEquals(Player.STATE_IDLE, v.playbackState)
    assertFalse(v.playWhenReady)
    assertFalse(v.advancing)
    assertEquals(SessionError("This song is not available.", network = false), v.error)
  }

  @Test
  fun repeatAndShuffle() {
    assertEquals(Player.REPEAT_MODE_OFF, SessionView.of(state(repeat = RepeatDto.Off)).repeatMode)
    assertEquals(Player.REPEAT_MODE_ALL, SessionView.of(state(repeat = RepeatDto.All)).repeatMode)
    assertEquals(Player.REPEAT_MODE_ONE, SessionView.of(state(repeat = RepeatDto.One)).repeatMode)
    assertTrue(SessionView.of(state(shuffle = true)).shuffle)
    assertFalse(SessionView.of(state(shuffle = false)).shuffle)
  }

  @Test
  fun everyFailureHasAMessage() {
    val cases =
      mapOf(
        FailureDto.Offline to SessionError("No connection.", network = true),
        FailureDto.RateLimited to SessionError("YouTube is limiting requests for now.", network = true),
        FailureDto.Unavailable to SessionError("This song is not available.", network = false),
        FailureDto.Decode to SessionError("This song could not be decoded.", network = false),
        FailureDto.FileMissing("gone") to SessionError("The file is no longer there.", network = false),
        FailureDto.Expired(403) to SessionError("The link to this song expired.", network = true),
        FailureDto.Other("boom") to SessionError("This song could not be played.", network = false),
      )
    for ((failure, expected) in cases) assertEquals(expected, SessionError.of(failure, retrying = false))
  }

  @Test
  fun aFailureThatWillBeRetriedSaysSo() {
    val retried = listOf(FailureDto.Offline, FailureDto.RateLimited, FailureDto.Expired(null))
    for (f in retried) assertTrue(SessionError.of(f, retrying = true).message.endsWith(" Pyxee will try again."))
    // What will not come back by trying again does not promise it.
    val final = listOf(FailureDto.Unavailable, FailureDto.Decode, FailureDto.FileMissing("x"), FailureDto.Other("x"))
    for (f in final) assertFalse(SessionError.of(f, retrying = true).message.contains("try again"))
  }

  @Test
  fun aRevivalMeansRetrying() {
    val s =
      state(
        current = 10,
        transport = TransportDto.Failed(10, FailureDto.Offline),
        revival = RevivalDto(attempt = 1, afterMs = 5_000),
      )
    assertEquals("No connection. Pyxee will try again.", SessionView.of(s).error?.message)
  }
}
