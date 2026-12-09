package dev.pyxee.app

import android.Manifest
import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ContentUris
import android.content.Intent
import android.content.res.Configuration
import android.net.Uri
import android.os.Build
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.view.HapticFeedbackConstants
import android.view.View
import android.webkit.WebView
import androidx.activity.BackEventCompat
import androidx.activity.OnBackPressedCallback
import androidx.activity.result.ActivityResult
import androidx.appcompat.app.AppCompatActivity
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.media3.common.util.UnstableApi
import androidx.webkit.ScriptHandler
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import app.tauri.PermissionState
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Channel
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.util.concurrent.Executors
import kotlin.math.roundToInt

/** The permission aliases: reading audio files (Android 13 and later) and storage (earlier versions). */
private const val AUDIO = "audio"
private const val STORAGE = "storage"

@InvokeArg
class WatchArgs {
    lateinit var channel: Channel
}

@InvokeArg
class BarsArgs {
    var dark: Boolean? = null
}

@InvokeArg
class BackArgs {
    var enabled: Boolean = false
}

@InvokeArg
class HapticArgs {
    lateinit var kind: String
}

@InvokeArg
class UrlArgs {
    lateinit var url: String
}

@InvokeArg
class PickArgs {
    var mimeTypes: Array<String> = arrayOf("*/*")
    var multiple: Boolean = false
    /** Keep the right to read the picked files after a restart (songs added to the library, a backdrop video). */
    var persist: Boolean = false
}

@InvokeArg
class CreateArgs {
    lateinit var fileName: String
    var mimeType: String = "application/octet-stream"
}

@InvokeArg
class UriArgs {
    lateinit var uri: String
}

/**
 * Pyxee's own Android plugin (loaded by `shell/android.rs`): the media session ([PlaybackBridge]), the system bars and
 * the safe-area insets of the page, the browser, the songs in the phone's media store and the system's document picker.
 */
@UnstableApi
@TauriPlugin(
    permissions = [
        Permission(strings = [Manifest.permission.READ_MEDIA_AUDIO], alias = AUDIO),
        Permission(strings = [Manifest.permission.READ_EXTERNAL_STORAGE], alias = STORAGE),
    ],
)
class PyxeePlugin(private val activity: Activity) : Plugin(activity) {
    /** Off the main thread: the media store and the document provider can be slow (a big library, a cloud drive). */
    private val io = Executors.newSingleThreadExecutor()
    private var webView: WebView? = null
    private var insetsScript: ScriptHandler? = null

    /**
     * The system's Back (the gesture or the button). Enabled only while the page has something to go back to (a sheet,
     * Now Playing, an earlier page; the page says so with [setBack]), so that otherwise the system takes it and plays its
     * own predictive animation back to the home screen. While the gesture is held its progress goes to the page, which
     * previews what Back will do; the page then does it, or puts things back when the gesture is cancelled.
     */
    private val back = object : OnBackPressedCallback(false) {
        override fun handleOnBackStarted(backEvent: BackEventCompat) = dispatchBack("start", backEvent)

        override fun handleOnBackProgressed(backEvent: BackEventCompat) = dispatchBack("progress", backEvent)

        override fun handleOnBackCancelled() = dispatchBack("cancel", null)

        override fun handleOnBackPressed() = dispatchBack("back", null)
    }

    /** A `pyxee-back` event on the page's window: `{ phase, progress, edge }` (edge: `left`, `right` or `none`). */
    private fun dispatchBack(phase: String, event: BackEventCompat?) {
        val view = webView ?: return
        val progress = event?.progress ?: if (phase == "back") 1f else 0f
        val edge = when (event?.swipeEdge) {
            BackEventCompat.EDGE_LEFT -> "left"
            BackEventCompat.EDGE_RIGHT -> "right"
            else -> "none"
        }
        view.evaluateJavascript(
            "window.dispatchEvent(new CustomEvent('pyxee-back',{detail:{phase:'$phase',progress:$progress,edge:'$edge'}}))",
            null,
        )
    }

