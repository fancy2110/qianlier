package com.fancy2110.app.qianlier.vpn.util

import com.fancy2110.app.qianlier.vpn.tcpip.IP4Header
import com.fancy2110.app.qianlier.vpn.tcpip.Packet
import com.fancy2110.app.qianlier.vpn.tcpip.TcpPacket
import com.fancy2110.app.qianlier.vpn.tcpip.TransportProtocol
import com.fancy2110.app.qianlier.vpn.tcpip.UdpPacket
import java.nio.ByteBuffer

object ByteBufferPool {
    private const val BUFFER_SIZE = 16384 // XXX: Is this ideal?

    fun acquire(): ByteBuffer {
        return ByteBuffer.allocate(BUFFER_SIZE)
    }
}


fun ByteBuffer.parse(): Packet? {
    val iP4Header = IP4Header.parse(this)

    return when (iP4Header.protocolNum) {
        TransportProtocol.Tcp.number -> {
            TcpPacket.parse(iP4Header, this)
        }

        TransportProtocol.Udp.number -> {
            UdpPacket.parse(iP4Header, this)
        }

        else -> null
    }
}

