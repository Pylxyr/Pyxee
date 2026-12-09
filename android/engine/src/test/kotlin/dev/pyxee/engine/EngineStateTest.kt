package dev.pyxee.engine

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
}
