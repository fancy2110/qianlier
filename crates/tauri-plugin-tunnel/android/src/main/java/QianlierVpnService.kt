package com.fancy2110.tunnel

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.net.VpnService
import android.os.Build
import android.os.ParcelFileDescriptor
import androidx.core.app.NotificationCompat
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.concurrent.thread

class QianlierVpnService : VpnService() {
    private var tunnel: ParcelFileDescriptor? = null
    private var tunReader: TunReader? = null
    private var tunnelSession: TunnelSession? = null
    private val running = AtomicBoolean(false)
    private val starting = AtomicBoolean(false)
    private val requested = AtomicBoolean(false)

    // P0: netStack is created when tunnel session connects
    private var netStack: NetStack? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_STOP -> stopTunnel()
            else -> startTunnel(intent)
        }
        return Service.START_NOT_STICKY
    }

    override fun onRevoke() {
        stopTunnel()
        super.onRevoke()
    }

    override fun onDestroy() {
        stopTunnel()
        super.onDestroy()
    }

    private fun startTunnel(intent: Intent?) {
        if (running.get() || !starting.compareAndSet(false, true)) return
        requested.set(true)
        createNotificationChannel()
        startForeground(NOTIFICATION_ID, buildNotification())
        TunnelState.resetCounters()
        TunnelState.state = "starting"

        // Read desktop connection params from intent extras (set by TunnelPlugin)
        val desktopHost = intent?.getStringExtra(EXTRA_DESKTOP_HOST) ?: "127.0.0.1"
        val desktopPort = intent?.getIntExtra(EXTRA_DESKTOP_PORT, 9843) ?: 9843
        val deviceId = intent?.getStringExtra(EXTRA_DEVICE_ID) ?: "android-dev"

        thread(name = "qianlier-vpn-start", isDaemon = true) {
            establishTunnel(desktopHost, desktopPort, deviceId)
        }
    }

    private fun establishTunnel(desktopHost: String, desktopPort: Int, deviceId: String) {
        // Bounded startup: fail after 30 seconds if we can't connect + bring up TUN.
        val startupEnd = System.currentTimeMillis() + STARTUP_TIMEOUT_MS
        try {
            android.util.Log.i(TAG, "startup: connecting to $desktopHost:$desktopPort (device=$deviceId)")

            val isDebuggable = applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0
            val (selectedHost, session) = connectDesktopSession(
                desktopHost,
                desktopPort,
                deviceId,
                isDebuggable,
            )
            android.util.Log.i(TAG, "startup: control channel connected via $selectedHost:$desktopPort")
            if (!requested.get()) {
                session.disconnect()
                return
            }
            if (System.currentTimeMillis() > startupEnd) {
                android.util.Log.w(TAG, "startup: timed out during control channel setup")
                TunnelState.state = "failed"
                TunnelState.error = "startup timeout during control channel setup"
                session.disconnect()
                return
            }
            tunnelSession = session

            tunnel = Builder()
                .setSession("Qianlier")
                .setMtu(1500)
                .addAddress("10.77.0.2", 32)
                .addAddress("fd77::2", 128)
                .addRoute("0.0.0.0", 0)
                .addRoute("::", 0)
                .addDnsServer("10.77.0.1")
                .establish()
                ?: error("Android did not establish the VPN interface")

            if (System.currentTimeMillis() > startupEnd) {
                android.util.Log.w(TAG, "startup: timed out after TUN establishment")
                TunnelState.state = "failed"
                TunnelState.error = "startup timeout after TUN establishment"
                session.disconnect()
                tunnel?.close()
                return
            }

            running.set(true)
            TunnelState.state = "capturing"
            TunnelState.permissionGranted = true
            android.util.Log.i(TAG, "startup: VPN interface established (MTU=1500)")
            TunnelState.error = null

            val dnsProxy = DnsProxy(session)
            val stack = NetStack(session, dnsProxy)
            netStack = stack

            val descriptor = tunnel ?: error("VPN interface was closed during startup")
            tunReader = TunReader(descriptor, stack).also { it.start() }
            android.util.Log.i(TAG, "startup: TUN reader started, forwarding packets")
        } catch (error: Exception) {
            android.util.Log.e(TAG, "startup: failed — ${error.message}", error)
            requested.set(false)
            TunnelState.state = "failed"
            TunnelState.error = error.message ?: error.javaClass.simpleName
            // Clean up partial state
            try { tunnel?.close() } catch (_: Exception) {}
            try { tunnelSession?.disconnect() } catch (_: Exception) {}
            tunnel = null
            tunnelSession = null
            stopForeground(STOP_FOREGROUND_REMOVE)
        } finally {
            starting.set(false)
        }
    }

    private fun connectDesktopSession(
        desktopHost: String,
        desktopPort: Int,
        deviceId: String,
        isDebuggable: Boolean,
    ): Pair<String, TunnelSession> {
        val candidates = desktopHostCandidates(desktopHost)
        val failures = mutableListOf<String>()

        for (host in candidates) {
            android.util.Log.i(TAG, "startup: trying desktop gateway $host:$desktopPort")
            val session = TunnelSession(
                host,
                desktopPort,
                deviceId,
                isDebuggable,
                protectSocket = { socket -> protect(socket) },
            )
            val result = session.connect()
            if (result.isSuccess) {
                return host to session
            }

            val message = result.exceptionOrNull()?.message ?: "unknown error"
            failures.add("$host:$desktopPort -> $message")
            android.util.Log.w(TAG, "startup: desktop gateway $host:$desktopPort failed: $message")
            session.disconnect()
        }

        error(
            "Failed to connect to desktop gateway. Tried ${candidates.joinToString()}. " +
                "Start the Qianlier tunnel gateway or run the Android tunnel validator; " +
                "details: ${failures.joinToString("; ")}",
        )
    }

    private fun desktopHostCandidates(desktopHost: String): List<String> =
        if (desktopHost == "10.0.2.2") {
            listOf("10.0.2.2", "127.0.0.1")
        } else {
            listOf(desktopHost)
        }

    private fun stopTunnel() {
        requested.set(false)
        running.set(false)
        // Wait for the startup thread to finish before cleaning up shared state,
        // avoiding races where establishTunnel() holds stale references.
        while (starting.get()) {
            Thread.sleep(50)
        }
        tunReader?.stop()
        tunReader = null
        try { tunnelSession?.disconnect() } catch (_: Exception) {}
        tunnelSession = null
        try { tunnel?.close() } catch (_: Exception) {}
        tunnel = null
        netStack = null
        TunnelState.state = "idle"
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    private fun createNotificationChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val manager = getSystemService(NotificationManager::class.java)
            manager.createNotificationChannel(
                NotificationChannel(CHANNEL_ID, "Traffic capture", NotificationManager.IMPORTANCE_LOW),
            )
        }
    }

    private fun buildNotification() = NotificationCompat.Builder(this, CHANNEL_ID)
        .setSmallIcon(android.R.drawable.stat_sys_download_done)
        .setContentTitle("Qianlier traffic capture")
        .setContentText("Inspecting authorized device traffic")
        .setOngoing(true)
        .setContentIntent(
            PendingIntent.getActivity(
                this,
                0,
                packageManager.getLaunchIntentForPackage(packageName),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            ),
        )
        .build()

    companion object {
        const val ACTION_START = "com.fancy2110.tunnel.START"
        const val ACTION_STOP = "com.fancy2110.tunnel.STOP"
        const val EXTRA_DESKTOP_HOST = "desktop_host"
        const val EXTRA_DESKTOP_PORT = "desktop_port"
        const val EXTRA_DEVICE_ID = "device_id"
        private const val CHANNEL_ID = "qianlier-packet-capture"
        private const val NOTIFICATION_ID = 77
        private const val TAG = "QianlierVpnService"
        private const val STARTUP_TIMEOUT_MS = 30000L // 30 seconds
    }
}
