package com.fancy2110.app.qianlier.vpn.bio

import android.net.VpnService
import android.util.Log
import com.fancy2110.app.qianlier.vpn.config.Config
import com.fancy2110.app.qianlier.vpn.tcpip.IpUtil.buildTcpPacket
import com.fancy2110.app.qianlier.vpn.tcpip.Packet
import com.fancy2110.app.qianlier.vpn.tcpip.TCBStatus
import com.fancy2110.app.qianlier.vpn.tcpip.TcpPacket
import com.fancy2110.app.qianlier.vpn.util.ObjAttrUtil
import java.net.InetSocketAddress
import java.nio.ByteBuffer
import java.nio.channels.SelectionKey
import java.nio.channels.Selector
import java.nio.channels.ServerSocketChannel
import java.nio.channels.SocketChannel
import java.util.concurrent.BlockingQueue

class NioSingleThreadTcpHandler(//用于读包
    private var queue: BlockingQueue<TcpPacket>,  //用于读包
    //用于写数据
    private var networkToDeviceQueue: BlockingQueue<ByteBuffer>,  //用于写数据
    //用于保护地址
    private var vpnService: VpnService //用于保护地址
) : Runnable {
    private val objAttrUtil = ObjAttrUtil()
    private var selector: Selector? = null

    private val pipes: MutableMap<String, TcpPipe> = HashMap()


    class TcpPipe(
        var mySequenceNum: Long = 0,
        var theirSequenceNum: Long = 0,
        var myAcknowledgementNum: Long = 0,
        var theirAcknowledgementNum: Long = 0,
        val tunnelId: Int = tunnelIds++,
        var tunnelKey: String? = null,
        var sourceAddress: InetSocketAddress,
        var destinationAddress: InetSocketAddress,
        var remote: SocketChannel,
        var tcbStatus: TCBStatus = TCBStatus.SYN_SENT,

        //
        var upActive: Boolean = true,
        var downActive: Boolean = true,

        var packId: Int = 1,
        var timestamp: Long = 0L,

        var synCount: Int = 0

    ) {
        val remoteOutBuffer: ByteBuffer = ByteBuffer.allocate(8 * 1024)

        companion object {
            var tunnelIds: Int = 0
        }
    }


    @Throws(Exception::class)
    private fun initPipe(packet: TcpPacket): TcpPipe {
        val pipe = TcpPipe(
            remote = SocketChannel.open(),
            sourceAddress = InetSocketAddress(packet.ip4Header.sourceAddress, packet.sourcePort),
            destinationAddress =
            InetSocketAddress(packet.ip4Header.destinationAddress, packet.destinationPort)
        )
        objAttrUtil.setAttr(pipe.remote, "type", "remote")
        objAttrUtil.setAttr(pipe.remote, "pipe", pipe)
        pipe.remote.configureBlocking(false)
        val key = pipe.remote.register(selector, SelectionKey.OP_CONNECT)
        objAttrUtil.setAttr(pipe.remote, "key", key)
        //very important, protect
        vpnService.protect(pipe.remote.socket())
        val b1 = pipe.remote.connect(pipe.destinationAddress)
        pipe.timestamp = System.currentTimeMillis()
        Log.i(TAG, String.format("initPipe %s %s", pipe.destinationAddress, b1))
        return pipe
    }


    private fun sendTcpPack(pipe: TcpPipe, flag: Byte, data: ByteArray?) {
        var dataLen = 0
        if (data != null) {
            dataLen = data.size
        }
        val packet = buildTcpPacket(
            pipe.destinationAddress, pipe.sourceAddress, flag,
            pipe.myAcknowledgementNum, pipe.mySequenceNum, pipe.packId
        )
        pipe.packId += 1
        val byteBuffer = ByteBuffer.allocate(HEADER_SIZE + dataLen)
        //
        byteBuffer.position(HEADER_SIZE)
        if (data != null) {
            if (byteBuffer.remaining() < data.size) {
                System.currentTimeMillis()
            }
            byteBuffer.put(data)
        }
        //
        packet.updateTCPBuffer(
            byteBuffer,
            flag,
            pipe.mySequenceNum,
            pipe.myAcknowledgementNum,
            dataLen
        )
        byteBuffer.position(HEADER_SIZE + dataLen)
        //
        networkToDeviceQueue.offer(byteBuffer)
        //
        if ((flag.toInt() and TcpPacket.SYN.toByte().toInt()) != 0) {
            pipe.mySequenceNum += 1
        }
        if ((flag.toInt() and TcpPacket.FIN.toByte().toInt()) != 0) {
            pipe.mySequenceNum += 1
        }
        if ((flag.toInt() and TcpPacket.ACK.toByte().toInt()) != 0) {
            pipe.mySequenceNum += dataLen.toLong()
        }
    }

    private fun handleSyn(packet: TcpPacket, pipe: TcpPipe) {
        if (pipe.tcbStatus == TCBStatus.SYN_SENT) {
            pipe.tcbStatus = TCBStatus.SYN_RECEIVED
            Log.i(TAG, String.format("handleSyn %s %s", pipe.destinationAddress, pipe.tcbStatus))
        }
        Log.i(TAG, String.format("handleSyn  %d %d", pipe.tunnelId, packet.packId))
        val tcpHeader = packet
        if (pipe.synCount == 0) {
            pipe.mySequenceNum = 1
            pipe.theirSequenceNum = tcpHeader.sequenceNumber
            pipe.myAcknowledgementNum = tcpHeader.sequenceNumber + 1
            pipe.theirAcknowledgementNum = tcpHeader.acknowledgementNumber
            sendTcpPack(pipe, (TcpPacket.SYN or TcpPacket.ACK).toByte(), null)
        } else {
            pipe.myAcknowledgementNum = tcpHeader.sequenceNumber + 1
        }
        pipe.synCount += 1
    }

    private fun handleRst(packet: TcpPacket, pipe: TcpPipe) {
        Log.i(TAG, String.format("handleRst %d", pipe.tunnelId))
        pipe.upActive = false
        pipe.downActive = false
        cleanPipe(pipe)
        pipe.tcbStatus = TCBStatus.CLOSE_WAIT
    }

    @Throws(Exception::class)
    private fun handleAck(packet: TcpPacket, pipe: TcpPipe) {
        if (pipe.tcbStatus == TCBStatus.SYN_RECEIVED) {
            pipe.tcbStatus = TCBStatus.ESTABLISHED

            Log.i(TAG, String.format("handleAck %s %s", pipe.destinationAddress, pipe.tcbStatus))
        }

        if (Config.logAck) {
            Log.d(TAG, String.format("handleAck %d ", packet.packId))
        }

        val tcpHeader = packet
        val payloadSize = packet.backingBuffer.remaining()

        if (payloadSize == 0) {
            return
        }

        val newAck = tcpHeader.sequenceNumber + payloadSize
        if (newAck <= pipe.myAcknowledgementNum) {
            if (Config.logAck) {
                Log.d(
                    TAG,
                    String.format("handleAck duplicate ack", pipe.myAcknowledgementNum, newAck)
                )
            }
            return
        }

        pipe.myAcknowledgementNum = tcpHeader.sequenceNumber
        pipe.theirAcknowledgementNum = tcpHeader.acknowledgementNumber

        pipe.myAcknowledgementNum += payloadSize.toLong()
        //TODO
        pipe.remoteOutBuffer.put(packet.backingBuffer)
        pipe.remoteOutBuffer.flip()
        tryFlushWrite(pipe, pipe.remote)
        sendTcpPack(pipe, TcpPacket.ACK.toByte(), null)
        System.currentTimeMillis()
    }

    private fun getKey(channel: SocketChannel): SelectionKey? {
        return objAttrUtil.getAttr(channel, "key") as SelectionKey?
    }

    @Throws(Exception::class)
    private fun tryFlushWrite(pipe: TcpPipe, channel: SocketChannel): Boolean {
        val buffer = pipe.remoteOutBuffer
        if (pipe.remote.socket().isOutputShutdown && buffer.remaining() != 0) {
            sendTcpPack(pipe, (TcpPacket.FIN or TcpPacket.ACK).toByte(), null)
            buffer.compact()
            return false
        }
        if (!channel.isConnected) {
            Log.i(TAG, "not yet connected")
            val key = objAttrUtil.getAttr(channel, "key") as SelectionKey? ?: return false
            val ops = key.interestOps() or SelectionKey.OP_WRITE
            key.interestOps(ops)
            System.currentTimeMillis()
            buffer.compact()
            return false
        }
        while (buffer.hasRemaining()) {
            var n = 0
            n = channel.write(buffer)
            if (n > 4000) {
                System.currentTimeMillis()
            }
            Log.i(TAG, String.format("tryFlushWrite write %s", n))
            if (n <= 0) {
                Log.i(TAG, "write fail")
                //
                val key = objAttrUtil.getAttr(channel, "key") as SelectionKey? ?: return false
                val ops = key.interestOps() or SelectionKey.OP_WRITE
                key.interestOps(ops)
                System.currentTimeMillis()
                buffer.compact()
                return false
            }
        }
        buffer.clear()
        if (!pipe.upActive) {
            pipe.remote.shutdownOutput()
        }
        return true
    }


    @Throws(Exception::class)
    private fun closeUpStream(pipe: TcpPipe) {
        Log.i(TAG, String.format("closeUpStream %d", pipe.tunnelId))
        try {
            if (pipe.remote != null && pipe.remote.isOpen()) {
                if (pipe.remote.isConnected()) {
                    pipe.remote.shutdownOutput()
                }
            }
        } catch (e: Exception) {
            e.printStackTrace()
        }
        Log.i(TAG, String.format("closeUpStream %d", pipe.tunnelId))
        pipe.upActive = false

        if (isClosedTunnel(pipe)) {
            cleanPipe(pipe)
        }
    }

    @Throws(Exception::class)
    private fun handleFin(packet: TcpPacket, pipe: TcpPipe) {
        Log.i(TAG, String.format("handleFin %d", pipe.tunnelId))
        pipe.myAcknowledgementNum = packet.sequenceNumber + 1
        pipe.theirAcknowledgementNum = packet.acknowledgementNumber
        //TODO
        sendTcpPack(pipe, (TcpPacket.ACK).toByte(), null)
        closeUpStream(pipe)
        pipe.tcbStatus = TCBStatus.CLOSE_WAIT

        Log.i(TAG, String.format("handleFin %s %s", pipe.destinationAddress, pipe.tcbStatus))
    }

    @Throws(Exception::class)
    private fun handlePacket(pipe: TcpPipe, packet: TcpPacket) {
        var end = false
        if (packet.isSYN) {
            handleSyn(packet, pipe)
            end = true
        }
        if (!end && packet.isRST) {
            handleRst(packet, pipe)
            return
        }
        if (!end && packet.isFIN) {
            handleFin(packet, pipe)
            end = true
        }
        if (!end && packet.isACK) {
            handleAck(packet, pipe)
        }
    }

    @Throws(Exception::class)
    private fun handleReadFromVpn(selector: Selector) {
        while (true) {
            val currentPacket = queue.poll() ?: return
            val destinationAddress = currentPacket.ip4Header.destinationAddress
            val tcpHeader = currentPacket
            //Log.d(TAG, String.format("get pack %d tcp " + tcpHeader.printSimple() + " ", currentPacket.packId));
            val destinationPort = tcpHeader.destinationPort
            val sourcePort = tcpHeader.sourcePort
            val ipAndPort = destinationAddress.getHostAddress() + ":" +
                    destinationPort + ":" + sourcePort


            if (!pipes.containsKey(ipAndPort)) {
                val tcpTunnel = initPipe(currentPacket)
                tcpTunnel.tunnelKey = ipAndPort
                pipes[ipAndPort] = tcpTunnel
            }
            val pipe = pipes[ipAndPort] ?: return
            handlePacket(pipe, currentPacket)
        }
    }

    @Throws(Exception::class)
    private fun doAccept(serverChannel: ServerSocketChannel) {
        throw RuntimeException("")
    }

    @Throws(Exception::class)
    private fun doRead(channel: SocketChannel) {
        val buffer = ByteBuffer.allocate(4 * 1024)
        var quitType = ""

        val pipe = objAttrUtil.getAttr(channel, "pipe") as TcpPipe? ?: return

        while (true) {
            buffer.clear()
            val n = BioUtil.read(channel, buffer)
            Log.i(TAG, String.format("read %s", n))
            if (n == -1) {
                quitType = "fin"
                break
            } else if (n == 0) {
                break
            } else {
                if (pipe.tcbStatus != TCBStatus.CLOSE_WAIT) {
                    buffer.flip()
                    val data = ByteArray(buffer.remaining())
                    buffer[data]
                    sendTcpPack(pipe, (TcpPacket.ACK).toByte(), data)
                }
            }
        }
        if (quitType == "fin") {
            closeDownStream(pipe)
        }
    }

    private fun cleanPipe(pipe: TcpPipe) {
        try {
            if (pipe.remote != null && pipe.remote.isOpen()) {
                pipe.remote.close()
            }
            pipes.remove(pipe.tunnelKey)
        } catch (e: Exception) {
            e.printStackTrace()
        }
    }

    @Throws(Exception::class)
    private fun closeRst(pipe: TcpPipe) {
        Log.i(TAG, String.format("closeRst %d", pipe.tunnelId))
        cleanPipe(pipe)
        sendTcpPack(pipe, TcpPacket.RST.toByte(), null)
        pipe.upActive = false
        pipe.downActive = false
    }

    @Throws(Exception::class)
    private fun closeDownStream(pipe: TcpPipe) {
        Log.i(TAG, String.format("closeDownStream %d", pipe.tunnelId))
        if (pipe.remote != null && pipe.remote.isConnected()) {
            pipe.remote.shutdownInput()
            val key = getKey(pipe.remote) ?: return
            val ops = key.interestOps() and (SelectionKey.OP_READ.inv())
            key.interestOps(ops)
        }

        sendTcpPack(pipe, (TcpPacket.FIN or TcpPacket.ACK).toByte(), null)
        pipe.downActive = false
        if (isClosedTunnel(pipe)) {
            cleanPipe(pipe)
        }
    }

    fun isClosedTunnel(tunnel: TcpPipe): Boolean {
        return !tunnel.upActive && !tunnel.downActive
    }

    @Throws(Exception::class)
    private fun doConnect(socketChannel: SocketChannel) {
        Log.i(TAG, String.format("tick %s", tick))
        //
        val type = objAttrUtil.getAttr(socketChannel, "type") as String? ?: return
        val pipe = objAttrUtil.getAttr(socketChannel, "pipe") as TcpPipe? ?: return
        val key = objAttrUtil.getAttr(socketChannel, "key") as SelectionKey? ?: return
        if (type == "remote") {
            val b1 = socketChannel.finishConnect()
            Log.i(
                TAG,
                String.format(
                    "connect %s %s %s",
                    pipe.destinationAddress,
                    b1,
                    System.currentTimeMillis() - pipe.timestamp
                )
            )
            pipe.timestamp = System.currentTimeMillis()
            pipe.remoteOutBuffer.flip()
            key.interestOps(SelectionKey.OP_READ or SelectionKey.OP_WRITE)
        }
    }

    @Throws(Exception::class)
    private fun doWrite(socketChannel: SocketChannel) {
        Log.i(TAG, String.format("tick %s", tick))
        val pipe = objAttrUtil.getAttr(socketChannel, "pipe") as TcpPipe? ?: return
        val flushed = tryFlushWrite(pipe, socketChannel)
        if (flushed) {
            val key1 = objAttrUtil.getAttr(socketChannel, "key") as SelectionKey? ?: return
            key1.interestOps(SelectionKey.OP_READ)
        }
    }


    @Throws(Exception::class)
    private fun handleSockets(selector: Selector) {
        while (selector.selectNow() > 0) {
            val it: MutableIterator<*> = selector.selectedKeys().iterator()
            while (it.hasNext()) {
                val key = it.next() as SelectionKey
                it.remove()
                val pipe = objAttrUtil.getAttr(key.channel(), "pipe") as TcpPipe?
                if (key.isValid) {
                    try {
                        if (key.isAcceptable) {
                            doAccept(key.channel() as ServerSocketChannel)
                        } else if (key.isReadable) {
                            doRead(key.channel() as SocketChannel)
                        } else if (key.isConnectable) {
                            doConnect(key.channel() as SocketChannel)
                            System.currentTimeMillis()
                        } else if (key.isWritable) {
                            doWrite(key.channel() as SocketChannel)
                            System.currentTimeMillis()
                        }
                    } catch (e: Exception) {
                        Log.e(TAG, e.message, e)
                        if (pipe != null) {
                            closeRst(pipe)
                        }
                    }
                }
            }
        }
    }

    private var tick: Long = 0

    override fun run() {
        try {
            val selector = Selector.open()
            while (true) {
                handleReadFromVpn(selector)
                handleSockets(selector)
                tick += 1
                Thread.sleep(1)
            }
        } catch (e: Exception) {
            Log.e(e.message, "", e)
        }
    }

    companion object {
        private const val TAG: String = "NioSingleThreadTcpHandler"

        private const val HEADER_SIZE = Packet.IP4_HEADER_SIZE + Packet.TCP_HEADER_SIZE
    }
}


