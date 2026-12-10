package dev.pyxee.app

import android.media.AudioDeviceInfo
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class HeadphonesPolicyTest {
    private val earbuds = listOf(AudioDeviceInfo.TYPE_BLUETOOTH_A2DP)
    private val wired = listOf(AudioDeviceInfo.TYPE_WIRED_HEADPHONES)

    @Test
    fun earphonesComingOutPauseAndGoingBackInPlayOnOnce() {
        val p = HeadphonesPolicy()
        assertTrue(p.cameOut(playing = true))
        assertTrue(p.connected(earbuds))
        assertFalse(p.connected(earbuds))
    }

    @Test
    fun otherEarphonesPlayOnToo() {
        val p = HeadphonesPolicy()
        p.cameOut(playing = true)
        assertTrue(p.connected(wired))
    }

    @Test
    fun aSpeakerOrACarConnectingStartsNothing() {
        val p = HeadphonesPolicy()
        p.cameOut(playing = true)
        assertFalse(p.connected(listOf(AudioDeviceInfo.TYPE_BUILTIN_SPEAKER, AudioDeviceInfo.TYPE_HDMI)))
        assertTrue(p.connected(earbuds))
    }

    @Test
    fun earphonesComingOutWhilePausedStartNothingLater() {
        val p = HeadphonesPolicy()
        assertFalse(p.cameOut(playing = false))
        assertFalse(p.connected(earbuds))
    }

    @Test
    fun theListenerActingCancelsThePlayOn() {
        val p = HeadphonesPolicy()
        p.cameOut(playing = true)
        p.settled()
        assertFalse(p.connected(earbuds))
    }
}
