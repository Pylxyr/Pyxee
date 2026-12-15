package dev.pyxee.app

import android.content.Intent
import android.Manifest
import android.content.ComponentName
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.annotation.OptIn
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.ContextCompat
import androidx.core.content.edit
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.withResumed
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import com.google.common.util.concurrent.ListenableFuture
import dev.pyxee.app.settings.Settings
import dev.pyxee.app.playback.PlaybackService
import dev.pyxee.app.ui.shell.HomeRoute
import dev.pyxee.app.ui.shell.LibraryRoute
import dev.pyxee.app.ui.shell.PyxeeApp
import dev.pyxee.app.ui.shell.SearchRoute
import dev.pyxee.app.ui.theme.Room
import dev.pyxee.engine.CommandDto
import dev.pyxee.engine.Engine
import dev.pyxee.engine.TransportDto
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

class MainActivity : ComponentActivity() {
  private var engine by mutableStateOf<Engine?>(null)

  /**
   * Keeps the playback service bound while the app is on screen. The UI reads the engine itself; this connection is
   * only what creates the service and its media session when playback starts here, so Media3 can put it in the
   * foreground. When the app leaves the screen it is released; playback that is going on keeps the service started.
   */
  private var session: ListenableFuture<MediaController>? = null

  private val askNotifications =
    registerForActivityResult(ActivityResultContracts.RequestPermission()) { /* the answer is the system's to keep */ }

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    // The engine opens its library and session from disk: never on the main thread. The UI draws at once and fills
    // in when it is ready.
    lifecycleScope.launch {
      val e = withContext(Dispatchers.Default) { Engine.get(applicationContext).also { Settings.get(applicationContext).apply(it) } }
      engine = e
      askForNotificationsOnFirstPlay(e)
      playTestSongs(e)
    }
    // `-e tab search|library|nowplaying` opens there (tests and benchmarks; harmless otherwise).
    val tab = intent.getStringExtra("tab")
    val start =
      when (tab) {
        "search" -> SearchRoute
        "library" -> LibraryRoute
        else -> HomeRoute
      }
    setContent {
      val e = engine
      if (e == null) Box(Modifier.fillMaxSize().background(Room.Default.background))
      else PyxeeApp(e, start = start, openPlayer = tab == "nowplaying", onDrawn = { reportFullyDrawn() })
    }
  }

  // PlaybackService is Media3 @UnstableApi (it overrides unstable session callbacks); naming its class is all this does.
  @OptIn(UnstableApi::class)
  override fun onStart() {
    super.onStart()
    session = MediaController.Builder(this, SessionToken(this, ComponentName(this, PlaybackService::class.java))).buildAsync()
  }

  override fun onStop() {
    session?.let(MediaController::releaseFuture)
    session = null
    // Off the screen the process may be ended without warning: where the song is goes to disk now.
    engine?.saveSessionSoon()
    super.onStop()
  }

  /**
   * Debug builds: `-e play default` (or `-e play "Artist A,Artist B"`) queues the test songs (TestQueue) and plays
   * them, so a test on the phone never depends on what the home screen offers.
   */
  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    setIntent(intent)
    engine?.let(::playTestSongs)
  }

  private fun playTestSongs(engine: Engine) {
    if (applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE == 0) return
    if (!intent.hasExtra("play")) return
    val artists = TestQueue.artists(intent.getStringExtra("play"))
    lifecycleScope.launch {
      val tracks = TestQueue.tracks(engine, artists)
      if (tracks.isNotEmpty()) engine.dispatch(CommandDto.PlayTracks(tracks, 0))
    }
  }

  /**
   * Android 13+: notifications are asked for when they start to matter, the first time music plays from the app,
   * and once only (the system stops asking after two refusals anyway; Settings can turn them on later). The playback
   * notification itself shows without it (a media session's is exempt); the permission is for Pyxee's other notices.
   */
  private fun askForNotificationsOnFirstPlay(engine: Engine) {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
    val prefs = getSharedPreferences(PREFS, MODE_PRIVATE)
    if (prefs.getBoolean(ASKED_NOTIFICATIONS, false)) return
    lifecycleScope.launch {
      engine.state.first { it?.transport is TransportDto.Playing }
      // On screen when asked (playback may have been started from a headset while the app was in the background).
      withResumed {
        prefs.edit { putBoolean(ASKED_NOTIFICATIONS, true) }
        val granted =
          ContextCompat.checkSelfPermission(this@MainActivity, Manifest.permission.POST_NOTIFICATIONS) ==
            PackageManager.PERMISSION_GRANTED
        if (!granted) askNotifications.launch(Manifest.permission.POST_NOTIFICATIONS)
      }
    }
  }

  private companion object {
    const val PREFS = "app"
    const val ASKED_NOTIFICATIONS = "askedNotifications"
  }
}
