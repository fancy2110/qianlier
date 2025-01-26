package com.fancy2110.app.qianlier.vpn

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Intent
import android.net.VpnService
import android.os.Handler
import android.os.Message
import android.os.ParcelFileDescriptor
import android.util.Log
import androidx.core.app.NotificationCompat
import com.fancy2110.app.qianlier.MainActivity
import com.fancy2110.app.qianlier.R
import com.fancy2110.app.qianlier.logger.Logger
import com.fancy2110.app.qianlier.vpn.bio.BioUdpHandler
import com.fancy2110.app.qianlier.vpn.bio.NioSingleThreadTcpHandler
import com.fancy2110.app.qianlier.vpn.config.Config
import com.fancy2110.app.qianlier.vpn.tcpip.TcpPacket
import com.fancy2110.app.qianlier.vpn.tcpip.UdpPacket
import com.fancy2110.app.qianlier.vpn.util.ByteBufferPool
import com.fancy2110.app.qianlier.vpn.util.parse
import java.io.Closeable
import java.io.FileDescriptor
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.nio.ByteBuffer
import java.nio.channels.FileChannel
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.BlockingQueue
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicLong


class LocalVPNService : VpnService(), Handler.Callback {
    private var vpnInterface: ParcelFileDescriptor? = null

    private var pendingIntent: PendingIntent? = null

    private var deviceToNetworkUDPQueue: BlockingQueue<UdpPacket> = ArrayBlockingQueue(1000)
    private var deviceToNetworkTCPQueue: BlockingQueue<TcpPacket> = ArrayBlockingQueue(1000)
    private var networkToDeviceQueue: BlockingQueue<ByteBuffer> = ArrayBlockingQueue(1000)
    private var executorService: ExecutorService = Executors.newFixedThreadPool(10)

