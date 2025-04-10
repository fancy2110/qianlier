package com.fancy2110.app.qianlier.vpn.tcpip

import java.nio.ByteBuffer
import java.util.concurrent.atomic.AtomicInteger
import java.lang.StringBuilder


sealed class Packet(val ip4Header: IP4Header, val backingBuffer: ByteBuffer) {
    companion object {
        const val IP4_HEADER_SIZE: Int = 20
        const val TCP_HEADER_SIZE: Int = 20
        const val UDP_HEADER_SIZE: Int = 8


        private val globalPackId = AtomicInteger()
    }

    var packId: Int = globalPackId.addAndGet(1)

    open fun fillHeader(buffer: ByteBuffer) {
        buffer.position(0)
        ip4Header.fillHeader(buffer)
    }

    //    private fun updateIP4Checksum() {
//        val buffer = backingBuffer!!.duplicate()
//        buffer.position(0)
//
//        // Clear previous checksum
//        buffer.putShort(10, 0.toShort())
//
//        var ipLength = ip4Header!!.headerLength
//        var sum = 0
//        while (ipLength > 0) {
//            sum += BitUtils.getUnsignedShort(buffer.getShort())
//            ipLength -= 2
//        }
//        while (sum shr 16 > 0) sum = (sum and 0xFFFF) + (sum shr 16)
//
//        sum = sum.inv()
//        ip4Header!!.headerChecksum = sum
//        backingBuffer!!.putShort(10, sum.toShort())
//    }

    abstract fun contentString(stringBuilder: StringBuilder)

    override fun toString(): String {
        val sb = StringBuilder("Packet{")
        sb.append("ip4Header=").append(ip4Header)
        contentString(sb)
        sb.append(", payloadSize=").append(backingBuffer.limit() - backingBuffer.position())
        sb.append('}')
        return sb.toString()
    }

}

