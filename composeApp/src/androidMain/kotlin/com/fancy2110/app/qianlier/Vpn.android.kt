package com.fancy2110.app.qianlier


class AndroidVpn : Vpn {
    override fun connect(): Boolean {
        val activity = MainActivity.context.get() ?: return false
        return activity.startVpn()
    }
}

class AndroidVpnFactory : VpnFactory {

    override fun create(): Vpn = AndroidVpn()
}

actual fun vpnFactory(): VpnFactory = AndroidVpnFactory()