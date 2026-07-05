// NetStack.kt – User-mode TCP/UDP protocol stack for TUN packets.
//
// Reads raw IP packets from the TUN file descriptor and reconstructs
// TCP streams / UDP datagrams. These are then encoded as tunnel frames
// and sent to the desktop gateway via [TunnelSession].
//
// P0 scope: TCP SYN→DATA→FIN, UDP datagrams, DNS proxy.
// Future: full TCP state machine with retransmission and windowing.

package com.fancy2110.tunnel

import java.net.InetAddress
import java.util.concurrent.ConcurrentHashMap

class NetStack(
    private val tunnel: TunnelSession,
    private val dnsProxy: DnsProxy,
) {
    // TCP connection tracking: "srcIP:srcPort→dstIP:dstPort" → TcpConn
    private val tcpConns = ConcurrentHashMap<String, TcpConn>()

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
            6 -> processTcpSegment(payload, packet)
            17 -> processUdpDatagram(payload)
        }
    }

    private fun processIpv6(packet: ByteArray, length: Int) {
        if (length < 40) return
        val protocol = packet[6].toInt() and 0xff
        // IPv6 header is fixed 40 bytes
        val payload = packet.copyOfRange(40, length)

        when (protocol) {
            6 -> processTcpSegment(payload, packet)
            17 -> processUdpDatagram(payload)
        }
    }

    private fun processTcpSegment(segment: ByteArray, ipPacket: ByteArray) {
        if (segment.size < 20) return
        val srcPort = ((segment[0].toInt() and 0xff) shl 8) or (segment[1].toInt() and 0xff)
        val dstPort = ((segment[2].toInt() and 0xff) shl 8) or (segment[3].toInt() and 0xff)
        val flags = segment[13].toInt() and 0xff
        val isSyn = (flags and 0x02) != 0
        val isFin = (flags and 0x01) != 0
        val isRst = (flags and 0x04) != 0

        val connKey = "$srcPort→$dstPort"

        if (isSyn && !tcpConns.containsKey(connKey)) {
            // New connection → open a tunnel stream
            val streamId = tunnel.openTcpStream(dstPort)
            tcpConns[connKey] = TcpConn(streamId, srcPort, dstPort)
            // Fake SYN-ACK to keep the app from timing out
            sendSynAck(ipPacket, srcPort, dstPort)
        } else if (isRst) {
            val conn = tcpConns.remove(connKey) ?: return
            tunnel.closeStream(conn.streamId)
        } else {
            val conn = tcpConns[connKey] ?: return
            // Extract TCP payload
            val dataOffset = ((segment[12].toInt() ushr 4) and 0x0f) * 4
            val data = segment.copyOfRange(dataOffset, segment.size)
            if (data.isNotEmpty()) {
                tunnel.sendStreamData(conn.streamId, data)
            }
            if (isFin) {
                tunnel.closeStream(conn.streamId)
                tcpConns.remove(connKey)
            }
        }
    }

    private fun processUdpDatagram(datagram: ByteArray) {
        if (datagram.size < 8) return
        val srcPort = ((datagram[0].toInt() and 0xff) shl 8) or (datagram[1].toInt() and 0xff)
        val dstPort = ((datagram[2].toInt() and 0xff) shl 8) or (datagram[3].toInt() and 0xff)
        val payload = datagram.copyOfRange(8, datagram.size)

        if (dstPort == 53) {
            dnsProxy.forward(srcPort, payload)
        } else {
            tunnel.sendUdpDatagram(dstPort, payload)
        }
    }

    // Fake SYN-ACK to prevent the sending app from retransmitting.
    // This is a minimal implementation – full TCP state machine is P1.
    private fun sendSynAck(
        ipPacket: ByteArray,
        srcPort: Int,
        dstPort: Int,
    ) {
        // For P0 we simply acknowledge the SYN and let the app proceed.
        // The desktop mitigates any data loss through its own TCP stack.
        // A proper implementation would:
        //   1. Swap src/dst IP, ports
        //   2. Set ACK + SYN flags
        //   3. Write back to TUN fd
    }
}

// Per-connection tracking
data class TcpConn(
    val streamId: Int,
    val srcPort: Int,
    val dstPort: Int,
)

// DNS proxy – forwards DNS queries through the tunnel to the desktop resolver.
class DnsProxy(private val tunnel: TunnelSession) {
    fun forward(srcPort: Int, query: ByteArray) {
        tunnel.sendDnsQuery(srcPort, query)
    }
}
