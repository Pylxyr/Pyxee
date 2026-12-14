package dev.pyxee.engine

import kotlinx.coroutines.cancelChildren
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class NetworkWatchTest {
  @Test
  fun deliveryIsOrderedAndOnlySuccessfulReportsAreDeduplicated() = runBlocking {
    val attempts = mutableListOf<Boolean>()
    val reports = MeteredReports(this, { value ->
      if (!value) delay(20)
      attempts.add(value)
      if (attempts.size == 2) error("bridge unavailable")
    }, {})
    try {
      listOf(false, true, true, true, false).forEach(reports::report)
      withTimeout(3000) { while (attempts.size < 4) delay(5) }
      assertEquals(listOf(false, true, true, false), attempts)
    } finally {
      coroutineContext.cancelChildren()
    }
  }

  @Test
  fun aConnectionIsMeteredUnlessTheSystemSaysOtherwise() {
    assertTrue(NetworkWatch.metered(notMetered = false, temporarilyNotMetered = false))
    assertFalse(NetworkWatch.metered(notMetered = true, temporarilyNotMetered = false))
    // An unmetered 5G plan: metered by type, not for now.
    assertFalse(NetworkWatch.metered(notMetered = false, temporarilyNotMetered = true))
  }
}
