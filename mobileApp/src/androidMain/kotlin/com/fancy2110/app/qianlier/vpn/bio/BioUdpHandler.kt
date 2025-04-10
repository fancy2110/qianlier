package com.fancy2110.app.qianlier.vpn.bio

import android.net.VpnService
import android.util.Log
import com.fancy2110.app.qianlier.logger.Logger
import com.fancy2110.app.qianlier.vpn.tcpip.IpUtil.buildUdpPacket
import com.fancy2110.app.qianlier.vpn.tcpip.Packet
import com.fancy2110.app.qianlier.vpn.tcpip.UdpPacket
import com.fancy2110.app.qianlier.vpn.util.ByteBufferPool.acquire
import java.io.IOException
import java.net.InetSocketAddress
import java.nio.ByteBuffer
import java.nio.channels.DatagramChannel
import java.nio.channels.SelectionKey
import java.nio.channels.Selector
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.BlockingQueue
import java.util.concurrent.atomic.AtomicInteger

/**
 *
 * BIO UDP处理器
 * 从queue获取udp包，转发给指定的dns
 */
class BioUdpHandler(
    /**
     * 数据上行队列，将设备读取到的网络包发送给服务器
     * */
    private var queue: BlockingQueue<UdpPacket>,
    /**
     * 数据下行队列，将网络处理的数据转发给tunnel设备
     * */
    private var networkToDeviceQueue: BlockingQueue<ByteBuffer>,
    private var vpnService: VpnService
) : Runnable {

    companion object {
        private const val HEADER_SIZE = Packet.IP4_HEADER_SIZE + Packet.UDP_HEADER_SIZE
        private const val TAG: String = "BioUdpHandler"
        private val ipId = AtomicInteger()
    }

    private var udpSockets: MutableMap<String, DatagramChannel> = HashMap()

    private data class UdpTunnel(
        val local: InetSocketAddress,
        val remote: InetSocketAddress,
        val channel: DatagramChannel,
    )

    private val tunnelQueue: BlockingQueue<UdpTunnel> = ArrayBlockingQueue(100)

    override fun run() {
        try {
            val selector = Selector.open()
            val t = Thread(UdpDownWorker(selector, networkToDeviceQueue))
            t.start()

            while (true) {
                val packet = queue.take()

                val destinationAddress = packet.ip4Header.destinationAddress

                //Log.d(TAG, String.format("get pack %d udp %d ", packet.packId, header.length));
                val destinationPort = packet.destinationPort
                val sourcePort = packet.sourcePort
                val hostAddress = destinationAddress.hostAddress ?: ""
                val ipAndPort = "$hostAddress:$destinationPort:$sourcePort"
                Logger.d(TAG) { "new packet received $ipAndPort" }

                val outputChannel = udpSockets.computeIfAbsent(ipAndPort) {
                    val channel = DatagramChannel.open()
                    //避免数据回环
                    vpnService.protect(channel.socket())

                    channel.apply {
                        socket().bind(null)
                        connect(InetSocketAddress(destinationAddress, destinationPort))
                        configureBlocking(false)
                    }

                    val tunnel = UdpTunnel(
                        InetSocketAddress(packet.ip4Header.sourceAddress, packet.sourcePort),
                        InetSocketAddress(
                            packet.ip4Header.destinationAddress,
                            packet.destinationPort
                        ),
                        channel
                    )

                    tunnelQueue.offer(tunnel)
                    selector.wakeup()
                    channel
                }

                val buffer = packet.backingBuffer
                try {
                    while (packet.backingBuffer.hasRemaining()) {
                        val w = outputChannel.write(buffer)
                        Logger.d(TAG) { "write udp pack ${packet.packId} len $w $ipAndPort " }
                    }
                } catch (e: IOException) {
                    Logger.e(TAG, e) { "udp write error" }
                    outputChannel.close()
                    udpSockets.remove(ipAndPort)
                }
            }
        } catch (e: Exception) {
            Logger.e(TAG, e) { "udp handler exit " }
            System.exit(0)
        }
    }

    private inner class UdpDownWorker(
        var selector: Selector,
        var networkToDeviceQueue: BlockingQueue<ByteBuffer>
    ) : Runnable {
        @Throws(IOException::class)
        fun sendUdpPack(tunnel: UdpTunnel, source: InetSocketAddress?, data: ByteArray?) {
            var dataLen = 0
            if (data != null) {
                dataLen = data.size
            }
            val packet = buildUdpPacket(
                tunnel.remote,
                tunnel.local, ipId.addAndGet(1)
            )

            val byteBuffer = acquire()
            //
            byteBuffer.position(HEADER_SIZE)
            if (data != null) {
                if (byteBuffer.remaining() < data.size) {
                    System.currentTimeMillis()
                }
                byteBuffer.put(data)
            }
            packet.updateUDPBuffer(byteBuffer, dataLen)
            byteBuffer.position(HEADER_SIZE + dataLen)
            networkToDeviceQueue.offer(byteBuffer)
        }


        override fun run() {
            try {
                while (true) {
                    val readyChannels = selector.select()

                    //为所有的队列注册register
                    while (true) {
                        val tunnel = tunnelQueue.poll() ?: break
                        try {
                            val key = tunnel.channel.register(
                                selector,
                                SelectionKey.OP_READ,
                                tunnel
                            )
                            key.interestOps(SelectionKey.OP_READ)
                            Logger.d(TAG) { "register success for ${key.isValid}" }
                        } catch (e: IOException) {
                            Logger.d(TAG, e) { "register fail" }
                        }
                    }

                    if (readyChannels == 0) {
                        selector.selectedKeys().clear()
                        continue
                    }

                    val keys = selector.selectedKeys()
                    val keyIterator = keys.iterator()
                    while (keyIterator.hasNext()) {
                        val key = keyIterator.next()
                        keyIterator.remove()
                        if (key.isValid && key.isReadable) {
                            try {
                                val inputChannel = key.channel() as DatagramChannel

                                val receiveBuffer = acquire()
                                val readBytes = inputChannel.read(receiveBuffer)
                                receiveBuffer.flip()
                                val data = ByteArray(receiveBuffer.remaining())
                                receiveBuffer[data]
                                sendUdpPack(
                                    key.attachment() as UdpTunnel,
                                    inputChannel.localAddress as InetSocketAddress,
                                    data
                                )
                            } catch (e: IOException) {
                                Log.e(TAG, "error", e)
                            }
                        }
                    }
                }
            } catch (e: Exception) {
                Log.e(TAG, "error", e)
                System.exit(0)
            } finally {
                Log.d(TAG, "BioUdpHandler quit")
            }
        }
    }
}
