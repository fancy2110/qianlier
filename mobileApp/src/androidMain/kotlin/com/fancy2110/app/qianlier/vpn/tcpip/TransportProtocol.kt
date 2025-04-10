package com.fancy2110.app.qianlier.vpn.tcpip

sealed class TransportProtocol(val number: Short) {
    object Tcp : TransportProtocol(6)
    object Udp : TransportProtocol(17)
    object Other : TransportProtocol(0xFF)
    companion object {
        fun numberToEnum(type: Short): TransportProtocol {
            return when (type) {
                Tcp.number -> Tcp
                Udp.number -> Udp
                else -> Other
            }
        }
    }
}