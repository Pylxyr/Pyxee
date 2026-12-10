package dev.pyxee.app

import android.media.AudioDeviceInfo

/**
 * Earphones coming out pause the music (`ACTION_AUDIO_BECOMING_NOISY`), so it never goes on out of the phone's speaker;
 * earphones going back in (the same ones or others, wired, USB or Bluetooth) play it on. The system itself moves the
 * sound to earphones that connect. Pure, so it is unit tested on the JVM (`HeadphonesPolicyTest`).
 *
 * Playing on only follows a pause of ours: once the listener presses play, pause or stop, or the music plays again any
 * other way, earphones connecting later start nothing.
 */
class HeadphonesPolicy {
    private var resumeOnReturn = false

    /** The earphones came out. True: pause (only while playing; a paused player stays as it is). */
    fun cameOut(playing: Boolean): Boolean {
        if (playing) resumeOnReturn = true
        return playing
    }

    /** The listener acted, or the player plays again: a pending play-on no longer applies. */
    fun settled() {
        resumeOnReturn = false
    }

    /** Outputs connected, by their `AudioDeviceInfo` types. True: play on, once. */
    fun connected(types: Collection<Int>): Boolean {
        if (!resumeOnReturn || types.none { it in WORN }) return false
        resumeOnReturn = false
        return true
    }

    companion object {
        /** Outputs worn by the listener. */
        val WORN = setOf(
            AudioDeviceInfo.TYPE_WIRED_HEADPHONES,
            AudioDeviceInfo.TYPE_WIRED_HEADSET,
            AudioDeviceInfo.TYPE_BLUETOOTH_A2DP,
            AudioDeviceInfo.TYPE_USB_HEADSET,
            // API 28 and 31: plain numbers, so the set is the same on every Android version.
            23, // TYPE_HEARING_AID
            26, // TYPE_BLE_HEADSET
        )
    }
}
