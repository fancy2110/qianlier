package com.fancy2110.app.qianlier.vpn.tcpip

enum class TCBStatus {
    SYN_SENT,
    SYN_RECEIVED,
    ESTABLISHED,
    CLOSE_WAIT,
    LAST_ACK,

    //new
    CLOSED,
}
