package dev.pyxee.engine

import java.util.concurrent.CopyOnWriteArrayList
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.delay
import org.junit.Assert.assertEquals
import org.junit.Test

class EngineStateTest {
  private val engine = Engine(
    object : Bridge {
      override fun call(method: String, argumentsJson: String) = """{"ok":null}"""

      override fun nextEvent(timeoutMs: Int): String? = null
    }
  )

  private fun state(seq: Long, positionMs: Long) =
    PlayerStateDto(
      seq = seq,
      transport = TransportDto.Idle,
      positionMs = positionMs,
      repeat = RepeatDto.Off,
      shuffle = false,
      autoplay = true,
      canUndo = false,
      queue = emptyList(),
      upcoming = emptyList(),
    )

  @Test
  fun theEventThreadOutlivesEventsItCannotRead() = runBlocking {
    val events =
      java.util.concurrent.LinkedBlockingQueue(
        listOf(
          "not json",
          """{"event":"player-position","data":{"seq":1,"positionMs":10,"aKeyThisAppDoesNotKnow":1}}""",
          """{"event":"player-position","data":{"seq":2,"positionMs":4321}}""",
        )
      )
    val e =
      Engine(
        object : Bridge {
          override fun call(method: String, argumentsJson: String) = """{"ok":null}"""

          override fun nextEvent(timeoutMs: Int): String? =
            events.poll(minOf(timeoutMs.toLong(), 50L), java.util.concurrent.TimeUnit.MILLISECONDS)
        }
      )
    e.startReading()
    withTimeout(5_000) { while (e.positionMs.value != 4321L) delay(10) }
    assertEquals(4321L, e.positionMs.value)
  }

  @Test
  fun aStateThatArrivesLateIsDropped() {
    engine.apply(EngineEvent.State(state(5, 1000)))
    engine.apply(EngineEvent.State(state(4, 9000)))
    assertEquals(5L, engine.state.value?.seq)
    assertEquals(1000L, engine.positionMs.value)
  }

  @Test
  fun positionTicksMoveOnlyThePosition() {
    val s = state(5, 1000)
    engine.apply(EngineEvent.State(s))
    engine.apply(EngineEvent.Position(PositionDto(seq = 6, positionMs = 1250)))
    assertEquals(1250L, engine.positionMs.value)
    assertEquals(s, engine.state.value)
    engine.apply(EngineEvent.Position(PositionDto(seq = 3, positionMs = 10)))
    assertEquals(1250L, engine.positionMs.value)
  }

  @Test
  fun positionTicksAreAskedForOnlyWhileTheTimeIsShown() = runBlocking {
    val asked = CopyOnWriteArrayList<String>()
    val e =
      Engine(
        object : Bridge {
          override fun call(method: String, argumentsJson: String): String {
            if (method == "positionEvents") asked += argumentsJson
            return """{"ok":null}"""
          }

          override fun nextEvent(timeoutMs: Int): String? = null
        },
        positionsOffAfterMs = 50,
      )
    suspend fun waitFor(n: Int) = withTimeout(5_000) { while (asked.size < n) delay(10) }
    val seekBar = launch(Dispatchers.Default) { e.positionMs.collect {} }
    waitFor(1)
    assertEquals("""{"on":true}""", asked[0])
    seekBar.cancel()
    waitFor(2)
    assertEquals("""{"on":false}""", asked[1])
  }
}
