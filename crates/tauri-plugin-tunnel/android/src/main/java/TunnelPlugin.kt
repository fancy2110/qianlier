package com.fancy2110.tunnel

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.VpnService
import android.os.Build
import androidx.activity.result.ActivityResult
import androidx.core.content.ContextCompat
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

@TauriPlugin
class TunnelPlugin(private val activity: Activity) : Plugin(activity) {
    private var pendingStartArgs: StartArgs? = null
    private val connectivityManager by lazy {
        activity.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
    }
    private val networkCallback = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) {
            emitNetworkStatusChanged()
        }

        override fun onLost(network: Network) {
            emitNetworkStatusChanged()
        }

        override fun onCapabilitiesChanged(
            network: Network,
            networkCapabilities: NetworkCapabilities,
        ) {
            emitNetworkStatusChanged()
        }
    }

    init {
        runCatching {
            connectivityManager.registerNetworkCallback(
                NetworkRequest.Builder().build(),
                networkCallback,
            )
        }.onFailure {
            android.util.Log.w("TunnelPlugin", "Unable to watch network changes", it)
        }
    }

    @Command
    fun start(invoke: Invoke) {
        val args = runCatching {
            invoke.parseArgs(StartArgs::class.java)
        }.getOrNull() ?: StartArgs.defaults()
        val permissionIntent = VpnService.prepare(activity)
        if (permissionIntent == null) {
            startService(invoke, args)
        } else {
            TunnelState.state = "authorizing"
            pendingStartArgs = args
            startActivityForResult(invoke, permissionIntent, "vpnPermissionResult")
        }
    }

    @ActivityCallback
    fun vpnPermissionResult(invoke: Invoke, result: ActivityResult) {
        if (result.resultCode != Activity.RESULT_OK) {
            TunnelState.state = "idle"
            TunnelState.permissionGranted = false
            invoke.reject("VPN permission was not granted")
            return
        }
        val args = pendingStartArgs ?: StartArgs.defaults()
        pendingStartArgs = null
        startService(invoke, args)
    }

    @Command
    fun stop(invoke: Invoke) {
        activity.startService(Intent(activity, QianlierVpnService::class.java).apply {
            action = QianlierVpnService.ACTION_STOP
        })
        invoke.resolve(TunnelState.toJson())
    }

    @Command
    fun status(invoke: Invoke) {
        TunnelState.permissionGranted = VpnService.prepare(activity) == null
        invoke.resolve(TunnelState.toJson())
    }

    @Command
    fun network_status(invoke: Invoke) {
        android.util.Log.d("TunnelPlugin", "command: networkStatus invoked")
        invoke.resolve(NetworkEnvironment.toJson())
    }

    // ── Pairing ──

    /// Pair this device with a desktop gateway.
    @Command
    fun pair(invoke: Invoke) {
        val args = runCatching {
            invoke.parseArgs(PairArgs::class.java)
        }.getOrNull() ?: PairArgs.defaults()
        // P0: auto-accept; P1: Noise IK handshake
        TunnelState.state = "paired"
        val result = JSObject().apply {
            put("success", true)
            put("deviceId", args.deviceId ?: "android-dev")
            put("sessionId", java.util.UUID.randomUUID().toString())
            put("message", "Device paired with ${args.gatewayHost}:${args.gatewayPort}")
        }
        invoke.resolve(result)
    }

    /// Connect to a desktop gateway and start the tunnel.
    @Command
    fun connect(invoke: Invoke) {
        val args = runCatching {
            invoke.parseArgs(ConnectArgs::class.java)
        }.getOrNull() ?: ConnectArgs.defaults()
        val startArgs = StartArgs(
            desktopHost = args.desktopHost,
            desktopPort = args.desktopPort,
            deviceId = args.deviceId,
        )
        val permissionIntent = VpnService.prepare(activity)
        if (permissionIntent == null) {
            startService(invoke, startArgs)
        } else {
            TunnelState.state = "authorizing"
            pendingStartArgs = startArgs
            startActivityForResult(invoke, permissionIntent, "connectPermissionResult")
        }
    }

    @ActivityCallback
    fun connectPermissionResult(invoke: Invoke, result: ActivityResult) {
        if (result.resultCode != Activity.RESULT_OK) {
            TunnelState.state = "idle"
            TunnelState.permissionGranted = false
            invoke.reject("VPN permission was not granted")
            return
        }
        val args = pendingStartArgs ?: StartArgs.defaults()
        pendingStartArgs = null
        startService(invoke, args)
    }

    /// Disconnect the tunnel.
    @Command
    fun disconnect(invoke: Invoke) {
        activity.startService(Intent(activity, QianlierVpnService::class.java).apply {
            action = QianlierVpnService.ACTION_STOP
        })
        TunnelState.state = "disconnected"
        invoke.resolve(TunnelState.toJson())
    }

    /// List paired devices.
    @Command
    fun listDevices(invoke: Invoke) {
        // P0: return the current device only
        val device = mapOf(
            "deviceId" to "android-dev",
            "deviceName" to "Android Device",
            "connected" to (TunnelState.state == "capturing" || TunnelState.state == "connected"),
            "sessionId" to null,
            "bytesRecv" to TunnelState.bytes.get(),
            "bytesSent" to 0,
            "activeStreams" to 0,
            "connectedAt" to null,
        )
        invoke.resolveObject(listOf(device))
    }

    /// List active tunnel sessions.
    @Command
    fun listSessions(invoke: Invoke) {
        val sessions = mutableListOf<Map<String, Any?>>()
        if (TunnelState.state == "connected" || TunnelState.state == "capturing") {
            sessions.add(mapOf(
                "sessionId" to "debug-session",
                "deviceId" to "android-dev",
                "state" to TunnelState.state,
                "bytesRecv" to TunnelState.bytes.get(),
                "bytesSent" to 0,
                "activeStreams" to 0,
                "elapsedSecs" to 0,
            ))
        }
        invoke.resolveObject(sessions)
    }

    private fun startService(invoke: Invoke, args: StartArgs) {
        val desktopHost = args.resolvedDesktopHost()
        TunnelState.permissionGranted = true
        TunnelState.state = "starting"
        try {
            ContextCompat.startForegroundService(
                activity,
                Intent(activity, QianlierVpnService::class.java).apply {
                    action = QianlierVpnService.ACTION_START
                    putExtra(QianlierVpnService.EXTRA_DESKTOP_HOST, desktopHost)
                    putExtra(QianlierVpnService.EXTRA_DESKTOP_PORT, args.desktopPort)
                    putExtra(QianlierVpnService.EXTRA_DEVICE_ID, args.deviceId ?: "android-dev")
                },
            )
            invoke.resolve(TunnelState.toJson())
        } catch (error: Exception) {
            TunnelState.state = "failed"
            TunnelState.error = error.message ?: error.javaClass.simpleName
            android.util.Log.e("TunnelPlugin", "Unable to start VPN service", error)
            invoke.reject("Unable to start VPN service: ${TunnelState.error}")
        }
    }

    private fun emitNetworkStatusChanged() {
        android.util.Log.d("TunnelPlugin", "event: network-status-changed triggered")
        trigger("network-status-changed", NetworkEnvironment.toJson())
    }

    @Suppress("OVERRIDE_DEPRECATION")
    override fun onDestroy() {
        runCatching {
            connectivityManager.unregisterNetworkCallback(networkCallback)
        }
    }
}

