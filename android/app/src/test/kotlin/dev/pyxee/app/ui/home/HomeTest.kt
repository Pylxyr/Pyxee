package dev.pyxee.app.ui.home

import org.junit.Assert.assertEquals
import org.junit.Test

class HomeTest {
  @Test
  fun picksFitTheAvailablePane() {
    assertEquals(1, pickColumns(320))
    assertEquals(1, pickColumns(599))
    assertEquals(2, pickColumns(600))
    assertEquals(2, pickColumns(959))
    assertEquals(3, pickColumns(960))
  }
}
