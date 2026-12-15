package dev.pyxee.app.ui.theme

import androidx.compose.ui.graphics.Color
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class RoomTest {
  private fun argb(r: Int, g: Int, b: Int) = (0xFF shl 24) or (r shl 16) or (g shl 8) or b

  @Test
  fun oklchGoesBothWays() {
    for (c in listOf(Color(0xFFE5484D), Color(0xFF3E63DD), Color(0xFF30A46C), Color(0xFF888888))) {
      val back = Oklch.of(c).toColor()
      assertEquals(c.red, back.red, 0.004f)
      assertEquals(c.green, back.green, 0.004f)
      assertEquals(c.blue, back.blue, 0.004f)
    }
  }

  @Test
  fun aSmallVividPatchBeatsALargeDullOne() {
    // 85% a dull blue-grey, 15% a vivid orange: the orange is the cover's colour.
    val pixels = IntArray(100) { if (it < 85) argb(90, 96, 110) else argb(240, 120, 20) }
    val seed = Room.seedOf(pixels)
    assertTrue("hue ${seed.h}", Oklch.hueDistance(seed.h, Oklch.of(Color(0xFFF07814)).h) < 10f)
    assertTrue(seed.c > 0.1f)
  }

  @Test
  fun aGreyCoverGivesANearlyNeutralRoom() {
    val pixels = IntArray(100) { argb(20 + it, 20 + it, 22 + it) }
    val seed = Room.seedOf(pixels)
    assertTrue(seed.c <= 0.03f)
  }

  @Test
  fun everyRoomKeepsItsContrast() {
    for (h in 0 until 360 step 15) for (c in listOf(0f, 0.05f, 0.12f, 0.3f)) {
      val room = Room.from(Oklch(0.6f, c, h.toFloat()))
      assertTrue("text h=$h c=$c", contrast(room.text, room.raised) >= 7f)
      assertTrue("dim h=$h c=$c", contrast(room.textDim, room.surface) >= 4.5f)
      assertTrue("accent h=$h c=$c", contrast(room.accent, room.surface) >= 4.5f)
      assertTrue("on accent h=$h c=$c", contrast(room.onAccent, room.accent) >= 4.5f)
    }
  }
}
