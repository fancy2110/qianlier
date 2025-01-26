package com.fancy2110.app.qianlier

import com.fancy2110.app.qianlier.logger.Logger
import kotlinx.cinterop.ExperimentalForeignApi
import platform.Foundation.NSLog
import platform.NetworkExtension.NEVPNIKEAuthenticationMethodSharedSecret
import platform.NetworkExtension.NEVPNManager
import platform.NetworkExtension.NEVPNProtocolIKEv2


class IOSVpn : Vpn {
    private val vpnManager = NEVPNManager.sharedManager()

    @OptIn(ExperimentalForeignApi::class)
    override fun connect(): Boolean {
        // 配置 VPN 协议，这里以 IKEv2 为例
        try {
            val protocol = NEVPNProtocolIKEv2()
            protocol.serverAddress = "10.0.0.2"
            protocol.authenticationMethod = NEVPNIKEAuthenticationMethodSharedSecret
            // 设置其他必要的配置参数

            vpnManager.protocolConfiguration = protocol
            vpnManager.enabled = true

            vpnManager.loadFromPreferencesWithCompletionHandler { error ->
                Logger.d("VPN") {"create vpn service failed, error:$error"}
                if (error == null) {
                    vpnManager.connection.startVPNTunnelWithOptions(null, null)
                }
            }
        } catch (e: Exception) {
            Logger.d("VPN", e) {"create vpn service failed"}
        }
        return true
    }

    override fun disconnect(): Boolean {
        TODO("Not yet implemented")
    }
}

class IOSVpnFactory : VpnFactory {

    override fun create(): Vpn = IOSVpn()
}

actual fun vpnFactory(): VpnFactory = IOSVpnFactory()