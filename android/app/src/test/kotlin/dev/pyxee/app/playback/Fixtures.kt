package dev.pyxee.app.playback

import dev.pyxee.engine.EntryDto
import dev.pyxee.engine.OriginDto
import dev.pyxee.engine.PlayerStateDto
import dev.pyxee.engine.RepeatDto
import dev.pyxee.engine.RevivalDto
import dev.pyxee.engine.TrackDto
import dev.pyxee.engine.TransportDto

/** Queue entries with ids 10, 11, 12, ... */
internal fun entries(n: Int): List<EntryDto> =
  List(n) { i ->
    EntryDto(
      id = 10L + i,
      track = TrackDto(key = "k$i", title = "Song $i", artist = "Artist $i", durationMs = 200_000L + i),
      origin = OriginDto.User,
    )
  }

internal fun state(
  queue: List<EntryDto> = entries(3),
  current: Long? = queue.firstOrNull()?.id,
  transport: TransportDto = current?.let { TransportDto.Paused(it, loaded = true) } ?: TransportDto.Idle,
  positionMs: Long = 0,
  repeat: RepeatDto = RepeatDto.Off,
  shuffle: Boolean = false,
  revival: RevivalDto? = null,
  seq: Long = 1,
) =
  PlayerStateDto(
    seq = seq,
    transport = transport,
    positionMs = positionMs,
    repeat = repeat,
    shuffle = shuffle,
    autoplay = true,
    canUndo = false,
    queue = queue,
    current = current,
    upcoming = emptyList(),
    revival = revival,
  )
