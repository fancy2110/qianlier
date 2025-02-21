package com.fancy2110.app.qianlier.vpn

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Intent
import android.net.VpnService
import android.os.Handler
import android.os.HandlerThread
import android.os.Message
import android.os.ParcelFileDescriptor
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
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.net.Inet4Address
import java.nio.ByteBuffer
import java.nio.channels.FileChannel
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.BlockingQueue
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong


class LocalVPNService : VpnService(), Handler.Callback {
    private var vpnInterface: ParcelFileDescriptor? = null

    private var pendingIntent: PendingIntent? = null

    private var deviceToNetworkUDPQueue: BlockingQueue<UdpPacket> = ArrayBlockingQueue(1000)
    private var deviceToNetworkTCPQueue: BlockingQueue<TcpPacket> = ArrayBlockingQueue(1000)
    private var networkToDeviceQueue: BlockingQueue<ByteBuffer> = ArrayBlockingQueue(1000)
    private var executorService: ExecutorService = Executors.newFixedThreadPool(10)

    private var handler: Handler? = null
    private var worker: HandlerThread? = null
    private var vpnInput: FileChannel? = null
    private var vpnOutput: FileChannel? = null

    private val resources = mutableListOf<Closeable>()

    override fun onCreate() {
        super.onCreate()
        worker = HandlerThread("vpn-core-worker")
        worker?.apply {
            start()
            handler = Handler(looper, this@LocalVPNService)
        }
        Logger.d(TAG) { "Vpn Service Started" }

        buildPendingIntent()
    }

