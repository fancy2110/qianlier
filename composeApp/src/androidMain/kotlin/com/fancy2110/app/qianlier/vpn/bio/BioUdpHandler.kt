package com.fancy2110.app.qianlier.vpn.bio

import android.net.VpnService
import android.util.Log
import com.fancy2110.app.qianlier.vpn.config.Config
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
 *
 */
class BioUdpHandler(
    private var queue: BlockingQueue<UdpPacket>,
    private var networkToDeviceQueue: BlockingQueue<ByteBuffer>,
    private var vpnService: VpnService
) : Runnable {
    private class UdpDownWorker(
        var selector: Selector,
        var networkToDeviceQueue: BlockingQueue<ByteBuffer>,
        var tunnelQueue: BlockingQueue<UdpTunnel>
    ) :
        Runnable {
        @Throws(IOException::class)
        fun sendUdpPack(tunnel: UdpTunnel, source: InetSocketAddress?, data: ByteArray?) {
            var dataLen = 0
            if (data != null) {
                dataLen = data.size
            }
            val packet = buildUdpPacket(
                tunnel.remote!!,
                tunnel.local!!, ipId.addAndGet(1)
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
                    while (true) {
                        val tunnel = tunnelQueue.poll()
                        if (tunnel == null) {
                            break
                        } else {
                            try {
                                val key = tunnel.channel!!.register(
                                    selector,
                                    SelectionKey.OP_READ,
                                    tunnel
                                )
                                key.interestOps(SelectionKey.OP_READ)
                                val isvalid = key.isValid
                            } catch (e: IOException) {
                                Log.d(TAG, "register fail", e)
                            }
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

        companion object {
            private val ipId = AtomicInteger()
        }
    }

    private var udpSockets: MutableMap<String, DatagramChannel> = HashMap()


    private class UdpTunnel {
        var local: InetSocketAddress? = null
        var remote: InetSocketAddress? = null
        var channel: DatagramChannel? = null
    }

    override fun run() {
        try {
            val tunnelQueue: BlockingQueue<UdpTunnel> = ArrayBlockingQueue(100)
            val selector = Selector.open()
            val t = Thread(
                UdpDownWorker(selector, networkToDeviceQueue, tunnelQueue)
            )
            t.start()


            while (true) {
                val packet = queue.take()

                val destinationAddress = packet.ip4Header.destinationAddress

                //Log.d(TAG, String.format("get pack %d udp %d ", packet.packId, header.length));
                val destinationPort = packet.destinationPort
                val sourcePort = packet.sourcePort
                val ipAndPort =
                    destinationAddress.hostAddress + ":" + destinationPort + ":" + sourcePort
                if (!udpSockets.containsKey(ipAndPort)) {
                    val outputChannel = DatagramChannel.open()
                    vpnService.protect(outputChannel.socket())
                    outputChannel.socket().bind(null)
                    outputChannel.connect(InetSocketAddress(destinationAddress, destinationPort))

                    outputChannel.configureBlocking(false)

                    val tunnel = UdpTunnel()
                    tunnel.local =
                        InetSocketAddress(packet.ip4Header.sourceAddress, packet.sourcePort)
                    tunnel.remote = InetSocketAddress(
                        packet.ip4Header.destinationAddress,
                        packet.destinationPort
                    )
                    tunnel.channel = outputChannel
                    tunnelQueue.offer(tunnel)

                    selector.wakeup()

                    udpSockets[ipAndPort] = outputChannel
                }

                val outputChannel = udpSockets[ipAndPort]
                val buffer = packet.backingBuffer
                try {
                    while (packet.backingBuffer!!.hasRemaining()) {
                        val w = outputChannel!!.write(buffer)
                        if (Config.logRW) {
                            Log.d(
                                TAG,
                                String.format(
                                    "write udp pack %d len %d %s ",
                                    packet.packId,
                                    w,
                                    ipAndPort
                                )
                            )
                        }
                    }
                } catch (e: IOException) {
                    Log.e(TAG, "udp write error", e)
                    outputChannel!!.close()
                    udpSockets.remove(ipAndPort)
                }
            }
        } catch (e: Exception) {
            Log.e(TAG, "error", e)
            System.exit(0)
        }
    }

    companion object {
        private const val HEADER_SIZE = Packet.IP4_HEADER_SIZE + Packet.UDP_HEADER_SIZE

        private const val TAG: String = "BioUdpHandler"
    }
}