    override fun load(webView: WebView) {
        this.webView = webView
        val dispatcher = (activity as AppCompatActivity).onBackPressedDispatcher
        // Before Android 12, Back on the last screen finishes the activity (from 12 on the system only moves the app to
        // the background). The music plays on in its service either way, but a finished activity starts over when it is
        // opened again: send the app to the background instead, as Android 12 does. Added before [back], so [back] goes
        // first whenever the page takes Back.
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
            dispatcher.addCallback(activity, object : OnBackPressedCallback(true) {
                override fun handleOnBackPressed() {
                    activity.moveTaskToBack(true)
                }
            })
        }
        dispatcher.addCallback(activity, back)
        val root = activity.findViewById<View>(android.R.id.content)
        ViewCompat.setOnApplyWindowInsetsListener(root) { view, insets ->
            injectInsets(insets)
            ViewCompat.onApplyWindowInsets(view, insets)
        }
        ViewCompat.requestApplyInsets(root)
    }

    /**
     * The status bar, navigation bar and display cutout as `--safe-area-inset-*` properties on the page's root, in CSS
     * pixels. The page uses them with `env(safe-area-inset-*)` as the fallback: WebView before 140 reports wrong
     * `env()` values for an edge-to-edge app, and before 144 only for a full-screen WebView. A document-start script
     * keeps them across reloads.
     */
    private fun injectInsets(insets: WindowInsetsCompat) {
        val view = webView ?: return
        val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
        val density = activity.resources.displayMetrics.density
        fun css(px: Int) = "${(px / density).roundToInt()}px"
        val script = buildString {
            append("(function(){var s=document.documentElement.style;")
            append("s.setProperty('--safe-area-inset-top','${css(bars.top)}');")
            append("s.setProperty('--safe-area-inset-right','${css(bars.right)}');")
            append("s.setProperty('--safe-area-inset-bottom','${css(bars.bottom)}');")
            append("s.setProperty('--safe-area-inset-left','${css(bars.left)}');})();")
        }
        view.evaluateJavascript(script, null)
        if (WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)) {
            insetsScript?.remove()
            insetsScript = WebViewCompat.addDocumentStartJavaScript(view, script, setOf("*"))
        }
    }

    override fun onResume(activity: AppCompatActivity) {
        PlaybackBridge.emit("visible") { put("visible", true) }
    }

    override fun onStop(activity: AppCompatActivity) {
        PlaybackBridge.emit("visible") { put("visible", false) }
    }

    @Command
    fun watch(invoke: Invoke) {
        val args = invoke.parseArgs(WatchArgs::class.java)
        PlaybackBridge.watch(activity, args.channel)
        invoke.resolve()
    }

    @Command
    fun session(invoke: Invoke) {
        PlaybackBridge.update(activity, invoke.parseArgs(SessionArgs::class.java))
        invoke.resolve()
    }

    /** Dark icons on a light page and light icons on a dark one; `dark` unset follows the system's theme. */
    @Command
    fun setBars(invoke: Invoke) {
        val dark = invoke.parseArgs(BarsArgs::class.java).dark
            ?: ((activity.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) ==
                Configuration.UI_MODE_NIGHT_YES)
        activity.runOnUiThread {
            WindowCompat.getInsetsController(activity.window, activity.window.decorView).apply {
                isAppearanceLightStatusBars = !dark
                isAppearanceLightNavigationBars = !dark
            }
            invoke.resolve()
        }
    }

    /** Whether the page takes Back (see [back]). */
    @Command
    fun setBack(invoke: Invoke) {
        val enabled = invoke.parseArgs(BackArgs::class.java).enabled
        activity.runOnUiThread {
            back.isEnabled = enabled
            invoke.resolve()
        }
    }

    /**
     * A short tap of the vibration motor, as the system's own controls give one: `tick` (a step past a mark), `confirm`
     * (a choice taken: a like, a sheet settling open), `reject` (a gesture let go without effect) and `press` (a long
     * press). The system's "touch feedback" setting decides whether it is felt; no permission is needed.
     */
    @Command
    fun haptic(invoke: Invoke) {
        val constant = when (invoke.parseArgs(HapticArgs::class.java).kind) {
            "tick" -> HapticFeedbackConstants.CLOCK_TICK
            "confirm" -> if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) HapticFeedbackConstants.CONFIRM else HapticFeedbackConstants.VIRTUAL_KEY
            "reject" -> if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) HapticFeedbackConstants.REJECT else HapticFeedbackConstants.LONG_PRESS
            "press" -> HapticFeedbackConstants.LONG_PRESS
            else -> {
                invoke.reject("Unknown haptic.")
                return
            }
        }
        activity.runOnUiThread {
            (webView ?: activity.window.decorView).performHapticFeedback(constant)
            invoke.resolve()
        }
    }

    @Command
    fun openUrl(invoke: Invoke) {
        val url = invoke.parseArgs(UrlArgs::class.java).url
        val uri = Uri.parse(url)
        if (uri.scheme != "https") {
            invoke.reject("Only https addresses are opened.")
            return
        }
        try {
            activity.startActivity(
                Intent(Intent.ACTION_VIEW, uri).addCategory(Intent.CATEGORY_BROWSABLE),
            )
            invoke.resolve()
        } catch (e: ActivityNotFoundException) {
            invoke.reject("No browser is installed.")
        }
    }

    private fun audioAlias() = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) AUDIO else STORAGE

    /** Whether the app may read the songs on the phone: `granted`, `denied` or `prompt`. */
    @Command
    fun audioPermission(invoke: Invoke) {
        invoke.resolve(JSObject().put("state", permissionName(getPermissionState(audioAlias()))))
    }

    @Command
    fun requestAudioPermission(invoke: Invoke) {
        if (getPermissionState(audioAlias()) == PermissionState.GRANTED) {
            invoke.resolve(JSObject().put("state", "granted"))
        } else {
            requestPermissionForAlias(audioAlias(), invoke, "audioPermissionResult")
        }
    }

    @PermissionCallback
    private fun audioPermissionResult(invoke: Invoke) {
        invoke.resolve(JSObject().put("state", permissionName(getPermissionState(audioAlias()))))
    }

    private fun permissionName(state: PermissionState?) = when (state) {
        PermissionState.GRANTED -> "granted"
        PermissionState.DENIED -> "denied"
        else -> "prompt"
    }

    /** Every song in the phone's media store (music only: no ringtones, recordings or notification sounds). */
    @Command
    fun queryAudio(invoke: Invoke) {
        if (getPermissionState(audioAlias()) != PermissionState.GRANTED) {
            invoke.reject("Pyxee is not allowed to read the music on this phone.", "permission")
            return
        }
        io.execute {
            try {
                val collection = MediaStore.Audio.Media.getContentUri(MediaStore.VOLUME_EXTERNAL)
                val columns = arrayOf(
                    MediaStore.Audio.Media._ID,
                    MediaStore.Audio.Media.TITLE,
                    MediaStore.Audio.Media.ARTIST,
                    MediaStore.Audio.Media.ALBUM,
                    MediaStore.Audio.Media.DURATION,
                    MediaStore.Audio.Media.SIZE,
                    MediaStore.Audio.Media.DATE_MODIFIED,
                    MediaStore.Audio.Media.DISPLAY_NAME,
                )
                val songs = JSArray()
                activity.contentResolver.query(
                    collection,
                    columns,
                    "${MediaStore.Audio.Media.IS_MUSIC} != 0",
                    null,
                    null,
                )?.use { c ->
                    val id = c.getColumnIndexOrThrow(MediaStore.Audio.Media._ID)
                    val title = c.getColumnIndexOrThrow(MediaStore.Audio.Media.TITLE)
                    val artist = c.getColumnIndexOrThrow(MediaStore.Audio.Media.ARTIST)
                    val album = c.getColumnIndexOrThrow(MediaStore.Audio.Media.ALBUM)
                    val duration = c.getColumnIndexOrThrow(MediaStore.Audio.Media.DURATION)
                    val size = c.getColumnIndexOrThrow(MediaStore.Audio.Media.SIZE)
                    val modified = c.getColumnIndexOrThrow(MediaStore.Audio.Media.DATE_MODIFIED)
                    val name = c.getColumnIndexOrThrow(MediaStore.Audio.Media.DISPLAY_NAME)
                    while (c.moveToNext()) {
                        val uri = ContentUris.withAppendedId(collection, c.getLong(id))
                        songs.put(
                            JSObject()
                                .put("uri", uri.toString())
                                .put("title", c.getString(title)?.takeIf { it.isNotBlank() } ?: c.getString(name))
                                .put("artist", c.getString(artist)?.takeUnless { it == MediaStore.UNKNOWN_STRING })
                                .put("album", c.getString(album)?.takeUnless { it == MediaStore.UNKNOWN_STRING })
                                .put("durationMs", c.getLong(duration).takeIf { it > 0 })
                                .put("size", c.getLong(size))
                                .put("modified", c.getLong(modified)),
                        )
                    }
                }
                invoke.resolve(JSObject().put("songs", songs))
            } catch (e: Exception) {
                invoke.reject("Could not read the music on this phone: ${e.message}")
            }
        }
    }

    /** The system's document picker. Resolves to the picked documents (none when it was closed). */
    @Command
    fun pickDocument(invoke: Invoke) {
        val args = invoke.parseArgs(PickArgs::class.java)
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE)
            .setType(if (args.mimeTypes.size == 1) args.mimeTypes[0] else "*/*")
            .putExtra(Intent.EXTRA_MIME_TYPES, args.mimeTypes)
            .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, args.multiple)
        if (args.persist) {
            intent.addFlags(Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION or Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        pendingPersist = args.persist
        startActivityForResult(invoke, intent, "documentsPicked")
    }

    private var pendingPersist = false

    @ActivityCallback
    private fun documentsPicked(invoke: Invoke, result: ActivityResult) {
        val data = result.data
        val uris = buildList {
            if (result.resultCode == Activity.RESULT_OK && data != null) {
                val clip = data.clipData
                if (clip != null) {
                    for (i in 0 until clip.itemCount) add(clip.getItemAt(i).uri)
                } else {
                    data.data?.let(::add)
                }
            }
        }
        val persist = pendingPersist
        io.execute {
            val documents = JSArray()
            for (uri in uris) {
                if (persist) {
                    runCatching {
                        activity.contentResolver.takePersistableUriPermission(
                            uri,
                            Intent.FLAG_GRANT_READ_URI_PERMISSION,
                        )
                    }
                }
                documents.put(JSObject().put("uri", uri.toString()).put("name", displayName(uri)))
            }
            invoke.resolve(JSObject().put("documents", documents))
        }
    }

    /** The system's "save as" picker. Resolves to the new document, or nothing when it was closed. */
    @Command
    fun createDocument(invoke: Invoke) {
        val args = invoke.parseArgs(CreateArgs::class.java)
        val intent = Intent(Intent.ACTION_CREATE_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE)
            .setType(args.mimeType)
            .putExtra(Intent.EXTRA_TITLE, args.fileName)
        startActivityForResult(invoke, intent, "documentCreated")
    }

    @ActivityCallback
    private fun documentCreated(invoke: Invoke, result: ActivityResult) {
        val uri = result.data?.data
        if (result.resultCode != Activity.RESULT_OK || uri == null) {
            invoke.resolve(JSObject())
            return
        }
        io.execute {
            invoke.resolve(JSObject().put("uri", uri.toString()).put("name", displayName(uri)))
        }
    }

    /** Gives back the lasting right to read a document (a song taken out of the library, a backdrop replaced). */
    @Command
    fun releaseDocument(invoke: Invoke) {
        val uri = Uri.parse(invoke.parseArgs(UriArgs::class.java).uri)
        runCatching {
            activity.contentResolver.releasePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        invoke.resolve()
    }

    private fun displayName(uri: Uri): String? = runCatching {
        activity.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
            if (c.moveToFirst()) c.getString(0) else null
        }
    }.getOrNull()
}
