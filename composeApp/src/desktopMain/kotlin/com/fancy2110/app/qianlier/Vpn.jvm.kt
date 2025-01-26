package com.fancy2110.app.qianlier

class MacVpn : Vpn {
    override fun connect(): Boolean {
        TODO("Not yet implemented")
    }

    override fun disconnect(): Boolean {
        TODO("Not yet implemented")
    }
}

class MaxVpnFactory : VpnFactory {

    override fun create(): Vpn = MacVpn()
}

actual fun vpnFactory(): VpnFactory = MaxVpnFactory()