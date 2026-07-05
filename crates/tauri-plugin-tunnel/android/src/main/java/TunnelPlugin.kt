package com.fancy2110.tunnel

import android.app.Activity
import android.content.Intent
import android.net.VpnService
import androidx.activity.result.ActivityResult
import androidx.core.content.ContextCompat
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.Plugin

@TauriPlugin
class TunnelPlugin(private val activity: Activity) : Plugin(activity) {
    @Command
    fun start(invoke: Invoke) {
        // Parse connection params from invoke payload
        val args = invoke.parseArgs(StartArgs::class.java)
        val permissionIntent = VpnService.prepare(activity)
        if (permissionIntent == null) {
            startService(invoke, args)
        } else {
            TunnelState.state = "authorizing"
            // Store args for callback
            invoke.keepAlive()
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
        // Re-parse args (simplified: use defaults for now)
        startService(invoke, StartArgs.defaults())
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

    private fun startService(invoke: Invoke, args: StartArgs) {
        TunnelState.permissionGranted = true
        TunnelState.state = "starting"
        ContextCompat.startForegroundService(
            activity,
            Intent(activity, QianlierVpnService::class.java).apply {
                action = QianlierVpnService.ACTION_START
                putExtra(QianlierVpnService.EXTRA_DESKTOP_HOST, args.desktopHost)
                putExtra(QianlierVpnService.EXTRA_DESKTOP_PORT, args.desktopPort)
                putExtra(QianlierVpnService.EXTRA_DEVICE_ID, args.deviceId ?: "android-dev")
            },
        )
        invoke.resolve(TunnelState.toJson())
    }
}

data class StartArgs(
    val desktopHost: String = "10.0.2.2",  // Android emulator → host
    val desktopPort: Int = 9843,
    val deviceId: String? = null,
) {
    companion object {
        fun defaults() = StartArgs()
    }
}
