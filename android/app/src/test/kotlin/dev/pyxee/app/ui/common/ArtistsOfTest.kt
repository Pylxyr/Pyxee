package dev.pyxee.app.ui.common

import org.junit.Assert.assertEquals
import org.junit.Test

class ArtistsOfTest {
  @Test
  fun eachArtistOfASongIsNamedOnce() {
    assertEquals(listOf("Robin", "HOYO-MiX", "Chevy"), artistsOf("Robin, HOYO-MiX & Chevy"))
    assertEquals(listOf("ZUTOMAYO"), artistsOf("ZUTOMAYO"))
    assertEquals(listOf("Eve", "Ado"), artistsOf("Eve feat. Ado"))
    assertEquals(listOf("YOASOBI", "Eve"), artistsOf("YOASOBI x Eve"))
    // A name with "x" or "&" inside a word stays whole.
    assertEquals(listOf("Exxy", "Rock&Roll"), artistsOf("Exxy, Rock&Roll"))
  }
}
