package dev.pyxee.engine

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Build
import android.util.Log
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** A single writer preserves callback order, including a short metered interval between two Wi-Fi networks. */
internal class MeteredReports(
  scope: CoroutineScope,
  deliver: suspend (Boolean) -> Unit,
  onFailure: (Exception) -> Unit = { Log.w("pyxee", "metered: ${it.message}") },
) {
  private val reports = Channel<Boolean>(Channel.UNLIMITED)

  init {
    scope.launch {
      var delivered: Boolean? = null
      var next = reports.receive()
      while (true) {
        if (next != delivered) {
          try {
            deliver(next)
            delivered = next
          } catch (e: CancellationException) {
            throw e
          } catch (e: Exception) {
            // The bridge may have applied the update before failing. Retry unless a newer report supersedes it.
            delivered = null
            onFailure(e)
            next = withTimeoutOrNull(1_000L) { reports.receive() } ?: next
            continue
          }
        }
        next = reports.receive()
      }
    }
  }

  fun report(metered: Boolean) {
    reports.trySend(metered)
  }
}

/**
 * Tells the engine whether the connection is metered (mobile data, a hotspot), as the system reports it, so what the
 * engine does ahead of the listener (the next song, measuring songs, the lists kept offline) waits there unless they
 * allowed it. The system calls back on its own thread when the default network or its capabilities change; nothing
 * polls. Started once per process, with the engine ([Engine.get]).
 */
internal class NetworkWatch(engine: Engine, scope: CoroutineScope) : ConnectivityManager.NetworkCallback() {
  private val reports = MeteredReports(scope, engine::setMetered)

  override fun onAvailable(network: Network) {
    // Do not carry an unmetered allowance across a handover while waiting for capabilities.
    reports.report(true)
  }

  override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) {
    reports.report(isMetered(caps))
  }

  override fun onLost(network: Network) {
    reports.report(true)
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
