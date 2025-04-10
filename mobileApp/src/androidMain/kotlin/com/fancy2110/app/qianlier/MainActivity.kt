package com.fancy2110.app.qianlier

import android.content.Intent
import android.net.VpnService
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.runtime.Composable
import androidx.compose.ui.tooling.preview.Preview
import com.fancy2110.app.qianlier.logger.Logger
import com.fancy2110.app.qianlier.vm.MainViewModel
import com.fancy2110.app.qianlier.vpn.LocalVPNService
import java.lang.ref.WeakReference

class MainActivity : ComponentActivity(), Vpn {

    companion object {
        private const val TAG = "Vpn-Main"

        var context = WeakReference<MainActivity>(null)
            private set
    }

    private val startVpnLauncher by lazy {
        val contracts = ActivityResultContracts.StartActivityForResult()
        registerForActivityResult(contracts) {
            val resultCode = it.resultCode
            if (resultCode == RESULT_OK) {
                startService(Intent(this, LocalVPNService::class.java))
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        getPlatform().vpnFactory = object : VpnFactory {
            override fun create(): Vpn {
                return this@MainActivity
            }
        }
        setContent {
            App()
        }
    }

    override fun onDestroy() {
        super.onDestroy()
        getPlatform().vpnFactory = null
        context.clear()
    }

    fun startVpn(): Boolean {
        val vpnIntent = VpnService.prepare(this)
        if (vpnIntent != null) {
            startVpnLauncher.launch(vpnIntent)
        } else {
            val intent = Intent(this, LocalVPNService::class.java).apply {
                action = LocalVPNService.ACTION_CONNECT
            }

            val name = startService(intent)
            Logger.d(TAG) { "start vpn name:$name" }
        }
        return true
    }

    fun stopVpn(): Boolean {
        val intent = Intent(this, LocalVPNService::class.java).apply {
            action = LocalVPNService.ACTION_DISCONNECT
        }
        val name = startService(intent)
        Logger.d(TAG) { "stop vpn name:$name" }
        return true
    }

    override fun connect(): Boolean = startVpn()

    override fun disconnect(): Boolean = stopVpn()
}

@Preview
@Composable
fun AppAndroidPreview() {
    App()
}