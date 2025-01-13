package com.fancy2110.app.qianlier.vpn.tcpip

object BitUtils {
    fun getUnsignedByte(value: Byte): Short {
        return (value.toInt() and 0xFF).toShort()
    }

    fun getUnsignedShort(value: Short): Int {
        return value.toInt() and 0xFFFF
    }

    fun getUnsignedInt(value: Int): Long {
        return value.toLong() and 0xFFFFFFFFL
    }
}