data class StartArgs(
    val desktopHost: String = "",
    val desktopPort: Int = 9843,
    val deviceId: String? = null,
) {
    fun resolvedDesktopHost(): String {
        val trimmed = desktopHost.trim()
        return if (trimmed.isNotEmpty() && !trimmed.equals("auto", ignoreCase = true)) {
            trimmed
        } else {
            AndroidGatewayDefaults.desktopHost()
        }
    }

    companion object {
        fun defaults() = StartArgs()
    }
}

data class PairArgs(
    val gatewayHost: String = "127.0.0.1",
    val gatewayPort: Int = 9843,
    val devicePublicKey: String? = null,
    val deviceId: String? = null,
) {
    companion object {
        fun defaults() = PairArgs()
    }
}

data class ConnectArgs(
    val desktopHost: String = "",
    val desktopPort: Int = 9843,
    val deviceId: String = "android-dev",
    val desktopPublicKey: String? = null,
) {
    companion object {
        fun defaults() = ConnectArgs()
    }
}

private object AndroidGatewayDefaults {
    fun desktopHost(): String =
        if (isLikelyEmulator()) "10.0.2.2" else "127.0.0.1"

    private fun isLikelyEmulator(): Boolean {
        val fingerprint = Build.FINGERPRINT.lowercase()
        val model = Build.MODEL.lowercase()
        val manufacturer = Build.MANUFACTURER.lowercase()
        val brand = Build.BRAND.lowercase()
        val device = Build.DEVICE.lowercase()
        val product = Build.PRODUCT.lowercase()
        val hardware = Build.HARDWARE.lowercase()
        return fingerprint.startsWith("generic") ||
            fingerprint.contains("emulator") ||
            model.contains("google_sdk") ||
            model.contains("emulator") ||
            model.contains("android sdk built for") ||
            manufacturer.contains("genymotion") ||
            hardware.contains("goldfish") ||
            hardware.contains("ranchu") ||
            product.contains("sdk") ||
            product.contains("emulator") ||
            brand.startsWith("generic") && device.startsWith("generic")
    }
}
