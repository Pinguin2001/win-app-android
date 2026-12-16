package dev.burrow.runtime

import android.content.Context
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import java.io.File

/**
 * Keeps the guest's `/etc/resolv.conf` on the DNS servers of Android's active network (SPEC
 * §6.3 DNS): written at session start and again on every link change, until [stop].
 */
class DnsWriter(context: Context, private val target: File, private val logs: LogBuffer) {
    private val cm = context.getSystemService(ConnectivityManager::class.java)
    private var last: String? = null

    private val callback = object : ConnectivityManager.NetworkCallback() {
        override fun onLinkPropertiesChanged(network: Network, lp: LinkProperties) = write(lp)
    }

    fun start() {
        write(cm.getLinkProperties(cm.activeNetwork))
        runCatching { cm.registerDefaultNetworkCallback(callback) }
            .onFailure { logs.append(LogSource.RUNTIME, "DNS: cannot follow network changes: $it") }
    }

    fun stop() {
        runCatching { cm.unregisterNetworkCallback(callback) }
    }

    @Synchronized
    private fun write(lp: LinkProperties?) {
        val servers = lp?.dnsServers.orEmpty().mapNotNull { it.hostAddress }
        if (servers.isEmpty()) return // offline: keep the last good servers
        val text = DesktopSession.resolvConf(servers, lp?.domains)
        if (text == last) return
        runCatching {
            // Replace a symlink (e.g. to systemd-resolved's stub) with a plain file.
            target.delete()
            target.writeText(text)
            last = text
            logs.append(LogSource.RUNTIME, "DNS: ${servers.joinToString()}")
        }.onFailure { logs.append(LogSource.RUNTIME, "DNS: cannot write ${target.path}: $it") }
    }
}
