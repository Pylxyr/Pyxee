package dev.pyxee.app

import app.tauri.annotation.InvokeArg

/**
 * What the Rust side tells the session (`pyxee_shell::media_session::SessionUpdate`; its test pins the JSON shape).
 * `song` is only sent when the song, its picture or its neighbours changed.
 */
@InvokeArg
class SessionArgs {
    var active: Boolean = false
    var state: String = "idle"
    var positionMs: Long = 0
    var song: SongArgs? = null
}

@InvokeArg
class SongArgs {
    var title: String = ""
    var artist: String = ""
    var durationMs: Long? = null
    var artworkUrl: String? = null
    var artworkData: String? = null
    var hasPrevious: Boolean = false
    var hasNext: Boolean = false
}
