package com.fancy2110.app.qianlier.vpn.tcpip

import com.fancy2110.app.qianlier.vpn.util.ByteBufferPool.acquire
import java.net.InetSocketAddress

object IpUtil {
    fun buildUdpPacket(source: InetSocketAddress, dest: InetSocketAddress, ipId: Int): UdpPacket {
        //int ipId=0;
        val ipFlag = 0x40
        val ipOff = 0
        val ip4Header = IP4Header(
            version = 4,
            IHL = 5,
            destinationAddress = dest.address,
            sourceAddress = source.address,
            headerLength = 20,
            headerChecksum = 0,
            identificationAndFlagsAndFragmentOffset = ipId shl 16 or (ipFlag shl 8) or ipOff,
            optionsAndPadding = 0,
            protocolNum = 17,
            totalLength = 60,
            typeOfService = 0,
            TTL = 64
        )

        val byteBuffer = acquire()
        byteBuffer.flip()
        return UdpPacket(
            ipHeader = ip4Header,
            sourcePort = source.port,
            destinationPort = dest.port,
            length = 0,
            backingBuffer = byteBuffer
        )
    }

    fun buildTcpPacket(
        source: InetSocketAddress,
        dest: InetSocketAddress,
        flag: Byte,
        ack: Long,
        seq: Long,
        ipId: Int
    ): TcpPacket {

        //int ipId=0;
        val ipFlag = 0x40
        val ipOff = 0
        val ip4Header = IP4Header(
            version = 4,
            IHL = 5,
            destinationAddress = dest.address,
            headerChecksum = 0,
            headerLength = 20,
            identificationAndFlagsAndFragmentOffset = ipId shl 16 or (ipFlag shl 8) or ipOff,
            optionsAndPadding = 0,
            protocolNum = 6,
            sourceAddress = source.address,
            totalLength = 60,
            typeOfService = 0,
            TTL = 64
        )


        val byteBuffer = acquire()
        byteBuffer.flip()
        return TcpPacket(
            ipHeader = ip4Header,
            acknowledgementNumber = ack,
            checksum = 0,
            dataOffsetAndReserved = -96,
            destinationPort = dest.port,
            flags = flag,
            headerLength = 40,
            optionsAndPadding = null,
            sequenceNumber = seq,
            sourcePort = source.port,
            urgentPointer = 0,
            window = 65535,
            backingBuffer = byteBuffer
        )
    }
}
