package com.fancy2110.app.qianlier

interface Vpn {
    fun connect(): Boolean
}

interface VpnFactory {

    fun create(): Vpn
}

expect fun vpnFactory(): VpnFactory