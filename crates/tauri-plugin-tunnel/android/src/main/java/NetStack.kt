// NetStack.kt – User-mode TCP/UDP protocol stack for TUN packets.
//
// Reads raw IP packets from the TUN file descriptor and reconstructs
// TCP streams / UDP datagrams. These are then encoded as tunnel frames
// and sent to the desktop gateway via [TunnelSession].
//
// P1: TCP state machine with seq/ack tracking.
// Future: full retransmission and windowing.

package com.fancy2110.tunnel

import java.net.InetAddress
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.Random
import java.util.concurrent.ConcurrentHashMap

class NetStack(
    private val tunnel: TunnelSession,
    private val dnsProxy: DnsProxy,
) {
    // TCP connection tracking: "srcIP:srcPort→dstIP:dstPort" → TcpState
    private val tcpConns = ConcurrentHashMap<String, TcpState>()
    private val rng = Random()

    fun processPacket(packet: ByteArray, length: Int) {
        if (length < 20) return
        val ipVersion = (packet[0].toInt() ushr 4) and 0x0f
        when (ipVersion) {
            4 -> processIpv4(packet, length)
            6 -> processIpv6(packet, length)
        }
    }

    private fun processIpv4(packet: ByteArray, length: Int) {
        if (length < 20) return
        val protocol = packet[9].toInt() and 0xff
        val headerLen = (packet[0].toInt() and 0x0f) * 4
        val payload = packet.copyOfRange(headerLen, length)

        when (protocol) {
            6 -> processTcpSegment(payload, destinationAddress(packet, 4))
            17 -> processUdpDatagram(payload, destinationAddress(packet, 4))
        }
    }

    private fun processIpv6(packet: ByteArray, length: Int) {
        if (length < 40) return
        val protocol = packet[6].toInt() and 0xff
        val payload = packet.copyOfRange(40, length)

        when (protocol) {
            6 -> processTcpSegment(payload, destinationAddress(packet, 6))
            17 -> processUdpDatagram(payload, destinationAddress(packet, 6))
        }
    }

    private fun processTcpSegment(segment: ByteArray, destination: String) {
        if (segment.size < 20) return
        val srcPort = ((segment[0].toInt() and 0xff) shl 8) or (segment[1].toInt() and 0xff)
        val dstPort = ((segment[2].toInt() and 0xff) shl 8) or (segment[3].toInt() and 0xff)
        val seqNum = ByteBuffer.wrap(segment, 4, 4).order(ByteOrder.BIG_ENDIAN).int.toLong() and 0xFFFF_FFFFL
        val ackNum = ByteBuffer.wrap(segment, 8, 4).order(ByteOrder.BIG_ENDIAN).int.toLong() and 0xFFFF_FFFFL
        val flags = segment[13].toInt() and 0xff
        val isSyn = (flags and 0x02) != 0
        val isAck = (flags and 0x10) != 0
        val isFin = (flags and 0x01) != 0
        val isRst = (flags and 0x04) != 0

        val connKey = "$srcPort→$destination:$dstPort"

        if (isSyn && !isAck && !tcpConns.containsKey(connKey)) {
            // New connection → open a tunnel stream
            val streamId = tunnel.openTcpStream(destination, dstPort)
            val mySeq = rng.nextInt().toLong() and 0xFFFF_FFFFL
            val state = TcpState(
                streamId = streamId,
                srcPort = srcPort, dstPort = dstPort,
                remoteSeq = seqNum + 1,  // expect next byte after SYN
                localSeq = mySeq,
                remoteAck = mySeq + 1,
            )
            tcpConns[connKey] = state
            // Send SYN-ACK back to the phone
            val synAck = buildTcpHeader(srcPort, dstPort, mySeq, seqNum + 1, 0x12)
            tunnel.sendStreamData(state.streamId, synAck)
        } else if (isRst) {
            val conn = tcpConns.remove(connKey) ?: return
            tunnel.closeStream(conn.streamId)
        } else {
            val conn = tcpConns[connKey] ?: return

            // Update remote ack from client
            if (isAck) {
                conn.remoteAck = ackNum
            }

            // Extract TCP payload
            val dataOffset = ((segment[12].toInt() ushr 4) and 0x0f) * 4
            val data = segment.copyOfRange(dataOffset, segment.size)

            if (data.isNotEmpty()) {
                conn.localSeq += data.size.toLong()
                tunnel.sendStreamData(conn.streamId, data)
            }

            if (isFin) {
                conn.remoteSeq = seqNum + 1
                // Send FIN-ACK back
                val finAck = buildTcpHeader(srcPort, dstPort, conn.localSeq, conn.remoteSeq, 0x11)
                tunnel.sendStreamData(conn.streamId, finAck)
                tunnel.closeStream(conn.streamId)
                tcpConns.remove(connKey)
            }
        }
    }

    private fun processUdpDatagram(datagram: ByteArray, destination: String) {
        if (datagram.size < 8) return
        val srcPort = ((datagram[0].toInt() and 0xff) shl 8) or (datagram[1].toInt() and 0xff)
        val dstPort = ((datagram[2].toInt() and 0xff) shl 8) or (datagram[3].toInt() and 0xff)
        val payload = datagram.copyOfRange(8, datagram.size)

        if (dstPort == 53) {
            dnsProxy.forward(srcPort, payload)
        } else {
            tunnel.sendUdpDatagram(destination, dstPort, payload)
        }
    }

    /** Build a minimal TCP header (20 bytes, no options) for ACK/SYN-ACK frames. */
    private fun buildTcpHeader(
        srcPort: Int, dstPort: Int, seq: Long, ack: Long, flags: Int,
    ): ByteArray {
        val hdr = ByteArray(20)
        val buf = ByteBuffer.wrap(hdr).order(ByteOrder.BIG_ENDIAN)
        buf.putShort(srcPort.toShort())
        buf.putShort(dstPort.toShort())
        buf.putInt(seq.toInt())
        buf.putInt(ack.toInt())
        buf.putShort((5 shl 12).toShort()) // dataOffset=5 (20 bytes), reserved=0
        buf.put(flags.toByte())            // ACK=0x10, SYN-ACK=0x12, FIN-ACK=0x11
        buf.putShort(0xFFFF.toShort())     // window size (max)
        buf.putShort(0)                    // checksum (simplified: 0)
        buf.putShort(0)                    // urgent pointer
        return hdr
    }

    private fun destinationAddress(packet: ByteArray, version: Int): String = when (version) {
        4 -> InetAddress.getByAddress(packet.copyOfRange(16, 20)).hostAddress ?: "0.0.0.0"
        else -> InetAddress.getByAddress(packet.copyOfRange(24, 40)).hostAddress ?: "::"
    }
}

/** Per-connection TCP state for seq/ack tracking. */
data class TcpState(
    val streamId: Int,
    val srcPort: Int,
    val dstPort: Int,
    var remoteSeq: Long,   // next expected byte from remote
    var localSeq: Long,    // next byte we'll send
    var remoteAck: Long,   // last ack received from remote
)

// DNS proxy – forwards DNS queries through the tunnel to the desktop resolver.
class DnsProxy(private val tunnel: TunnelSession) {
    fun forward(srcPort: Int, query: ByteArray) {
        tunnel.sendDnsQuery(srcPort, query)
    }
}
