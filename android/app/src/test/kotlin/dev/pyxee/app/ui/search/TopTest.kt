package dev.pyxee.app.ui.search

import dev.pyxee.engine.SearchFilterDto
import dev.pyxee.engine.SearchItemDto
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class TopTest {
  @Test
  fun emptyPartialAndFailedAreDistinct() = runBlocking {
    val empty = top { emptyList() } as Results.Top
    assertTrue(empty.missing.isEmpty() && empty.songs.isEmpty())
    val artist = SearchItemDto.Artist("yt-channel:a", "Artist")
    val partial = top {
      when (it) {
        SearchFilterDto.Artists -> listOf(artist)
        SearchFilterDto.Albums -> error("offline")
        else -> emptyList()
      }
    } as Results.Top
    assertEquals(listOf("albums"), partial.missing)
    assertEquals(listOf(artist), partial.artists)
    assertTrue(top { error("offline") } is Results.Failed)
  }

  @Test(expected = CancellationException::class)
  fun cancellationPropagates() {
    runBlocking { top { throw CancellationException("new query") } }
  }
}
