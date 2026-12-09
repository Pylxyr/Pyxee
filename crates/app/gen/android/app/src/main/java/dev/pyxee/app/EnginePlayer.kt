package dev.pyxee.app

import android.net.Uri
import android.os.Looper
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import androidx.media3.common.SimpleBasePlayer
import androidx.media3.common.util.UnstableApi
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture

/**
 * The media session's view of the player. Pyxee's engine (Rust) plays the music; this class only mirrors what it
 * reports ([update]) and turns what the system asks of the session (the notification, the lock screen, Bluetooth and
 * headset buttons, Android Auto) into commands for the engine ([onCommand]).
 *
 * The playlist it shows is the song with what comes before and after it (three entries at most), so the system offers
 * "previous" and "next"; which song that leads to is the engine's business (its queue, shuffle, radio).
 */
@UnstableApi
class EnginePlayer(looper: Looper, private val onCommand: (Command) -> Unit) : SimpleBasePlayer(looper) {
    /** What the system asked for. */
    sealed interface Command {
        data object Play : Command
        data object Pause : Command
        data object Next : Command
        data object Previous : Command
        data class Seek(val positionMs: Long) : Command
        data object Stop : Command
    }

    /** The engine's state, as the Rust side sent it. */
    data class Mirror(
        val state: String,
        val positionMs: Long,
        val entry: Long,
        val title: String,
        val artist: String,
        val durationMs: Long?,
        val artworkUri: Uri?,
        val artworkData: ByteArray?,
        val hasPrevious: Boolean,
        val hasNext: Boolean,
    )

    private var mirror: Mirror? = null

    /** Shows the engine's new state. Must be called on the player's looper. */
    fun update(next: Mirror?) {
        mirror = next
        invalidateState()
    }

    /** Whether the engine is playing or about to (buffering): what audio focus is held for. */
    val engineActive: Boolean get() = mirror?.state == "playing" || mirror?.state == "buffering"

    override fun getState(): State {
        val m = mirror ?: return State.Builder()
            .setAvailableCommands(Player.Commands.EMPTY)
            .setPlaybackState(Player.STATE_IDLE)
            .build()
        val current = MediaItemData.Builder("song-${m.entry}")
            .setMediaItem(MediaItem.Builder().setMediaId("song-${m.entry}").build())
            .setMediaMetadata(metadata(m))
            .setDurationUs(m.durationMs?.let { it * 1000 } ?: C.TIME_UNSET)
            .setIsSeekable(m.durationMs != null)
            .build()
        val playlist = buildList {
            if (m.hasPrevious) add(MediaItemData.Builder("previous").build())
            add(current)
            if (m.hasNext) add(MediaItemData.Builder("next").build())
        }
        val commands = Player.Commands.Builder()
            .addAll(
                Player.COMMAND_PLAY_PAUSE,
                Player.COMMAND_STOP,
                Player.COMMAND_GET_CURRENT_MEDIA_ITEM,
                Player.COMMAND_GET_METADATA,
                Player.COMMAND_GET_TIMELINE,
            )
            .addIf(Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM, m.durationMs != null)
            .addIf(Player.COMMAND_SEEK_TO_PREVIOUS, m.hasPrevious)
            .addIf(Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM, m.hasPrevious)
            .addIf(Player.COMMAND_SEEK_TO_NEXT, m.hasNext)
            .addIf(Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM, m.hasNext)
            .build()
        val playing = m.state == "playing" || m.state == "buffering"
        val playbackState = when (m.state) {
            "buffering" -> Player.STATE_BUFFERING
            "playing", "paused" -> Player.STATE_READY
            // A song that failed keeps its place: the engine tries it again by itself or on "play".
            else -> Player.STATE_READY
        }
        return State.Builder()
            .setAvailableCommands(commands)
            .setPlaylist(playlist)
            .setCurrentMediaItemIndex(if (m.hasPrevious) 1 else 0)
            .setPlaybackState(playbackState)
            .setPlayWhenReady(playing, Player.PLAY_WHEN_READY_CHANGE_REASON_REMOTE)
            .setIsLoading(m.state == "buffering")
            // The session moves the position on by itself while playing; the engine corrects it when it jumps.
            .setContentPositionMs(
                if (m.state == "playing") {
                    PositionSupplier.getExtrapolating(m.positionMs, 1f)
                } else {
                    PositionSupplier.getConstant(m.positionMs)
                },
            )
            .build()
    }

    private fun metadata(m: Mirror): MediaMetadata = MediaMetadata.Builder()
        .setTitle(m.title)
        .setArtist(m.artist)
        .setDisplayTitle(m.title)
        .setIsPlayable(true)
        .setIsBrowsable(false)
        .setMediaType(MediaMetadata.MEDIA_TYPE_MUSIC)
        .apply {
            when {
                m.artworkData != null -> setArtworkData(m.artworkData, MediaMetadata.PICTURE_TYPE_FRONT_COVER)
                m.artworkUri != null -> setArtworkUri(m.artworkUri)
            }
        }
        .build()

    override fun handleSetPlayWhenReady(playWhenReady: Boolean): ListenableFuture<*> {
        onCommand(if (playWhenReady) Command.Play else Command.Pause)
        return Futures.immediateVoidFuture()
    }

    override fun handlePrepare(): ListenableFuture<*> = Futures.immediateVoidFuture()

    override fun handleStop(): ListenableFuture<*> {
        onCommand(Command.Stop)
        return Futures.immediateVoidFuture()
    }

    override fun handleSeek(mediaItemIndex: Int, positionMs: Long, seekCommand: Int): ListenableFuture<*> {
        val current = if (mirror?.hasPrevious == true) 1 else 0
        val command = when (seekCommand) {
            Player.COMMAND_SEEK_TO_PREVIOUS, Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM -> Command.Previous
            Player.COMMAND_SEEK_TO_NEXT, Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM -> Command.Next
            Player.COMMAND_SEEK_TO_MEDIA_ITEM -> when {
                mediaItemIndex < current -> Command.Previous
                mediaItemIndex > current -> Command.Next
                else -> Command.Seek(positionMs.coerceAtLeast(0))
            }
            else -> if (positionMs == C.TIME_UNSET) null else Command.Seek(positionMs.coerceAtLeast(0))
        }
        command?.let(onCommand)
        return Futures.immediateVoidFuture()
    }
}
