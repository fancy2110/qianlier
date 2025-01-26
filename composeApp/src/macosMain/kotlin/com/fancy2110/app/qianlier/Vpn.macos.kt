package com.fancy2110.app.qianlier
import kotlinx.cinterop.ExperimentalForeignApi
import platform.NetworkExtension.NEVPNIKEAuthenticationMethodSharedSecret
import platform.NetworkExtension.NEVPNManager
import platform.NetworkExtension.NEVPNProtocolIKEv2


class MacVpn : Vpn {
    private val vpnManager = NEVPNManager.sharedManager()
    @OptIn(ExperimentalForeignApi::class)
    override fun connect(): Boolean {
        return try {
            // 配置 VPN 协议，这里以 IKEv2 为例
            val protocol = NEVPNProtocolIKEv2()
            protocol.serverAddress = "10.0.0.2"
            protocol.authenticationMethod = NEVPNIKEAuthenticationMethodSharedSecret
            // 设置其他必要的配置参数

            vpnManager.protocolConfiguration = protocol
            vpnManager.enabled = true

            vpnManager.loadFromPreferencesWithCompletionHandler { error ->
                if (error == null) {
                    vpnManager.connection.startVPNTunnelWithOptions(null, null)
                }
            }
            true
        } catch (e: Exception) {
            e.printStackTrace()
            false
        }
    }
}

class MaxVpnFactory : VpnFactory {

    override fun create(): Vpn = MacVpn()
}

actual fun vpnFactory(): VpnFactory = MaxVpnFactory()