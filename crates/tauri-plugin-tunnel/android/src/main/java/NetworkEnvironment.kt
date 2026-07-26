package com.fancy2110.tunnel

import app.tauri.plugin.JSObject
import java.net.Inet4Address
import java.net.Inet6Address
import java.net.InetAddress
import java.net.NetworkInterface

internal object NetworkEnvironment {
    fun toJson(): JSObject {
        val networks = deviceNetworks()
        android.util.Log.d("TunnelPlugin", "networkStatus: found ${networks.size} networks")
        return JSObject().apply {
            put("deviceIps", networks.map { it.address })
            put("deviceNetworks", networks.map { it.toMap() })
        }
    }

    fun deviceNetworks(): List<DeviceNetworkInfo> =
        runCatching {
            val ifaces = NetworkInterface.getNetworkInterfaces()
            if (ifaces == null) {
                android.util.Log.w("TunnelPlugin", "networkStatus: getNetworkInterfaces() returned null")
                return@runCatching emptyList()
            }
            val networks = mutableListOf<DeviceNetworkInfo>()
            var totalIfaces = 0
            var skippedDown = 0
            var skippedLoopback = 0
            var skippedAddr = 0
            while (ifaces.hasMoreElements()) {
                totalIfaces++
                val networkInterface = ifaces.nextElement()
                if (!networkInterface.isUp) { skippedDown++; continue }
                if (networkInterface.isLoopback) { skippedLoopback++; continue }
                for (interfaceAddress in networkInterface.interfaceAddresses) {
                    val address = interfaceAddress.address
                    if (address == null || address.isLoopbackAddress || address.isLinkLocalAddress) {
                        skippedAddr++
                        continue
                    }
                    val addressText = when (address) {
                        is Inet4Address -> address.hostAddress ?: continue
                        is Inet6Address -> address.hostAddress?.substringBefore('%') ?: continue
                        else -> continue
                    }
                    val prefixLength = interfaceAddress.networkPrefixLength.toInt()
                    networks.add(
                        DeviceNetworkInfo(
                            interfaceName = networkInterface.name,
                            displayName = networkInterface.displayName,
                            address = addressText,
                            prefixLength = prefixLength,
                            subnet = cidr(address.address, prefixLength),
                        ),
                    )
                }
            }
            android.util.Log.i(
                "TunnelPlugin",
                "networkStatus: scanned $totalIfaces interfaces (down=$skippedDown loopback=$skippedLoopback addrSkipped=$skippedAddr) → ${networks.size} addresses"
            )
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

internal data class DeviceNetworkInfo(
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
