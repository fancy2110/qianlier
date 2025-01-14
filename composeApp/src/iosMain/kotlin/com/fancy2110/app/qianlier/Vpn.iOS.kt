package com.fancy2110.app.qianlier


class IOSVpn : Vpn {
    override fun connect(): Boolean {
        val deviceId = getDeviceId()
        TODO("Not yet implemented")
    }
}

class IOSVpnFactory : VpnFactory {

    override fun create(): Vpn = IOSVpn()
}

actual fun vpnFactory(): VpnFactory = IOSVpnFactory()