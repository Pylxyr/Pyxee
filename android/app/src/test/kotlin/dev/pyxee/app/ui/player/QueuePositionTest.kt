package dev.pyxee.app.ui.player

import org.junit.Assert.assertEquals
import org.junit.Test

class QueuePositionTest {
  @Test
  fun missingFirstAndLast() {
    assertEquals("0 songs", queuePosition(0, -1))
    assertEquals("1 song", queuePosition(1, -1))
    assertEquals("Now playing · 1 of 9", queuePosition(9, 0))
    assertEquals("Now playing · 9 of 9", queuePosition(9, 8))
  }
}
