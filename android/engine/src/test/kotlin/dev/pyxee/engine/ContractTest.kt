package dev.pyxee.engine

import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The JSON the engine really sends (saved by crates/ffi/tests/engine.rs) read with the generated classes, strictly: a
 * field one side has and the other does not fails here.
 */
class ContractTest {
  private val samples =
    Engine.json
      .parseToJsonElement(javaClass.getResource("/engine-samples.json")!!.readText())
      .jsonObject

  private fun answer(name: String) = samples["answers"]!!.jsonObject[name]!!.toString()

  @Test
  fun everyEventTheEngineSentIsRead() {
    val events = samples["events"]!!.jsonArray
    assertTrue(events.size >= 3)
    for (e in events) assertNotNull("not read: $e", Engine.parseEvent(e.toString()))
  }

  @Test
  fun everyAnswerIsReadAsItsType() {
    val state = Engine.decodeAnswer(answer("state"), PlayerStateDto.serializer())
    assertEquals(3, state.queue.size)
    Engine.decodeAnswer(answer("library"), LibrarySnapshotDto.serializer())
    Engine.decodeAnswer(answer("home"), HomeDto.serializer())
    assertEquals(1, Engine.decodeAnswer(answer("liked"), ListSerializer(TrackDto.serializer())).size)
    assertEquals(3, Engine.decodeAnswer(answer("playlist"), PlaylistDto.serializer()).entries.size)
    Engine.decodeAnswer(answer("searchFilters"), ListSerializer(FilterInfoDto.serializer()))
    Engine.decodeAnswer(answer("audioCache"), AudioCacheDto.serializer())
  }

  @Test
  fun anErrorAnswerIsThrownWithItsKind() {
    val e = assertThrows(EngineException::class.java) { Engine.decodeAnswer(answer("error"), JsonElement.serializer()) }
    assertEquals("unknown", e.kind)
  }

  @Test
  fun commandsAreWrittenAsTheEngineReadsThem() {
    val json = Engine.json.encodeToString(CommandDto.serializer(), CommandDto.Seek(ms = 1500))
    assertEquals("""{"type":"seek","ms":1500}""", json)
    assertEquals("""{"type":"toggle"}""", Engine.json.encodeToString(CommandDto.serializer(), CommandDto.Toggle))
  }
}
