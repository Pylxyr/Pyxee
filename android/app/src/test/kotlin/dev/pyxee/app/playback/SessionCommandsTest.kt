package dev.pyxee.app.playback

import androidx.media3.common.Player
import dev.pyxee.app.playback.SessionCommands.INDEX_UNSET
import dev.pyxee.app.playback.SessionCommands.TIME_UNSET
import dev.pyxee.engine.CommandDto
import dev.pyxee.engine.RepeatDto
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SessionCommandsTest {
  private val view = SessionView.of(state(current = 11, positionMs = 30_000))

  @Test
  fun playAndPause() {
    assertEquals(CommandDto.Resume, SessionCommands.playWhenReady(true))
    assertEquals(CommandDto.Pause, SessionCommands.playWhenReady(false))
  }

  @Test
  fun repeatModes() {
    assertEquals(CommandDto.SetRepeat(RepeatDto.Off), SessionCommands.repeat(Player.REPEAT_MODE_OFF))
    assertEquals(CommandDto.SetRepeat(RepeatDto.One), SessionCommands.repeat(Player.REPEAT_MODE_ONE))
    assertEquals(CommandDto.SetRepeat(RepeatDto.All), SessionCommands.repeat(Player.REPEAT_MODE_ALL))
  }

  @Test
  fun nextAndPreviousAreTheEngines() {
    // Whatever index Media3 worked out, the engine decides.
    for (index in listOf(0, 1, 2, 7)) {
      assertEquals(CommandDto.Next, SessionCommands.seek(view, index, TIME_UNSET, Player.COMMAND_SEEK_TO_NEXT))
      assertEquals(CommandDto.Next, SessionCommands.seek(view, index, TIME_UNSET, Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM))
      assertEquals(CommandDto.Previous, SessionCommands.seek(view, index, 0, Player.COMMAND_SEEK_TO_PREVIOUS))
      assertEquals(
        CommandDto.Previous,
        SessionCommands.seek(view, index, TIME_UNSET, Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM),
      )
    }
  }

  @Test
  fun seekingInTheCurrentSongMovesThePosition() {
    assertEquals(
      CommandDto.Seek(61_000),
      SessionCommands.seek(view, 1, 61_000, Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM),
    )
    assertEquals(CommandDto.Seek(0), SessionCommands.seek(view, 1, -5, Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM))
    // The default position of the current song is its start.
    assertEquals(CommandDto.Seek(0), SessionCommands.seek(view, 1, TIME_UNSET, Player.COMMAND_SEEK_TO_DEFAULT_POSITION))
  }

  @Test
  fun seekingToAnotherEntryPlaysIt() {
    assertEquals(CommandDto.PlayEntry(12), SessionCommands.seek(view, 2, TIME_UNSET, Player.COMMAND_SEEK_TO_MEDIA_ITEM))
    assertEquals(CommandDto.PlayEntry(10), SessionCommands.seek(view, 0, 0, Player.COMMAND_SEEK_TO_MEDIA_ITEM))
  }

  @Test
  fun seekingOutsideTheQueueDoesNothing() {
    assertNull(SessionCommands.seek(view, 3, 0, Player.COMMAND_SEEK_TO_MEDIA_ITEM))
    assertNull(SessionCommands.seek(view, -1, 0, Player.COMMAND_SEEK_TO_MEDIA_ITEM))
    assertNull(SessionCommands.seek(SessionView.Empty, 0, 0, Player.COMMAND_SEEK_TO_MEDIA_ITEM))
  }

  @Test
  fun resumptionOffersTheQueueTheSelectionAndThePosition() {
    val r = SessionCommands.resumption(state(current = 12, positionMs = 83_000))
    assertEquals(listOf(10L, 11L, 12L), r.entries.map { it.id })
    assertEquals(2, r.startIndex)
    assertEquals(83_000L, r.startPositionMs)
  }

  @Test
  fun resumptionWithNothingQueuedOffersNothing() {
    assertEquals(SessionCommands.Resumption.Nothing, SessionCommands.resumption(null))
    assertEquals(SessionCommands.Resumption.Nothing, SessionCommands.resumption(state(queue = emptyList())))
    assertEquals(INDEX_UNSET, SessionCommands.Resumption.Nothing.startIndex)
    assertEquals(TIME_UNSET, SessionCommands.Resumption.Nothing.startPositionMs)
  }

  @Test
  fun resumingWhatResumptionOfferedChangesNothing() {
    val s = state(current = 12, positionMs = 83_000)
    val r = SessionCommands.resumption(s)
    val ids = r.entries.map { it.id.toString() }
    assertEquals(emptyList<CommandDto>(), SessionCommands.setItems(s, ids, r.startIndex, r.startPositionMs))
  }

  @Test
  fun settingOurEntriesSelectsAndPositions() {
    val s = state(current = 11, positionMs = 1_000)
    val ids = listOf("10", "11", "12")
    assertEquals(listOf(CommandDto.Seek(5_000)), SessionCommands.setItems(s, ids, 1, 5_000))
    assertEquals(listOf(CommandDto.PlayEntry(12)), SessionCommands.setItems(s, ids, 2, TIME_UNSET))
    assertEquals(listOf(CommandDto.PlayEntry(12)), SessionCommands.setItems(s, ids, 2, 0))
    assertEquals(listOf(CommandDto.PlayEntry(10), CommandDto.Seek(7_000)), SessionCommands.setItems(s, ids, 0, 7_000))
    // No index: keep the selection; no position: keep it too.
    assertEquals(emptyList<CommandDto>(), SessionCommands.setItems(s, ids, INDEX_UNSET, TIME_UNSET))
    assertEquals(emptyList<CommandDto>(), SessionCommands.setItems(s, ids, 1, TIME_UNSET))
    // A subset, in any order, is still ours.
    assertEquals(listOf(CommandDto.PlayEntry(12)), SessionCommands.setItems(s, listOf("12", "10"), 0, TIME_UNSET))
  }

  @Test
  fun anythingButOurEntriesIsRefused() {
    val s = state(current = 11)
    assertNull(SessionCommands.setItems(s, emptyList(), 0, 0))
    assertNull(SessionCommands.setItems(s, listOf("10", "99"), 0, 0))
    assertNull(SessionCommands.setItems(s, listOf("https://example.com/song.mp3"), 0, 0))
    assertNull(SessionCommands.setItems(s, listOf("10", "11"), 2, 0))
    assertNull(SessionCommands.setItems(null, listOf("10"), 0, 0))
    assertNull(SessionCommands.setItems(state(queue = emptyList()), listOf("10"), 0, 0))
  }
}
