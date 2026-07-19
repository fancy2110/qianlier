package com.fancy2110.tunnel

import app.tauri.plugin.JSObject
import java.net.Inet4Address
import java.net.Inet6Address
import java.net.NetworkInterface
import java.util.concurrent.atomic.AtomicLong

internal object TunnelState {
    @Volatile var state = "idle"
    @Volatile var permissionGranted = false
    @Volatile var lastProtocol: String? = null
    @Volatile var lastSource: String? = null
    @Volatile var lastDestination: String? = null
    @Volatile var error: String? = null
    val packets = AtomicLong(0)
    val bytes = AtomicLong(0)
    val ipv4Packets = AtomicLong(0)
    val ipv6Packets = AtomicLong(0)
    val tcpPackets = AtomicLong(0)
    val udpPackets = AtomicLong(0)

    fun resetCounters() {
        packets.set(0)
        bytes.set(0)
        ipv4Packets.set(0)
        ipv6Packets.set(0)
        tcpPackets.set(0)
        udpPackets.set(0)
        lastProtocol = null
        lastSource = null
        lastDestination = null
        error = null
    }

    fun toJson() = JSObject().apply {
        put("state", state)
        put("permissionGranted", permissionGranted)
        put("packets", packets.get())
        put("bytes", bytes.get())
        put("ipv4Packets", ipv4Packets.get())
        put("ipv6Packets", ipv6Packets.get())
        put("tcpPackets", tcpPackets.get())
        put("udpPackets", udpPackets.get())
        put("lastProtocol", lastProtocol)
        put("lastSource", lastSource)
        put("lastDestination", lastDestination)
        put("deviceIps", deviceIpAddresses())
        put("error", error)
    }

    private fun deviceIpAddresses(): List<String> =
        runCatching {
            val addresses = mutableListOf<String>()
            val interfaces = NetworkInterface.getNetworkInterfaces() ?: return emptyList()
            while (interfaces.hasMoreElements()) {
                val networkInterface = interfaces.nextElement()
                if (!networkInterface.isUp || networkInterface.isLoopback) continue
                val inetAddresses = networkInterface.inetAddresses
                while (inetAddresses.hasMoreElements()) {
                    val address = inetAddresses.nextElement()
                    if (address.isLoopbackAddress || address.isLinkLocalAddress) continue
                    when (address) {
                        is Inet4Address -> addresses.add(address.hostAddress)
                        is Inet6Address -> addresses.add(address.hostAddress.substringBefore('%'))
                    }
                }
            }
            addresses.distinct()
        }.getOrDefault(emptyList())
}
