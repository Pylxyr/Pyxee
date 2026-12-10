package dev.pyxee.app.settings

import android.app.ActivityManager
import android.content.Context
import android.content.SharedPreferences
import android.os.Build
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.core.content.edit
import dev.pyxee.engine.EQ_BANDS_HZ
import dev.pyxee.engine.EQ_LIMIT_TENTHS
import dev.pyxee.engine.Engine
import dev.pyxee.engine.PITCH_LIMIT
import dev.pyxee.engine.TEMPO_MAX
import dev.pyxee.engine.TEMPO_MIN
import dev.pyxee.engine.TEMPO_NORMAL
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch

/** How the app looks: the surfaces, the player's cover, the motion. */
enum class Look(val title: String, val line: String) {
  /** Panes of glass that bend what scrolls under them; the cover fills Now Playing. */
  Glass("Liquid Glass", "Panes that bend the light under them"),
  /** Solid tonal surfaces; the cover takes a new shape with each song, and the controls are big and round. */
  Bloom("Bloom", "Tonal colour and shapes that change with each song"),
  /** The cover on a record that turns while it plays, with the song's progress around it. */
  Vinyl("Vinyl", "A record that turns, progress around its rim"),
  /** True black, hairline frames, and the cover's colour only where it matters. */
  Ink("Ink", "Black, hairlines, one colour"),
}

/** Where the colour comes from. */
enum class Colouring(val title: String) {
  Cover("From the cover"),
  Hue("One colour"),
  Mono("Greyscale"),
}

/** One named EQ curve, in tenths of a dB per band ([EQ_BANDS_HZ]). */
class EqPreset(val name: String, val gains: List<Int>)

val EqPresets: List<EqPreset> =
  listOf(
    EqPreset("Flat", List(EQ_BANDS_HZ.size) { 0 }),
    EqPreset("Bass", listOf(55, 45, 30, 12, 0, 0, 0, 0, 0, 0)),
    EqPreset("Warm", listOf(25, 25, 15, 5, 0, -5, -10, -15, -15, -20)),
    EqPreset("Vocal", listOf(-20, -15, -5, 5, 20, 30, 25, 10, 0, -5)),
    EqPreset("Bright", listOf(-10, -5, 0, 0, 0, 5, 15, 30, 40, 45)),
    EqPreset("Night", listOf(-15, -10, -5, 0, 5, 10, 5, 0, -15, -25)),
    EqPreset("Loud", listOf(40, 30, 10, 0, -10, -10, 0, 15, 30, 35)),
  )

/**
 * The listener's settings, kept in SharedPreferences and readable from Compose (each is snapshot state, so what shows
 * it recomposes when it changes). The ones the engine plays by are handed to it as they change and, through [apply],
 * whenever the process starts: from the activity and from the playback service, whichever comes first.
 */
class Settings private constructor(private val prefs: SharedPreferences, private val lowEnd: Boolean) {
  private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
  private var engine: Engine? = null

  // ---------------------------------------------------------------- look

  var look: Look by enumPref("look", Look.Glass)
  var colouring: Colouring by enumPref("colouring", Colouring.Cover)
  /** 0..360, used with [Colouring.Hue]. */
  var hue: Float by floatPref("hue", 280f)
  /** Black backgrounds instead of the cover's darkest tone (saves power on OLED). */
  var trueBlack: Boolean by boolPref("trueBlack", false)
  /**
   * Fewer effects for a phone that needs it: no glass (no screen recorded every frame, no blur), no music under the
   * seek line, simpler transitions. On by default for a phone with little memory.
   */
  var lightEffects: Boolean by boolPref("lightEffects", lowEnd)
  /** The seek line moves with the music. */
  var reactiveSeek: Boolean by boolPref("reactiveSeek", true)
  /** Lyrics in Now Playing when the song has them. */
  var lyrics: Boolean by boolPref("lyrics", true)

  // ---------------------------------------------------------------- sound

  var crossfade: Int by intPref("crossfade", 0) { e, v -> e.setCrossfade(v) }
  var automix: Boolean by boolPref("automix", false) { e, v -> e.setAutomix(v) }
  var leveling: Boolean by boolPref("leveling", true) { e, v -> e.setLeveling(v) }
  /** LUFS: -14 is what streaming services aim for; -18 leaves more room; -11 is louder. */
  var levelTarget: Float by floatPref("levelTarget", -14f) { e, v -> e.setLevelTarget(v.toDouble()) }
  var eqOn: Boolean by boolPref("eqOn", false) { _, _ -> pushEq() }
  var eqPreamp: Int by intPref("eqPreamp", 0) { _, _ -> pushEq() }
  /** Tenths of a dB per band, as one comma-separated string. */
  private var eqGainsText: String by stringPref("eqGains", "") { _, _ -> pushEq() }
  var eqGains: List<Int>
    get() =
      eqGainsText.split(',').mapNotNull { it.trim().toIntOrNull()?.coerceIn(-EQ_LIMIT_TENTHS, EQ_LIMIT_TENTHS) }.let { g ->
        List(EQ_BANDS_HZ.size) { g.getOrElse(it) { 0 } }
      }
    set(value) {
      eqGainsText = value.joinToString(",") { it.coerceIn(-EQ_LIMIT_TENTHS, EQ_LIMIT_TENTHS).toString() }
    }
  /** Thousandths of normal speed. */
  var tempo: Int by intPref("tempo", TEMPO_NORMAL) { _, _ -> pushTune() }
  /** Cents. */
  var pitch: Int by intPref("pitch", 0) { _, _ -> pushTune() }

