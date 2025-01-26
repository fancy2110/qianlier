package com.fancy2110.app.qianlier

interface Vpn {
    fun connect(): Boolean

    fun disconnect(): Boolean
}

interface VpnFactory {

    fun create(): Vpn
}

expect fun vpnFactory(): VpnFactory