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
        val permissionIntent = VpnService.prepare(activity)
        if (permissionIntent == null) {
            startService(invoke)
        } else {
            TunnelState.state = "authorizing"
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
        startService(invoke)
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

    private fun startService(invoke: Invoke) {
        TunnelState.permissionGranted = true
        TunnelState.state = "starting"
        ContextCompat.startForegroundService(
            activity,
            Intent(activity, QianlierVpnService::class.java).apply {
                action = QianlierVpnService.ACTION_START
            },
        )
        invoke.resolve(TunnelState.toJson())
    }
}
