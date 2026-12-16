package dev.pyxee.engine


import android.content.Context
import android.util.Log
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.debounce
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.withContext
import kotlinx.serialization.KSerializer
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.builtins.nullable
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.add
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put

/** The equalizer's bands, in Hz (the engine's `pyxee_audio::eq::BAND_HZ`). */
val EQ_BANDS_HZ: List<Double> = listOf(31.25, 62.5, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0)

/** Equalizer gains and the preamp stay within this many tenths of a dB either way (12 dB). */
const val EQ_LIMIT_TENTHS = 120

/** Speed, in thousandths of normal (`pyxee_audio::tune`). */
const val TEMPO_MIN = 500
const val TEMPO_NORMAL = 1000
const val TEMPO_MAX = 2000

/** Pitch, in cents either way. */
const val PITCH_LIMIT = 1200

/** A call the engine refused or could not do. [kind]: `offline`, `rateLimited`, `library`, `arguments`... */
class EngineException(val kind: String, message: String) : Exception(message)

/** What the engine tells the app without being asked. */
sealed interface EngineEvent {
  data class State(val state: PlayerStateDto) : EngineEvent

  data class Position(val position: PositionDto) : EngineEvent

  data class Library(val library: LibrarySnapshotDto) : EngineEvent

  data class Notice(val notice: NoticeDto) : EngineEvent

  data class Quality(val quality: QualityDto) : EngineEvent

  data class Shape(val shape: ShapeDto) : EngineEvent
}

/** The raw boundary, so the parsing and the state rules can be tested without the native library. */
interface Bridge {
  fun call(method: String, argumentsJson: String): String

  fun nextEvent(timeoutMs: Int): String?
}

private object NativeBridge : Bridge {
  override fun call(method: String, argumentsJson: String) = Native.call(method, argumentsJson)

  override fun nextEvent(timeoutMs: Int) = Native.nextEvent(timeoutMs)
}

/**
 * The engine as the app uses it: typed calls (suspending, run off the main thread) and the player's state as flows.
 *
 * One thread reads the engine's events for the life of the process. It waits in Rust on a condition variable, so it
 * costs nothing while nothing happens (no polling: a minute between wake-ups when idle, which Doze does not mind).
 * The engine keeps only the newest snapshot of each kind while nobody reads, so a backgrounded app builds no backlog.
 */