  // ---------------------------------------------------------------- data

  var fetchAheadOnMobile: Boolean by boolPref("fetchAheadOnMobile", false) { e, v -> e.setFetchAheadOnMetered(v) }

  /** Hands every setting the engine plays by to [engine]; called once it exists, in each process. */
  fun apply(engine: Engine) {
    if (this.engine === engine) return
    this.engine = engine
    launch { e ->
      e.setCrossfade(crossfade)
      e.setAutomix(automix)
      e.setLeveling(leveling)
      e.setLevelTarget(levelTarget.toDouble())
      e.setEq(eqOn, eqPreamp, eqGains)
      e.setTune(tempo.coerceIn(TEMPO_MIN, TEMPO_MAX), pitch.coerceIn(-PITCH_LIMIT, PITCH_LIMIT))
      e.setFetchAheadOnMetered(fetchAheadOnMobile)
    }
  }

  private var eqJob: Job? = null

  private fun pushEq() {
    eqJob?.cancel()
    eqJob = launch { it.setEq(eqOn, eqPreamp, eqGains) }
  }

  private fun pushTune() = launch { it.setTune(tempo, pitch) }

  private fun launch(block: suspend (Engine) -> Unit): Job? {
    val e = engine ?: return null
    return scope.launch {
      try {
        block(e)
      } catch (t: Exception) {
        Log.w("Settings", "the engine refused a setting", t)
      }
    }
  }

  // ---------------------------------------------------------------- the stored values

  private inner class Stored<T>(
    private val key: String,
    initial: T,
    private val write: SharedPreferences.Editor.(String, T) -> Unit,
    private val toEngine: (suspend (Engine, T) -> Unit)?,
  ) {
    private var state by mutableStateOf(initial)

    operator fun getValue(thisRef: Any?, property: Any?): T = state

    operator fun setValue(thisRef: Any?, property: Any?, value: T) {
      if (value == state) return
      state = value
      prefs.edit { write(key, value) }
      toEngine?.let { send -> launch { send(it, value) } }
    }
  }

  private fun boolPref(key: String, default: Boolean, toEngine: (suspend (Engine, Boolean) -> Unit)? = null) =
    Stored(key, prefs.getBoolean(key, default), { k, v -> putBoolean(k, v) }, toEngine)

  private fun intPref(key: String, default: Int, toEngine: (suspend (Engine, Int) -> Unit)? = null) =
    Stored(key, prefs.getInt(key, default), { k, v -> putInt(k, v) }, toEngine)

  private fun floatPref(key: String, default: Float, toEngine: (suspend (Engine, Float) -> Unit)? = null) =
    Stored(key, prefs.getFloat(key, default), { k, v -> putFloat(k, v) }, toEngine)

  private fun stringPref(key: String, default: String, toEngine: (suspend (Engine, String) -> Unit)? = null) =
    Stored(key, prefs.getString(key, default) ?: default, { k, v -> putString(k, v) }, toEngine)

  private inline fun <reified E : Enum<E>> enumPref(key: String, default: E) =
    Stored(
      key,
      prefs.getString(key, null)?.let { name -> enumValues<E>().firstOrNull { it.name == name } } ?: default,
      { k, v -> putString(k, v.name) },
      null,
    )

  companion object {
    @Volatile private var instance: Settings? = null

    fun get(context: Context): Settings =
      instance
        ?: synchronized(this) {
          instance
            ?: run {
              val app = context.applicationContext
              val memory = ActivityManager.MemoryInfo().also { (app.getSystemService(ActivityManager::class.java)).getMemoryInfo(it) }
              val am = app.getSystemService(ActivityManager::class.java)
              // Little memory, or a version without the blur the glass needs: start with the lighter look.
              val lowEnd = am.isLowRamDevice || memory.totalMem < 3L * 1024 * 1024 * 1024 || Build.VERSION.SDK_INT < 31
              Settings(app.getSharedPreferences("settings", Context.MODE_PRIVATE), lowEnd).also { instance = it }
            }
        }
  }
}

val LocalSettings = staticCompositionLocalOf<Settings> { error("no settings") }
