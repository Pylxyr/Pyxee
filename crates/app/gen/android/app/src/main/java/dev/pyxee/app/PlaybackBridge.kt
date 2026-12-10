package dev.pyxee.app

import android.annotation.SuppressLint
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioAttributes
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.util.Base64
import android.util.Log
import androidx.core.content.ContextCompat
import androidx.core.net.toUri
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import app.tauri.plugin.Channel
import app.tauri.plugin.JSObject
import com.google.common.util.concurrent.ListenableFuture

/**
 * Everything that outlives the activity: the session's player, the connection to the playback service, audio focus,
 * the headphones coming out and going back in, the wake lock and the network watch. One per process; the activity (and with it the
 * plugin) can be closed and opened again while the music plays on.
 *
 * Runs on the main thread: [update] and the system's callbacks are posted there.
 */
@UnstableApi
@SuppressLint("StaticFieldLeak") // Only the application context is kept.
object PlaybackBridge {
    private const val TAG = "PyxeePlayback"
    private val main = Handler(Looper.getMainLooper())
    private lateinit var app: Context
    private var player: EnginePlayer? = null
    private var controller: ListenableFuture<MediaController>? = null
    private var events: Channel? = null
    private val focus = FocusPolicy()
    private var focusRequest: AudioFocusRequest? = null
    private var hasFocus = false
    private var noisyRegistered = false
    private val headphones = HeadphonesPolicy()
    private var devicesWatched = false
    private var wakeLock: PowerManager.WakeLock? = null
    private var networkWatched = false

    private fun init(context: Context) {
        if (!::app.isInitialized) app = context.applicationContext
    }

    /** The session's player, made on first use. */
    fun player(context: Context): EnginePlayer {
        init(context)
        return player ?: EnginePlayer(Looper.getMainLooper(), ::onSessionCommand).also { player = it }
    }

    /** Where the system's events go (the Rust side's channel). Starts the network watch. */
    fun watch(context: Context, channel: Channel) {
        init(context)
        events = channel
        if (!networkWatched) {
            networkWatched = true
            watchNetwork()
        }
        if (!devicesWatched) {
            devicesWatched = true
            (app.getSystemService(Context.AUDIO_SERVICE) as AudioManager).registerAudioDeviceCallback(devices, main)
        }
    }

    fun emit(kind: String, fill: JSObject.() -> Unit = {}) {
        val channel = events ?: return
        val body = JSObject().apply { put("kind", kind) }.apply(fill)
        try {
            channel.send(body)
        } catch (e: Exception) {
            Log.w(TAG, "event $kind not delivered", e)
        }
    }

    private fun onSessionCommand(command: EnginePlayer.Command) {
        when (command) {
            EnginePlayer.Command.Play -> {
                focus.listenerActed()
                headphones.settled()
                emit("play")
            }
            EnginePlayer.Command.Pause -> {
                focus.listenerActed()
                headphones.settled()
                emit("pause")
            }
            EnginePlayer.Command.Stop -> {
                headphones.settled()
                emit("stop")
            }
            EnginePlayer.Command.Next -> emit("next")
            EnginePlayer.Command.Previous -> emit("previous")
            is EnginePlayer.Command.Seek -> emit("seek") { put("positionMs", command.positionMs) }
        }
    }

    /** The engine's new state (from the Rust side, see `SessionUpdate`). */
    fun update(context: Context, update: SessionArgs) {
        init(context)
        main.post { apply(update) }
    }

    private fun apply(update: SessionArgs) {
        val player = player(app)
        if (!update.active) {
            player.update(null)
            stopPlaying()
            disconnect()
            return
        }
        val previous = currentMirror
        val song = update.song
        val mirror = EnginePlayer.Mirror(
            state = update.state,
            positionMs = update.positionMs,
            entry = song?.let { nextEntry() } ?: previous?.entry ?: nextEntry(),
            title = song?.title ?: previous?.title.orEmpty(),
            artist = song?.artist ?: previous?.artist.orEmpty(),
            durationMs = if (song != null) song.durationMs else previous?.durationMs,
            artworkUri = if (song != null) song.artworkUrl?.toUri() else previous?.artworkUri,
            artworkData = if (song != null) {
                song.artworkData?.let { runCatching { Base64.decode(it, Base64.DEFAULT) }.getOrNull() }
            } else {
                previous?.artworkData
            },
            hasPrevious = song?.hasPrevious ?: previous?.hasPrevious ?: true,
            hasNext = song?.hasNext ?: previous?.hasNext ?: false,
        )
        currentMirror = mirror
        player.update(mirror)
        connect()
        if (update.state == "playing" || update.state == "buffering") startPlaying() else pausePlaying()
    }

    private var currentMirror: EnginePlayer.Mirror? = null
    private var entries = 0L

    /** A new id for each song sent, so the session sees a new item (and a new picture) even for a repeat. */
    private fun nextEntry(): Long = ++entries