    private fun buildPendingIntent() {
        val notificationIntent = Intent(this, MainActivity::class.java)
        notificationIntent.addFlags(Intent.FLAG_RECEIVER_FOREGROUND)
        pendingIntent = PendingIntent.getActivity(
            this, 0,
            notificationIntent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
    }

    override fun onStartCommand(intent: Intent, flags: Int, startId: Int): Int {
        handler ?: return START_STICKY
        return when (intent.action) {
            ACTION_CONNECT -> {
                handler?.sendEmptyMessage(MSG_START)
                START_STICKY
            }

            ACTION_DISCONNECT -> {
                handler?.sendEmptyMessage(MSG_STOP)
                START_NOT_STICKY
            }

            else -> START_STICKY
        }
    }

    override fun handleMessage(msg: Message): Boolean {
        Logger.d(TAG) { "handle message, msg:${msg.what}" }
        return when (msg.what) {
            MSG_START -> {
                connect()
                true
            }

            MSG_STOP -> {
                disconnect()
                true
            }

            else -> false
        }
    }

    private fun setupVPN(): ParcelFileDescriptor? {
        return try {
            val builder = Builder()

            // 指定虚拟网络接口的 IP 地址和子网掩码
            val localAddress = Inet4Address.getByName(VPN_ADDRESS)
            builder.addAddress(localAddress, 24)

            // 指定 DNS 服务器
            val dns = Inet4Address.getByName(Config.dns)
            builder.addDnsServer(dns)

            // 添加路由规则
            val route = Inet4Address.getByName(VPN_ROUTE)
            builder.addRoute(route, 0)
            if (Config.testLocal) {
                builder.addAllowedApplication(applicationContext.packageName)
            }
            builder.setSession(getString(R.string.app_name))
            pendingIntent?.let {
                builder.setConfigureIntent(it)
            }

            builder.establish()?.apply {
                resources.add(this)
            }
        } catch (e: Exception) {
            Logger.e(TAG, e) { "setup vpn interface failed" }
            null
        }
    }

    private fun connect(): Int {
        val vpnInterface = checkNotNull(setupVPN()) { "create failed" }
        Logger.d(TAG) { "start connecting" }

        /**
         * 更新通知栏
         * */
        updateForegroundNotification(R.string.connecting)

        executorService.submit(BioUdpHandler(deviceToNetworkUDPQueue, networkToDeviceQueue, this))
        //executorService.submit(new BioTcpHandler(deviceToNetworkTCPQueue, networkToDeviceQueue, this));
        executorService.submit(
            NioSingleThreadTcpHandler(deviceToNetworkTCPQueue, networkToDeviceQueue, this)
        )

        val fd = vpnInterface.fileDescriptor
        val vpnInput = FileInputStream(fd).channel
        resources.add(vpnInput)
        val vpnOutput = FileOutputStream(fd).channel
        resources.add(vpnOutput)

        executorService.submit(
            VPNRunnable(vpnInput, deviceToNetworkUDPQueue, deviceToNetworkTCPQueue)
        )

        executorService.submit(WriteVpnThread(vpnOutput, networkToDeviceQueue))
        this.vpnInterface = vpnInterface
        return START_STICKY
    }

    private fun disconnect(): Int {
        worker?.quitSafely()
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

        val notification = NotificationCompat.Builder(this, NOTIFICATION_CHANNEL_ID)
            .setShowWhen(true)
            .setSmallIcon(R.drawable.ic_launcher_foreground)
            .setContentText(getString(message))
            .setContentIntent(pendingIntent)
            .build()
        startForeground(1, notification)
    }

    private fun cleanup() {
        Logger.d(TAG) { "clean up all resources" }
        deviceToNetworkTCPQueue.clear()
        deviceToNetworkUDPQueue.clear()
        networkToDeviceQueue.clear()
        worker = null
        handler = null
        closeResources(vpnInterface)
    }

    private class WriteVpnThread(
        var vpnOutput: FileChannel,
        private val networkToDeviceQueue: BlockingQueue<ByteBuffer>
    ) : Runnable {
        override fun run() {
            val downByte = AtomicInteger(0)
            while (true) {
                val netData = networkToDeviceQueue.take()
                try {
                    netData.flip()
                    while (netData.hasRemaining()) {
                        val w = vpnOutput.write(netData)
                        val totalBytes = downByte.addAndGet(w)
                        Logger.d(TAG) { "vpn write $totalBytes" }
                    }
                } catch (e: Exception) {
                    Logger.e(TAG, e) { "write data to vpn tunnel fail, data:$netData" }
                }
            }
        }
    }

    /**
     * VPN 核心工作线程，读取网路设备数据
     * */
    private class VPNRunnable(
        private val inputChannel: FileChannel,
        private val deviceToNetworkUDPQueue: BlockingQueue<UdpPacket>,
        private val deviceToNetworkTCPQueue: BlockingQueue<TcpPacket>,
    ) : Runnable {
        override fun run() {
            Logger.d(TAG) { "VPNRunnable start " }
            val upByte = AtomicInteger(0)
            try {
                while (true) {
                    val bufferToNetwork = ByteBufferPool.acquire()
                    val readBytes = inputChannel.read(bufferToNetwork)
                    upByte.addAndGet(readBytes)
                    if (readBytes > 0) {
                        bufferToNetwork.flip()
                        when (val packet = bufferToNetwork.parse()) {
                            is TcpPacket -> {
                                Logger.d(TAG) { "read tcp $readBytes, packet:${packet}" }
                                deviceToNetworkTCPQueue.offer(packet)
                            }

                            is UdpPacket -> {
                                Logger.i(TAG) { "read udp$readBytes, packet:$packet" }
                                deviceToNetworkUDPQueue.offer(packet)
                            }

                            else -> {
                                Logger.w(TAG) { "Unknown packet protocol type ${packet?.ip4Header?.protocolNum}" }
                            }
                        }
                    } else {
                        try {
                            Thread.sleep(10)
                        } catch (e: InterruptedException) {
                            //just ignore
                        }
                    }
                }
            } catch (e: Throwable) {
                Logger.w(TAG, e) { "read vpn data from input channel failed" }
            } finally {
                Logger.d(TAG) { "read vpn data end" }
                closeResources(inputChannel)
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

        private const val MSG_START = 0x0000
        private const val MSG_STOP = 0x0001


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
