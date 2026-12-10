package dev.pyxee.engine

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class NetworkWatchTest {
  @Test
  fun aConnectionIsMeteredUnlessTheSystemSaysOtherwise() {
    assertTrue(NetworkWatch.metered(notMetered = false, temporarilyNotMetered = false))
    assertFalse(NetworkWatch.metered(notMetered = true, temporarilyNotMetered = false))
    // An unmetered 5G plan: metered by type, not for now.
    assertFalse(NetworkWatch.metered(notMetered = false, temporarilyNotMetered = true))
  }
}
