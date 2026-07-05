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
import java.net.InetAddress
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.concurrent.thread

class QianlierVpnService : VpnService() {
    private var tunnel: ParcelFileDescriptor? = null
    private var worker: Thread? = null
    private val running = AtomicBoolean(false)

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_STOP -> stopTunnel()
            else -> startTunnel()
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

    private fun startTunnel() {
        if (running.get()) return
        createNotificationChannel()
        startForeground(NOTIFICATION_ID, buildNotification())
        TunnelState.resetCounters()

        try {
            tunnel = Builder()
                .setSession("Qianlier capture demo")
                .setMtu(1500)
                .addAddress("10.77.0.2", 32)
                .addAddress("fd77::2", 128)
                .addRoute("0.0.0.0", 0)
                .addRoute("::", 0)
                .addDnsServer("1.1.1.1")
                .establish()
                ?: error("Android did not establish the VPN interface")
            running.set(true)
            TunnelState.state = "capturing"
            TunnelState.permissionGranted = true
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
                inspectPacket(packet, length)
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

    private fun inspectPacket(packet: ByteArray, length: Int) {
        TunnelState.packets.incrementAndGet()
        TunnelState.bytes.addAndGet(length.toLong())
        when ((packet[0].toInt() ushr 4) and 0x0f) {
            4 -> inspectIpv4(packet, length)
            6 -> inspectIpv6(packet, length)
        }
    }

    private fun inspectIpv4(packet: ByteArray, length: Int) {
        if (length < 20) return
        TunnelState.ipv4Packets.incrementAndGet()
        recordProtocol(packet[9].toInt() and 0xff)
        TunnelState.lastSource = InetAddress.getByAddress(packet.copyOfRange(12, 16)).hostAddress
        TunnelState.lastDestination = InetAddress.getByAddress(packet.copyOfRange(16, 20)).hostAddress
    }

    private fun inspectIpv6(packet: ByteArray, length: Int) {
        if (length < 40) return
        TunnelState.ipv6Packets.incrementAndGet()
        recordProtocol(packet[6].toInt() and 0xff)
        TunnelState.lastSource = InetAddress.getByAddress(packet.copyOfRange(8, 24)).hostAddress
        TunnelState.lastDestination = InetAddress.getByAddress(packet.copyOfRange(24, 40)).hostAddress
    }

    private fun recordProtocol(protocol: Int) {
        TunnelState.lastProtocol = when (protocol) {
            6 -> "TCP".also { TunnelState.tcpPackets.incrementAndGet() }
            17 -> "UDP".also { TunnelState.udpPackets.incrementAndGet() }
            1 -> "ICMP"
            58 -> "ICMPv6"
            else -> "IP/$protocol"
        }
    }

    private fun stopTunnel() {
        running.set(false)
        tunnel?.close()
        tunnel = null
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
                NotificationChannel(CHANNEL_ID, "Packet capture", NotificationManager.IMPORTANCE_LOW),
            )
        }
    }

    private fun buildNotification() = NotificationCompat.Builder(this, CHANNEL_ID)
        .setSmallIcon(android.R.drawable.stat_sys_download_done)
        .setContentTitle("Qianlier packet capture")
        .setContentText("Capture-only demo is reading authorized device traffic")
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
        private const val CHANNEL_ID = "qianlier-packet-capture"
        private const val NOTIFICATION_ID = 77
    }
}