    override fun onCreate() {
        super.onCreate()
        val vpnInterface = checkNotNull(setupVPN()) { "create failed" }

        val notificationIntent = Intent(this, MainActivity::class.java)
        notificationIntent.addFlags(Intent.FLAG_RECEIVER_FOREGROUND)
        pendingIntent = PendingIntent.getActivity(
            this, 0,
            notificationIntent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        executorService.submit(BioUdpHandler(deviceToNetworkUDPQueue, networkToDeviceQueue, this))
        //executorService.submit(new BioTcpHandler(deviceToNetworkTCPQueue, networkToDeviceQueue, this));
        executorService.submit(
            NioSingleThreadTcpHandler(
                deviceToNetworkTCPQueue, networkToDeviceQueue,
                this
            )
        )

        executorService.submit(
            VPNRunnable(
                vpnInterface.fileDescriptor,
                deviceToNetworkUDPQueue, deviceToNetworkTCPQueue, networkToDeviceQueue
            )
        )
        this.vpnInterface = vpnInterface
        Logger.i(TAG) { "Started" }
    }


    private fun setupVPN(): ParcelFileDescriptor? {
        return try {
            val builder = Builder()
            builder.addAddress(VPN_ADDRESS, 32)
            builder.addRoute(VPN_ROUTE, 0)
            builder.addDnsServer(Config.dns)
//            if (Config.testLocal) {
//                builder.addAllowedApplication("com.fancy2110.app.qianlier")
//            }
            builder.setSession(getString(R.string.app_name))
            pendingIntent?.let {
                builder.setConfigureIntent(it)
            }

            builder.establish()
        } catch (e: Exception) {
            Logger.i(TAG, e) { "setup vpn interface failed" }
            null
        }
    }

    override fun onStartCommand(intent: Intent, flags: Int, startId: Int): Int {
        return when (intent.action) {
            ACTION_CONNECT -> connect()
            ACTION_DISCONNECT -> disconnect()
            else -> START_STICKY
        }
    }

    private fun connect(): Int {
        updateForegroundNotification(R.string.connecting)
        return START_STICKY
    }

    private fun disconnect(): Int {
        executorService.shutdownNow()
        cleanup()
        stopForeground(STOP_FOREGROUND_REMOVE)
        Logger.d(TAG) { "disconnect" }
        return START_NOT_STICKY
    }


    override fun onDestroy() {
        super.onDestroy()
        disconnect()
    }

    private fun updateForegroundNotification(message: Int) {
        val mNotificationManager = getSystemService(NOTIFICATION_SERVICE) as NotificationManager
        mNotificationManager.createNotificationChannel(
            NotificationChannel(
                NOTIFICATION_CHANNEL_ID, NOTIFICATION_CHANNEL_ID,
                NotificationManager.IMPORTANCE_DEFAULT
            )
        )
        startForeground(
            1, NotificationCompat.Builder(this, NOTIFICATION_CHANNEL_ID)
                .setShowWhen(true)
                .setSmallIcon(R.drawable.ic_launcher_foreground)
                .setContentText(getString(message))
                .setContentIntent(pendingIntent)
                .build()
        )
    }

    private fun cleanup() {
        deviceToNetworkTCPQueue.clear()
        deviceToNetworkUDPQueue.clear()
        networkToDeviceQueue.clear()
        closeResources(vpnInterface)
    }

    override fun handleMessage(msg: Message): Boolean {
        Logger.d(TAG) { "handle message, msg:${msg.what}" }
        return false
    }


    private class VPNRunnable(
        private val vpnFileDescriptor: FileDescriptor,
        private val deviceToNetworkUDPQueue: BlockingQueue<UdpPacket>,
        private val deviceToNetworkTCPQueue: BlockingQueue<TcpPacket>,
        private val networkToDeviceQueue: BlockingQueue<ByteBuffer>
    ) : Runnable {
        class WriteVpnThread(
            var vpnOutput: FileChannel,
            private val networkToDeviceQueue: BlockingQueue<ByteBuffer>
        ) : Runnable {
            override fun run() {
                while (true) {
                    try {
                        val bufferFromNetwork = networkToDeviceQueue.take()
                        bufferFromNetwork.flip()
                        while (bufferFromNetwork.hasRemaining()) {
                            val w = vpnOutput.write(bufferFromNetwork).toLong()
                            if (w > 0) {
                                downByte.addAndGet(w)
                            }
                            if (Config.logRW) {
                                Log.d(TAG, "vpn write $w")
                            }
                        }
                    } catch (e: Exception) {
                        Log.i(TAG, "WriteVpnThread fail", e)
                    }
                }
            }
        }

        override fun run() {
            Logger.d(TAG) { " VPNRunnable start " }
            val vpnInput = FileInputStream(vpnFileDescriptor).channel
            val vpnOutput = FileOutputStream(vpnFileDescriptor).channel
            val t = Thread(WriteVpnThread(vpnOutput, networkToDeviceQueue))
            t.start()
            try {
                var bufferToNetwork: ByteBuffer? = null
                while (!Thread.interrupted()) {
                    bufferToNetwork = ByteBufferPool.acquire()
                    val readBytes = vpnInput.read(bufferToNetwork).toLong()

                    upByte.addAndGet(readBytes)

                    if (readBytes > 0) {
                        bufferToNetwork.flip()

                        when (val packet = bufferToNetwork.parse()) {
                            is TcpPacket -> {
                                if (Config.logRW) {
                                    Log.i(TAG, "read tcp $readBytes")
                                }
                                deviceToNetworkTCPQueue.offer(packet)
                            }

                            is UdpPacket -> {
                                if (Config.logRW) {
                                    Log.i(TAG, "read udp$readBytes")
                                }
                                deviceToNetworkUDPQueue.offer(packet)
                            }

                            else -> {
                                Log.w(
                                    TAG,
                                    "Unknown packet protocol type ${packet?.ip4Header?.protocolNum}",
                                )
                            }
                        }
                    } else {
                        try {
                            Thread.sleep(10)
                        } catch (e: InterruptedException) {
                            e.printStackTrace()
                        }
                    }
                }
            } catch (e: IOException) {
                Log.w(TAG, e.toString(), e)
            } finally {
                closeResources(vpnInput, vpnOutput)
            }
        }
    }


    companion object {
        private const val TAG: String = "Vpn-Service"
        private const val VPN_ADDRESS = "10.0.0.2" // Only IPv4 support for now
        private const val VPN_ROUTE = "0.0.0.0" // Intercept everything

        private const val NOTIFICATION_CHANNEL_ID = "com.fancy2110.android.vpn.DEFAULT_CHANNEL"
        const val ACTION_CONNECT: String = "com.fancy2110.android.vpn.START"
        const val ACTION_DISCONNECT: String = "com.fancy2110.android.vpn.STOP"


        @JvmStatic
        var downByte: AtomicLong = AtomicLong(0)

        @JvmStatic
        var upByte: AtomicLong = AtomicLong(0)

        private fun closeResources(vararg resources: Closeable?) {
            for (resource in resources) {
                try {
                    resource?.close()
                } catch (e: IOException) {
                    // Ignore
                }
            }
        }
    }

}