class TcpPacket(
    ipHeader: IP4Header,
    var sourcePort: Int = 0,
    var destinationPort: Int = 0,
    var sequenceNumber: Long = 0,
    var acknowledgementNumber: Long = 0,
    var dataOffsetAndReserved: Byte = 0,
    var headerLength: Int = 0,
    var flags: Byte = 0,
    var window: Int = 0,
    var checksum: Int = 0,
    var urgentPointer: Int = 0,
    var optionsAndPadding: ByteArray? = null,
    backingBuffer: ByteBuffer
) : Packet(ipHeader, backingBuffer) {
    val isFIN: Boolean
        get() = (flags.toInt() and FIN) == FIN

    val isSYN: Boolean
        get() = (flags.toInt() and SYN) == SYN


    val isRST: Boolean
        get() = (flags.toInt() and RST) == RST

    val isPSH: Boolean
        get() = (flags.toInt() and PSH) == PSH

    val isACK: Boolean
        get() = (flags.toInt() and ACK) == ACK

    val isURG: Boolean
        get() = (flags.toInt() and URG) == URG

    fun updateTCPBuffer(
        buffer: ByteBuffer,
        flags: Byte,
        sequenceNum: Long,
        ackNum: Long,
        payloadSize: Int
    ) {
//        buffer.position(0)
//        fillHeader(buffer)
//        backingBuffer = buffer
//
//        tcpHeader!!.flags = flags
//        backingBuffer!!.put(IP4_HEADER_SIZE + 13, flags)
//
//        tcpHeader!!.sequenceNumber = sequenceNum
//        backingBuffer!!.putInt(IP4_HEADER_SIZE + 4, sequenceNum.toInt())
//
//        tcpHeader!!.acknowledgementNumber = ackNum
//        backingBuffer!!.putInt(IP4_HEADER_SIZE + 8, ackNum.toInt())
//
//        // Reset header size, since we don't need options
//        val dataOffset = (TCP_HEADER_SIZE shl 2).toByte()
//        tcpHeader!!.dataOffsetAndReserved = dataOffset
//        backingBuffer!!.put(IP4_HEADER_SIZE + 12, dataOffset)
//
//        updateTCPChecksum(payloadSize)
//
//        val ip4TotalLength = IP4_HEADER_SIZE + TCP_HEADER_SIZE + payloadSize
//        backingBuffer!!.putShort(2, ip4TotalLength.toShort())
//        ip4Header!!.totalLength = ip4TotalLength
//
//        updateIP4Checksum()
    }

    //    private fun updateTCPChecksum(payloadSize: Int) {
//        var sum = 0
//        var tcpLength = TCP_HEADER_SIZE + payloadSize
//
//        // Calculate pseudo-header checksum
//        var buffer = ByteBuffer.wrap(ip4Header!!.sourceAddress!!.address)
//        sum =
//            BitUtils.getUnsignedShort(buffer.getShort()) + BitUtils.getUnsignedShort(buffer.getShort())
//
//        buffer = ByteBuffer.wrap(ip4Header!!.destinationAddress!!.address)
//        sum += BitUtils.getUnsignedShort(buffer.getShort()) + BitUtils.getUnsignedShort(buffer.getShort())
//
//        sum += IP4Header.TransportProtocol.TCP.number + tcpLength
//
//        buffer = backingBuffer!!.duplicate()
//        // Clear previous checksum
//        buffer.putShort(IP4_HEADER_SIZE + 16, 0.toShort())
//
//        // Calculate TCP segment checksum
//        buffer.position(IP4_HEADER_SIZE)
//        while (tcpLength > 1) {
//            sum += BitUtils.getUnsignedShort(buffer.getShort())
//            tcpLength -= 2
//        }
//        if (tcpLength > 0) sum += BitUtils.getUnsignedByte(buffer.get()).toInt() shl 8
//
//        while (sum shr 16 > 0) sum = (sum and 0xFFFF) + (sum shr 16)
//
//        sum = sum.inv()
//        tcpHeader!!.checksum = sum
//        backingBuffer!!.putShort(IP4_HEADER_SIZE + 16, sum.toShort())
//    }

    override fun fillHeader(buffer: ByteBuffer) {
        super.fillHeader(buffer)
        buffer.putShort(sourcePort.toShort())
        buffer.putShort(destinationPort.toShort())

        buffer.putInt(sequenceNumber.toInt())
        buffer.putInt(acknowledgementNumber.toInt())

        buffer.put(dataOffsetAndReserved)
        buffer.put(flags)
        buffer.putShort(window.toShort())

        buffer.putShort(checksum.toShort())
        buffer.putShort(urgentPointer.toShort())
    }

    fun printSimple(): String {
        val sb = StringBuilder("")
        if (isFIN) sb.append("FIN ")
        if (isSYN) sb.append("SYN ")
        if (isRST) sb.append("RST ")
        if (isPSH) sb.append("PSH ")
        if (isACK) sb.append("ACK ")
        if (isURG) sb.append("URG ")
        sb.append("seq $sequenceNumber ")
        sb.append("ack $acknowledgementNumber ")
        return sb.toString()
    }

    override fun contentString(sb: StringBuilder) {
        sb.append("TCPHeader{")
        sb.append("sourcePort=").append(sourcePort)
        sb.append(", destinationPort=").append(destinationPort)
        sb.append(", sequenceNumber=").append(sequenceNumber)
        sb.append(", acknowledgementNumber=").append(acknowledgementNumber)
        sb.append(", headerLength=").append(headerLength)
        sb.append(", window=").append(window)
        sb.append(", checksum=").append(checksum)
        sb.append(", flags=")
        if (isFIN) sb.append(" FIN")
        if (isSYN) sb.append(" SYN")
        if (isRST) sb.append(" RST")
        if (isPSH) sb.append(" PSH")
        if (isACK) sb.append(" ACK")
        if (isURG) sb.append(" URG")
        sb.append('}')
    }

    companion object {
        const val FIN: Int = 0x01
        const val SYN: Int = 0x02
        const val RST: Int = 0x04
        const val PSH: Int = 0x08
        const val ACK: Int = 0x10
        const val URG: Int = 0x20

        fun flagToString(flags: Byte): String {
            val sb = StringBuilder("")
            if ((flags.toInt() and FIN) == FIN) sb.append("FIN ")
            if ((flags.toInt() and SYN) == SYN) sb.append("SYN ")
            if ((flags.toInt() and RST) == RST) sb.append("RST ")
            if ((flags.toInt() and PSH) == PSH) sb.append("PSH ")
            if ((flags.toInt() and ACK) == ACK) sb.append("ACK ")
            if ((flags.toInt() and URG) == URG) sb.append("URG ")
            return sb.toString()
        }

        fun parse(ipHeader: IP4Header, buffer: ByteBuffer): TcpPacket {
            val sourcePort = BitUtils.getUnsignedShort(buffer.getShort())
            val destinationPort = BitUtils.getUnsignedShort(buffer.getShort())
            val sequenceNumber = BitUtils.getUnsignedInt(buffer.getInt())
            val acknowledgementNumber = BitUtils.getUnsignedInt(buffer.getInt())
            val dataOffsetAndReserved = buffer.get()
            val headerLength = (dataOffsetAndReserved.toInt() and 0xF0) shr 2
            val flags = buffer.get()
            val window = BitUtils.getUnsignedShort(buffer.getShort())
            val checksum = BitUtils.getUnsignedShort(buffer.getShort())
            val urgentPointer = BitUtils.getUnsignedShort(buffer.getShort())
            val optionsLength = headerLength - TCP_HEADER_SIZE
            if (optionsLength > 0) {
                val optionsAndPadding = ByteArray(optionsLength)
                buffer[optionsAndPadding, 0, optionsLength]
            }
            return TcpPacket(
                ipHeader,
                sourcePort,
                destinationPort,
                sequenceNumber,
                acknowledgementNumber,
                dataOffsetAndReserved,
                headerLength,
                flags,
                window,
                checksum,
                urgentPointer,
                backingBuffer = buffer
            )
        }
    }

}

