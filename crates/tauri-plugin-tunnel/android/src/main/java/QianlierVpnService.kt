package com.fancy2110.tunnel

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.net.VpnService
import android.os.Build
import android.os.ParcelFileDescriptor
import androidx.core.app.NotificationCompat
import java.io.FileInputStream
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.concurrent.thread

class QianlierVpnService : VpnService() {
    private var tunnel: ParcelFileDescriptor? = null
    private var worker: Thread? = null
    private val running = AtomicBoolean(false)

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
        if (running.get()) return
        createNotificationChannel()
        startForeground(NOTIFICATION_ID, buildNotification())
        TunnelState.resetCounters()

        // Read desktop connection params from intent extras (set by TunnelPlugin)
        val desktopHost = intent?.getStringExtra(EXTRA_DESKTOP_HOST) ?: "10.0.2.2"
        val desktopPort = intent?.getIntExtra(EXTRA_DESKTOP_PORT, 9843) ?: 9843
        val deviceId = intent?.getStringExtra(EXTRA_DEVICE_ID) ?: "android-dev"

        try {
            tunnel = Builder()
                .setSession("Qianlier")
                .setMtu(1500)
                .addAddress("10.77.0.2", 32)
                .addAddress("fd77::2", 128)
                .addRoute("0.0.0.0", 0)
                .addRoute("::", 0)
                // DNS queries captured by TUN and proxied through desktop
                .addDnsServer("10.77.0.1")
                .establish()
                ?: error("Android did not establish the VPN interface")
            running.set(true)
            TunnelState.state = "capturing"
            TunnelState.permissionGranted = true

            // Create tunnel session and network stack
            val session = TunnelSession(desktopHost, desktopPort, deviceId)
            val result = session.connect()
            if (result.isFailure) {
                error("Failed to connect to desktop: ${result.exceptionOrNull()?.message}")
            }
            val dnsProxy = DnsProxy(session)
            netStack = NetStack(session, dnsProxy)

            val descriptor = tunnel ?: error("VPN interface was closed during startup")
            worker = thread(name = "qianlier-tun-reader") { capturePackets(descriptor) }
        } catch (error: Exception) {
            TunnelState.state = "failed"
            TunnelState.error = error.message ?: error.javaClass.simpleName
            stopForeground(STOP_FOREGROUND_REMOVE)
        }
    }

    private fun capturePackets(descriptor: ParcelFileDescriptor) {
        val input = FileInputStream(descriptor.fileDescriptor)
        val packet = ByteArray(65_535)
        try {
            while (running.get()) {
                val length = input.read(packet)
                if (length <= 0) continue
                TunnelState.packets.incrementAndGet()
                TunnelState.bytes.addAndGet(length.toLong())
                netStack?.processPacket(packet, length)
            }
        } catch (error: Exception) {
            if (running.get()) {
                TunnelState.state = "failed"
                TunnelState.error = error.message ?: error.javaClass.simpleName
            }
        } finally {
            running.set(false)
        }
    }

    private fun stopTunnel() {
        running.set(false)
        tunnel?.close()
        tunnel = null
        netStack = null
        worker?.interrupt()
        worker = null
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
    }
}
