package com.fancy2110.tunnel

import app.tauri.plugin.JSObject
import java.net.Inet4Address
import java.net.Inet6Address
import java.net.InetAddress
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
        val networks = deviceNetworks()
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
        put("deviceIps", networks.map { it.address })
        put("deviceNetworks", networks.map { it.toMap() })
        put("error", error)
    }

    private fun deviceNetworks(): List<DeviceNetworkInfo> =
        runCatching {
            val networks = mutableListOf<DeviceNetworkInfo>()
            val interfaces = NetworkInterface.getNetworkInterfaces() ?: return emptyList()
            while (interfaces.hasMoreElements()) {
                val networkInterface = interfaces.nextElement()
                if (!networkInterface.isUp || networkInterface.isLoopback) continue
                for (interfaceAddress in networkInterface.interfaceAddresses) {
                    val address = interfaceAddress.address ?: continue
                    if (address.isLoopbackAddress || address.isLinkLocalAddress) continue
                    val addressText = when (address) {
                        is Inet4Address -> address.hostAddress ?: continue
                        is Inet6Address -> address.hostAddress?.substringBefore('%') ?: continue
                        else -> continue
                    }
                    val prefixLength = interfaceAddress.networkPrefixLength.toInt()
                    val subnet = cidr(address.address, prefixLength)
                    networks.add(
                        DeviceNetworkInfo(
                            interfaceName = networkInterface.name,
                            displayName = networkInterface.displayName,
                            address = addressText,
                            prefixLength = prefixLength,
                            subnet = subnet,
                        ),
                    )
                }
            }
            networks.distinctBy { "${it.interfaceName}:${it.address}/${it.prefixLength}" }
        }.getOrDefault(emptyList())

    private fun cidr(address: ByteArray, prefixLength: Int): String? {
        if (prefixLength <= 0 || prefixLength > address.size * 8) return null
        val network = address.copyOf()
        val fullBytes = prefixLength / 8
        val remainingBits = prefixLength % 8
        if (remainingBits > 0 && fullBytes < network.size) {
            val mask = 0xff shl (8 - remainingBits)
            network[fullBytes] = (network[fullBytes].toInt() and mask).toByte()
            for (index in fullBytes + 1 until network.size) network[index] = 0
        } else {
            for (index in fullBytes until network.size) network[index] = 0
        }
        val networkAddress = InetAddress.getByAddress(network).hostAddress ?: return null
        return "${networkAddress.substringBefore('%')}/$prefixLength"
    }
}

private data class DeviceNetworkInfo(
    val interfaceName: String,
    val displayName: String,
    val address: String,
    val prefixLength: Int,
    val subnet: String?,
) {
    fun toMap(): Map<String, Any?> = mapOf(
        "interfaceName" to interfaceName,
        "displayName" to displayName,
        "address" to address,
        "prefixLength" to prefixLength,
        "subnet" to subnet,
    )
}