class Engine(
  private val bridge: Bridge,
  private val io: CoroutineDispatcher = Dispatchers.IO,
  /** How long positions keep coming after the last collector of [positionMs] goes (a rotation must not toggle them). */
  private val positionsOffAfterMs: Long = POSITIONS_OFF_AFTER_MS,
) {
  private val _state = MutableStateFlow<PlayerStateDto?>(null)
  private val _positionMs = MutableStateFlow(0L)
  private val _library = MutableStateFlow<LibrarySnapshotDto?>(null)
  private val _events =
    MutableSharedFlow<EngineEvent>(extraBufferCapacity = 64, onBufferOverflow = BufferOverflow.DROP_OLDEST)
  private val reading = AtomicBoolean(false)

  /** The player, newest first: a state that arrives late (lower `seq`) is dropped. Not updated by position ticks. */
  val state: StateFlow<PlayerStateDto?> = _state.asStateFlow()

  /**
   * The playback position, apart from [state] so a tick redraws only what shows the time.
   *
   * The engine sends position ticks only while this has a collector (a visible seek bar, the media session): with
   * none, ticks cost a JSON write, a JNI hop and a parse for nothing, which the bake-off measured at about a third of
   * a playing app's CPU in the background. Collect it with the lifecycle (`collectAsStateWithLifecycle`).
   */
  val positionMs: StateFlow<Long> = _positionMs.asStateFlow()

  /** Which songs are liked and the playlists, kept in step with the library. */
  val library: StateFlow<LibrarySnapshotDto?> = _library.asStateFlow()

  /** Every event, for what wants more than the snapshots (notices, quality, the song's shape). */
  val events: SharedFlow<EngineEvent> = _events.asSharedFlow()

  internal val scope = CoroutineScope(SupervisorJob() + io)

  init {
    scope.launch { followPositionCollectors() }
  }

  /** Turns the engine's position ticks on while [positionMs] has collectors, and off a moment after the last goes. */
  @OptIn(FlowPreview::class)
  private suspend fun followPositionCollectors() {
    _positionMs.subscriptionCount
      .map { it > 0 }
      .distinctUntilChanged()
      .debounce { wanted -> if (wanted) 0L else positionsOffAfterMs }
      .distinctUntilChanged()
      .collect { wanted ->
        try {
          run("positionEvents", buildJsonObject { put("on", wanted) })
          // Ticks only say what changed from now on: catch up with where playback is.
          if (wanted) playerState()
        } catch (e: CancellationException) {
          throw e
        } catch (e: Exception) {
          // Before the engine has started, or an answer that does not read: the next change of collectors tries again.
          android.util.Log.w("pyxee", "position events: ${e.message}")
        }
      }
  }

  /** Applies one event to the flows. Public for tests; the reader thread calls it. */
  fun apply(event: EngineEvent) {
    when (event) {
      is EngineEvent.State -> {
        var taken = false
        _state.update { old ->
          if (old == null || event.state.seq >= old.seq) {
            taken = true
            event.state
          } else old
        }
        if (taken) _positionMs.value = event.state.positionMs
      }
      is EngineEvent.Position -> {
        val current = _state.value
        if (current == null || event.position.seq >= current.seq) _positionMs.value = event.position.positionMs
      }
      is EngineEvent.Library -> _library.value = event.library
      else -> {}
    }
    _events.tryEmit(event)
  }

  /**
   * Reads one event the engine wrote and applies it. One that cannot be read (a key this app does not know, a malformed
   * answer) is logged and dropped: the thread that reads events must not end, or the app stops hearing from the engine.
   */
  private fun receive(text: String) {
    try {
      parseEvent(text)?.let(::apply)
    } catch (e: Exception) {
      Log.w("pyxee", "an event could not be read and was dropped: ${e.message}")
    }
  }

  /** Starts the thread that reads events. Once; later calls do nothing. */
  fun startReading() {
    if (!reading.compareAndSet(false, true)) return
    Thread(
        {
          while (true) {
            val text =
              try {
                bridge.nextEvent(IDLE_WAIT_MS)
              } catch (e: RuntimeException) {
                // The engine failed while waiting (a panic becomes a RuntimeException): wait a little, then ask again.
                Log.w("pyxee", "waiting for an event failed: ${e.message}")
                Thread.sleep(RETRY_WAIT_MS)
                null
              } ?: continue
            receive(text)
          }
        },
        "pyxee-events",
      )
      .apply { isDaemon = true }
      .start()
  }

  /** Runs [method] with [arguments] and reads the answer with [answer]. */
  suspend fun <T> call(method: String, arguments: JsonObject?, answer: KSerializer<T>): T =
    withContext(io) { decodeAnswer(bridge.call(method, arguments?.toString() ?: ""), answer) }

  private suspend fun run(method: String, arguments: JsonObject? = null) {
    call(method, arguments, JsonElement.serializer())
  }

  // ---------------------------------------------------------------- playback

  suspend fun dispatch(command: CommandDto) = run("dispatch", buildJsonObject { put("command", json.encodeToJsonElement(CommandDto.serializer(), command)) })

  suspend fun playerState(): PlayerStateDto = call("state", null, PlayerStateDto.serializer()).also { apply(EngineEvent.State(it)) }

  suspend fun setVolume(percent: Int) = run("setVolume", buildJsonObject { put("percent", percent) })

  /** Writes the queue, the song and where it is to disk now: the process may be ended without warning. */
  suspend fun saveSession() = run("saveSession")

  /** [saveSession] without waiting, for a caller that is going away (a service's `onDestroy`). */
  fun saveSessionSoon() {
    scope.launch {
      try {
        saveSession()
      } catch (e: EngineException) {
        Log.w("pyxee", "save session: ${e.message}")
      }
    }
  }

  /** Tells the engine whether the connection is metered (mobile data, a hotspot): see [NetworkWatch]. */
  suspend fun setMetered(metered: Boolean) = run("setMetered", buildJsonObject { put("metered", metered) })

  // ---------------------------------------------------------------- how it sounds (the app's settings apply these)

  /** Volume levelling on or off; what is playing follows at once. */
  suspend fun setLeveling(on: Boolean) = run("setLeveling", buildJsonObject { put("on", on) })

  /** The loudness, in LUFS, levelling brings songs to. */
  suspend fun setLevelTarget(lufs: Double) = run("setLevelTarget", buildJsonObject { put("lufs", lufs) })

  /** Seconds one song fades into the next, 0 (off) to 12; from the next song change. */
  suspend fun setCrossfade(seconds: Int) = run("setCrossfade", buildJsonObject { put("seconds", seconds.coerceIn(0, 12)) })

  /** Whether automix chooses how measured songs go into each other (a gapless join, a beat-matched mix, an outro mix). */
  suspend fun setAutomix(on: Boolean) = run("setAutomix", buildJsonObject { put("on", on) })

  /**
   * The equalizer: on or off, a preamp, and one gain per band ([EQ_BANDS_HZ]), all in tenths of a dB within
   * ±[EQ_LIMIT_TENTHS].
   */
  suspend fun setEq(enabled: Boolean, preamp: Int, gains: List<Int>) =
    run(
      "setEq",
      buildJsonObject {
        put("enabled", enabled)
        put("preamp", preamp)
        put("gains", buildJsonArray { gains.forEach { add(it) } })
      },
    )

  /** Speed in thousandths of normal ([TEMPO_MIN]..[TEMPO_MAX]) and pitch in cents (±[PITCH_LIMIT]). */
  suspend fun setTune(tempo: Int, pitch: Int) =
    run("setTune", buildJsonObject {
      put("tempo", tempo.coerceIn(TEMPO_MIN, TEMPO_MAX))
      put("pitch", pitch.coerceIn(-PITCH_LIMIT, PITCH_LIMIT))
    })

  /** Whether the next song is fetched ahead on mobile data too (off by default). */
  suspend fun setFetchAheadOnMetered(on: Boolean) = run("setFetchAheadOnMetered", buildJsonObject { put("on", on) })

  // ---------------------------------------------------------------- songs kept on the phone

  suspend fun audioCache(): AudioCacheDto = call("audioCache", null, AudioCacheDto.serializer())

  /** 0 turns keeping songs off and empties it. */
  suspend fun audioCacheSetLimit(limitMb: Long): AudioCacheDto =
    call("audioCacheSetLimit", buildJsonObject { put("limitMb", limitMb) }, AudioCacheDto.serializer())

  /** Removes the songs kept because they played (lists kept offline keep theirs). */
  suspend fun audioCacheClear(): AudioCacheDto = call("audioCacheClear", null, AudioCacheDto.serializer())

  // ---------------------------------------------------------------- the music source

  suspend fun search(query: String, filter: SearchFilterDto = SearchFilterDto.All): SearchResponseDto =
    call(
      "search",
      buildJsonObject {
        put("query", query)
        put("filter", json.encodeToJsonElement(SearchFilterDto.serializer(), filter))
      },
      SearchResponseDto.serializer(),
    )

  suspend fun suggest(prefix: String): List<String> =
    call("suggest", buildJsonObject { put("prefix", prefix) }, ListSerializer(String.serializer()))

  suspend fun explore(): List<ExploreShelfDto> = call("explore", null, ListSerializer(ExploreShelfDto.serializer()))

  /** YouTube Music's moods and genres: their names, and what opens each one's page. */
  suspend fun genres(): List<GenreDto> = call("genres", null, ListSerializer(GenreDto.serializer()))

  /** One mood or genre's page (`params` from [genres]): mostly YouTube Music's own playlists. */
  suspend fun genre(params: String): List<ExploreShelfDto> =
    call("genre", buildJsonObject { put("params", params) }, ListSerializer(ExploreShelfDto.serializer()))

  /** YouTube Music's charts for [country] (an ISO code; null: the country of the network). */
  suspend fun charts(country: String? = null): ChartsDto =
    call("charts", buildJsonObject { if (country != null) put("country", country) }, ChartsDto.serializer())

  suspend fun related(key: String, count: Int): List<TrackDto> =
    call(
      "related",
      buildJsonObject {
        put("key", key)
        put("count", count)
      },
      ListSerializer(TrackDto.serializer()),
    )

  suspend fun playlistTracks(id: String): List<TrackDto> =
    call("playlistTracks", buildJsonObject { put("id", id) }, ListSerializer(TrackDto.serializer()))

  suspend fun artist(id: String): ArtistDto = call("artist", buildJsonObject { put("id", id) }, ArtistDto.serializer())

  // ---------------------------------------------------------------- the library

  suspend fun librarySnapshot(): LibrarySnapshotDto =
    call("library", null, LibrarySnapshotDto.serializer()).also { _library.value = it }

  suspend fun setLiked(track: TrackDto, liked: Boolean) =
    run(
      "setLiked",
      buildJsonObject {
        put("track", json.encodeToJsonElement(TrackDto.serializer(), track))
        put("liked", liked)
      },
    )

  /** How loud the music at the speakers is right now: low, mid and high bands, each an RMS of about 0-1. */
  suspend fun levels(): List<Float> = call("levels", null, ListSerializer(Float.serializer()))

  /** Takes a song out of Home's quick picks for good; true when it was in them. */
  suspend fun picksHide(key: String): Boolean = call("picksHide", buildJsonObject { put("key", key) }, Boolean.serializer())

  /** Puts a song taken out of the quick picks back (Undo). */
  suspend fun picksUnhide(key: String) {
    call("picksUnhide", buildJsonObject { put("key", key) }, JsonElement.serializer())
  }

  /** Forgets every play of a song (it leaves Played lately); returns them, for Undo. */
  suspend fun historyRemove(key: String): List<HistoryItemDto> =
    call("historyRemove", buildJsonObject { put("key", key) }, ListSerializer(HistoryItemDto.serializer()))

  /** Puts plays forgotten by [historyRemove] back. */
  suspend fun historyRestore(items: List<HistoryItemDto>) {
    call(
      "historyRestore",
      buildJsonObject { put("items", json.encodeToJsonElement(ListSerializer(HistoryItemDto.serializer()), items)) },
      JsonElement.serializer(),
    )
  }

  suspend fun home(): HomeDto = call("home", null, HomeDto.serializer())

  suspend fun liked(): List<TrackDto> = call("liked", null, ListSerializer(TrackDto.serializer()))

  suspend fun history(limit: Int): List<HistoryItemDto> =
    call("history", buildJsonObject { put("limit", limit) }, ListSerializer(HistoryItemDto.serializer()))

  suspend fun playlist(id: Long): PlaylistDto = call("playlist", buildJsonObject { put("id", id) }, PlaylistDto.serializer())

  /** A new playlist, with [tracks] in it; answers its id. */
  suspend fun playlistCreate(name: String, tracks: List<TrackDto> = emptyList()): Long =
    call(
      "playlistCreate",
      buildJsonObject {
        put("name", name)
        put("tracks", json.encodeToJsonElement(ListSerializer(TrackDto.serializer()), tracks))
      },
      Long.serializer(),
    )

  suspend fun playlistAdd(id: Long, tracks: List<TrackDto>): AddResultDto =
    call(
      "playlistAdd",
      buildJsonObject {
        put("id", id)
        put("tracks", json.encodeToJsonElement(ListSerializer(TrackDto.serializer()), tracks))
      },
      AddResultDto.serializer(),
    )

  suspend fun smartLists(): List<SmartListDto> = call("smartLists", null, ListSerializer(SmartListDto.serializer()))

  /** The id of an artist's page, found by name (a song knows its artist's name only). */
  /**
   * A song's lyrics: its own .lrc for a local file, else what LRCLIB has (kept for the session, and in the audio
   * cache's sidecar when the song is cached).
   */
  suspend fun lyrics(key: String, title: String, artist: String, durationMs: Long?): LyricsDto =
    call(
      "lyrics",
      buildJsonObject {
        put("key", key)
        put("title", title)
        put("artist", artist)
        put("durationMs", durationMs)
      },
      LyricsDto.serializer(),
    )

  suspend fun artistFind(name: String): String? =
    call("artistFind", buildJsonObject { put("name", name) }, String.serializer().nullable)

  /** The playlist that plays a song's album whole, for Go to album. */
  suspend fun albumPlaylist(title: String, artist: String, releaseId: String?): String? =
    call(
      "albumPlaylist",
      buildJsonObject {
        put("title", title)
        put("artist", artist)
        releaseId?.let { put("releaseId", it) }
      },
      String.serializer().nullable,
    )

  /** Keeps an album or playlist of YouTube Music in the library; answers false if it was there already. */
  suspend fun releaseSave(id: String, title: String, artist: String, subtitle: String, thumbnail: String?): Boolean =
    call(
      "releaseSave",
      buildJsonObject {
        put("id", id)
        put("title", title)
        put("artist", artist)
        put("subtitle", subtitle)
        thumbnail?.let { put("thumbnail", it) }
      },
      Boolean.serializer(),
    )

  suspend fun releaseForget(id: String): SavedReleaseDto? =
    call("releaseForget", buildJsonObject { put("id", id) }, SavedReleaseDto.serializer().nullable)

  /** A station (a Mix's playlist id): its songs. */
  suspend fun station(id: String, count: Int): List<TrackDto> =
    call(
      "station",
      buildJsonObject {
        put("id", id)
        put("count", count)
      },
      ListSerializer(TrackDto.serializer()),
    )

  companion object {
    /** A minute: the reader re-checks this often when the engine is silent. */
    const val IDLE_WAIT_MS = 60_000

    /** How long the event thread waits after asking for an event failed. */
    const val RETRY_WAIT_MS = 1_000L

    /** See [positionsOffAfterMs]. */
    const val POSITIONS_OFF_AFTER_MS = 2_000L

    /** Strict on purpose: the classes are generated from the same Rust, so an unknown key is a bug to see. */
    val json = Json { explicitNulls = false }

    @Volatile private var instance: Engine? = null

    /**
     * The process's engine, started on first use with the app's folders (files: the library and session; cache: kept
     * songs, lyrics, measurements). Safe from any thread; the service and the activity share it.
     */
    fun get(context: Context): Engine =
      instance
        ?: synchronized(this) {
          instance
            ?: run {
              prepare(context)
              Engine(NativeBridge).also {
                it.startReading()
                NetworkWatch.start(context.applicationContext, it, it.scope)
                instance = it
              }
            }
        }

    @Volatile private var prepared = false

    /**
     * Loads the native library, hands it the JVM and the application context, and starts the engine with the app's
     * folders, without reading its events. [get] does this first; a UI that talks to the library's C ABI itself (the
     * Flutter bake-off prototype) calls only this.
     */
    @JvmStatic
    fun prepare(context: Context) =
      synchronized(this) {
        if (prepared) return@synchronized
        val app = context.applicationContext
        Native.init(app)
        val debuggable = app.applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE != 0
        val config = buildJsonObject {
          put("dataDir", app.filesDir.absolutePath)
          put("cacheDir", app.cacheDir.absolutePath)
          // A debug build logs (files/logs/pyxee.log and logcat, tag `pyxee`); a release build writes no log at all.
          if (debuggable) put("logLevel", "info")
        }
        decodeAnswer(Native.start(config.toString()), JsonElement.serializer())
        prepared = true
      }

    /** Reads `{"ok": ..}` as [answer], or throws the `{"err": ..}`. */
    fun <T> decodeAnswer(text: String, answer: KSerializer<T>): T {
      val root = json.parseToJsonElement(text).jsonObject
      root["err"]?.let { err ->
        val e = err.jsonObject
        throw EngineException(
          e["kind"]?.jsonPrimitive?.content ?: "unknown",
          e["message"]?.jsonPrimitive?.content ?: "",
        )
      }
      return json.decodeFromJsonElement(answer, root["ok"] ?: JsonNull)
    }

    /** One event as the engine writes it: `{"event": <name>, "data": ..}`. Null for a name this app does not know. */
    fun parseEvent(text: String): EngineEvent? {
      val root = json.parseToJsonElement(text).jsonObject
      val data = root["data"] ?: return null
      return when (root["event"]?.jsonPrimitive?.content) {
        "player-state" -> EngineEvent.State(json.decodeFromJsonElement(PlayerStateDto.serializer(), data))
        "player-position" -> EngineEvent.Position(json.decodeFromJsonElement(PositionDto.serializer(), data))
        "library-changed" -> EngineEvent.Library(json.decodeFromJsonElement(LibrarySnapshotDto.serializer(), data))
        "notice" -> EngineEvent.Notice(json.decodeFromJsonElement(NoticeDto.serializer(), data))
        "stream-quality" -> EngineEvent.Quality(json.decodeFromJsonElement(QualityDto.serializer(), data))
        "song-shape" -> EngineEvent.Shape(json.decodeFromJsonElement(ShapeDto.serializer(), data))
        else -> null
      }
    }
  }
}
