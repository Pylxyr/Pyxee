package dev.pyxee.engine

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Build
import android.util.Log
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/**
 * Tells the engine whether the connection is metered (mobile data, a hotspot), as the system reports it, so what the
 * engine does ahead of the listener (the next song, measuring songs, the lists kept offline) waits there unless they
 * allowed it. The system calls back on its own thread when the default network or its capabilities change; nothing
 * polls. Started once per process, with the engine ([Engine.get]).
 */
internal class NetworkWatch(private val engine: Engine, private val scope: CoroutineScope) :
  ConnectivityManager.NetworkCallback() {
  /** What the engine was last told, so an unchanged report sends nothing. */
  private val told = AtomicReference<Boolean?>(null)

  override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) {
    report(isMetered(caps))
  }

  private fun report(metered: Boolean) {
    if (told.getAndSet(metered) == metered) return
    scope.launch {
      runCatching { engine.setMetered(metered) }.onFailure { Log.w("pyxee", "metered: ${it.message}") }
    }
  }

  companion object {
    fun start(context: Context, engine: Engine, scope: CoroutineScope) {
      val cm = context.getSystemService(ConnectivityManager::class.java) ?: return
      runCatching { cm.registerDefaultNetworkCallback(NetworkWatch(engine, scope)) }
        .onFailure { Log.w("pyxee", "cannot follow the network: ${it.message}") }
    }

    /** Metered unless the system says it is not, for good or for now (an unmetered 5G plan, Android 11+). */
    fun isMetered(caps: NetworkCapabilities): Boolean =
      metered(
        notMetered = caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED),
        temporarilyNotMetered =
          Build.VERSION.SDK_INT >= Build.VERSION_CODES.R &&
            caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_TEMPORARILY_NOT_METERED),
      )

    fun metered(notMetered: Boolean, temporarilyNotMetered: Boolean): Boolean = !(notMetered || temporarilyNotMetered)
  }
}