    /** Binds the playback service (which creates it and its session) while a song is loaded. */
    private fun connect() {
        if (controller != null) return
        val token = SessionToken(app, ComponentName(app, PlaybackService::class.java))
        controller = MediaController.Builder(app, token).buildAsync()
    }

    private fun disconnect() {
        controller?.let { MediaController.releaseFuture(it) }
        controller = null
        currentMirror = null
    }

    private fun startPlaying() {
        // Playing again, however it came about: earphones connecting later start nothing.
        headphones.settled()
        requestFocus()
        if (!noisyRegistered) {
            ContextCompat.registerReceiver(
                app,
                noisy,
                IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY),
                ContextCompat.RECEIVER_NOT_EXPORTED,
            )
            noisyRegistered = true
        }
        val lock = wakeLock ?: (app.getSystemService(Context.POWER_SERVICE) as PowerManager)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "pyxee:playback")
            .apply { setReferenceCounted(false) }
            .also { wakeLock = it }
        // Released when playback pauses or stops; the timeout is only a safety net for a state that never arrives.
        lock.acquire(WAKE_LOCK_TIMEOUT_MS)
    }

    private fun pausePlaying() {
        if (noisyRegistered) {
            runCatching { app.unregisterReceiver(noisy) }
            noisyRegistered = false
        }
        wakeLock?.takeIf { it.isHeld }?.release()
    }

    private fun stopPlaying() {
        headphones.settled()
        pausePlaying()
        abandonFocus()
        runActions(focus.reset())
    }

    private val noisy = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            // Registered only while playing.
            if (intent.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY && headphones.cameOut(playing = true)) {
                emit("pause")
            }
        }
    }

    /** Earphones going back in play on what their coming out paused, once the system has moved the sound to them. */
    private val devices = object : AudioDeviceCallback() {
        override fun onAudioDevicesAdded(added: Array<out AudioDeviceInfo>) {
            if (headphones.connected(added.filter { it.isSink }.map { it.type })) {
                main.postDelayed({ emit("play") }, ROUTE_SETTLE_MS)
            }
        }
    }

    private val focusListener = AudioManager.OnAudioFocusChangeListener { change ->
        main.post {
            if (change == AudioManager.AUDIOFOCUS_GAIN) hasFocus = true
            runActions(focus.onFocusChange(change, player?.engineActive == true))
        }
    }

    private fun runActions(actions: List<FocusPolicy.Action>) {
        for (action in actions) {
            when (action) {
                FocusPolicy.Action.Pause -> emit("pause")
                FocusPolicy.Action.Resume -> emit("play")
                is FocusPolicy.Action.Duck -> emit("duck") { put("gain", action.gain.toDouble()) }
                FocusPolicy.Action.Unduck -> emit("unduck")
                FocusPolicy.Action.Abandon -> abandonFocus()
            }
        }
    }

    private fun requestFocus() {
        if (hasFocus) return
        val audio = app.getSystemService(Context.AUDIO_SERVICE) as AudioManager
        val request = focusRequest ?: AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_MEDIA)
                    .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                    .build(),
            )
            .setWillPauseWhenDucked(true)
            .setAcceptsDelayedFocusGain(true)
            .setOnAudioFocusChangeListener(focusListener, main)
            .build()
            .also { focusRequest = it }
        when (audio.requestAudioFocus(request)) {
            AudioManager.AUDIOFOCUS_REQUEST_GRANTED -> hasFocus = true
            // A call is going on: wait for the gain (delayed), and do not play over it meanwhile.
            AudioManager.AUDIOFOCUS_REQUEST_DELAYED -> runActions(
                focus.onFocusChange(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT, playing = true),
            )
            else -> emit("pause")
        }
    }

    private fun abandonFocus() {
        val request = focusRequest ?: return
        (app.getSystemService(Context.AUDIO_SERVICE) as AudioManager).abandonAudioFocusRequest(request)
        hasFocus = false
    }

    /** Reports the default network now and whenever it changes: whether there is one, and whether it is metered. */
    private fun watchNetwork() {
        val cm = app.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
        fun report(network: Network?, caps: NetworkCapabilities?) {
            val online = caps?.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) == true
            val metered = caps != null &&
                !caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED) &&
                !(Build.VERSION.SDK_INT >= Build.VERSION_CODES.R &&
                    caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_TEMPORARILY_NOT_METERED))
            emit("network") {
                put("online", online)
                put("metered", metered)
                put("id", network?.networkHandle?.toString())
            }
        }
        val active = cm.activeNetwork
        report(active, active?.let { cm.getNetworkCapabilities(it) })
        cm.registerDefaultNetworkCallback(
            object : ConnectivityManager.NetworkCallback() {
                override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) =
                    report(network, caps)

                override fun onLost(network: Network) = report(null, null)
            },
            main,
        )
    }

    /** A long song plus generous slack: playback that goes on renews the lock on every state change anyway. */
    private const val WAKE_LOCK_TIMEOUT_MS = 3 * 60 * 60 * 1000L

    /** How long after earphones connect the music plays on: the system needs a moment to route the sound to them. */
    private const val ROUTE_SETTLE_MS = 500L
}