class UdpPacket(
    ipHeader: IP4Header,
    var sourcePort: Int = 0,
    var destinationPort: Int = 0,
    var length: Int = 0,
    var checksum: Int = 0,
    backingBuffer: ByteBuffer
) : Packet(ipHeader, backingBuffer) {
    companion object {
        fun parse(ipHeader: IP4Header, buffer: ByteBuffer): UdpPacket {
            val sourcePort = BitUtils.getUnsignedShort(buffer.getShort())
            val destinationPort = BitUtils.getUnsignedShort(buffer.getShort())
            val length = BitUtils.getUnsignedShort(buffer.getShort())
            val checksum = BitUtils.getUnsignedShort(buffer.getShort())
            return UdpPacket(ipHeader, sourcePort, destinationPort, length, checksum, buffer)
        }
    }

    fun updateUDPBuffer(byteBuffer: ByteBuffer, dataLen: Int) {
        //        buffer.position(0)
//        fillHeader(buffer)
//        backingBuffer = buffer
//
//        val udpTotalLength = UDP_HEADER_SIZE + payloadSize
//        backingBuffer!!.putShort(IP4_HEADER_SIZE + 4, udpTotalLength.toShort())
//        udpHeader!!.length = udpTotalLength
//
//        // Disable UDP checksum validation
//        backingBuffer!!.putShort(IP4_HEADER_SIZE + 6, 0.toShort())
//        udpHeader!!.checksum = 0
//
//        val ip4TotalLength = IP4_HEADER_SIZE + udpTotalLength
//        backingBuffer!!.putShort(2, ip4TotalLength.toShort())
//        ip4Header!!.totalLength = ip4TotalLength
//
//        updateIP4Checksum()
    }


    override fun fillHeader(buffer: ByteBuffer) {
        super.fillHeader(buffer)
        buffer.putShort(sourcePort.toShort())
        buffer.putShort(destinationPort.toShort())

        buffer.putShort(length.toShort())
        buffer.putShort(checksum.toShort())
    }

    override fun contentString(sb: StringBuilder) {
        sb.append("UDPHeader{")
        sb.append("sourcePort=").append(sourcePort)
        sb.append(", destinationPort=").append(destinationPort)
        sb.append(", length=").append(length)
        sb.append(", checksum=").append(checksum)
        sb.append('}')
    }
}