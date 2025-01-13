package com.fancy2110.app.qianlier.vpn.tcpip

import java.net.InetAddress
import java.nio.ByteBuffer
import java.lang.StringBuilder

data class IP4Header(
    val version: Byte = 0,
    val IHL: Byte = 0,
    val headerLength: Int = 0,
    val typeOfService: Short = 0,
    val totalLength: Int = 0,
    val identificationAndFlagsAndFragmentOffset: Int = 0,
    val TTL: Short = 0,
    val protocolNum: Short = 0,
    val protocol: TransportProtocol = TransportProtocol.Other,
    val headerChecksum: Int = 0,
    val sourceAddress: InetAddress,
    val destinationAddress: InetAddress,
    val optionsAndPadding: Int = 0
) {
    companion object {
        fun parse(buffer: ByteBuffer): IP4Header {
            val versionAndIHL = buffer.get()
            val ihl = (versionAndIHL.toInt() and 0x0F).toByte()
            val version = (versionAndIHL.toInt() shr 4).toByte()
            val headerLength = ihl.toInt() shl 2
            val typeOfService = BitUtils.getUnsignedByte(buffer.get())
            val totalLength = BitUtils.getUnsignedShort(buffer.getShort())
            val identificationAndFlagsAndFragmentOffset = buffer.getInt()
            val ttl = BitUtils.getUnsignedByte(buffer.get())
            val protocolNum = BitUtils.getUnsignedByte(buffer.get())
            val protocol = TransportProtocol.numberToEnum(protocolNum.toInt())
            val headerChecksum = BitUtils.getUnsignedShort(buffer.getShort())
            val addressBytes = ByteArray(4)
            buffer[addressBytes, 0, 4]
            val sourceAddress = InetAddress.getByAddress(addressBytes)

            buffer[addressBytes, 0, 4]
            val destinationAddress = InetAddress.getByAddress(addressBytes)
            return IP4Header(
                version,
                ihl,
                headerLength,
                typeOfService,
                totalLength,
                identificationAndFlagsAndFragmentOffset,
                ttl,
                protocolNum,
                protocol,
                headerChecksum,
                sourceAddress,
                destinationAddress
            )
        }
    }

    fun fillHeader(buffer: ByteBuffer) {
        buffer.put((version.toInt() shl 4 or IHL.toInt()).toByte())
        buffer.put(typeOfService.toByte())
        buffer.putShort(totalLength.toShort())

        buffer.putInt(this.identificationAndFlagsAndFragmentOffset)

        buffer.put(TTL.toByte())
        buffer.put(protocol.number.toByte())
        buffer.putShort(headerChecksum.toShort())

        buffer.put(sourceAddress.address)
        buffer.put(destinationAddress.address)
    }

    override fun toString(): String {
        val sb = StringBuilder("IP4Header{")
        sb.append("version=").append(version.toInt())
        sb.append(", IHL=").append(IHL.toInt())
        sb.append(", typeOfService=").append(typeOfService.toInt())
        sb.append(", totalLength=").append(totalLength)
        sb.append(", identificationAndFlagsAndFragmentOffset=")
            .append(identificationAndFlagsAndFragmentOffset)
        sb.append(", TTL=").append(TTL.toInt())
        sb.append(", protocol=").append(protocolNum.toInt()).append(":").append(protocol)
        sb.append(", headerChecksum=").append(headerChecksum)
        sb.append(", sourceAddress=").append(sourceAddress.hostAddress)
        sb.append(", destinationAddress=").append(destinationAddress.hostAddress)
        sb.append('}')
        return sb.toString()
    }
}