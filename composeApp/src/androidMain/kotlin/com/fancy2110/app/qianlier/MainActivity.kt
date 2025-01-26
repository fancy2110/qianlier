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

class MainActivity : ComponentActivity() {

    companion object {
        private const val TAG = "Vpn-Main"

        var context = WeakReference<MainActivity>(null)
            private set
    }

    private val viewModel by viewModels<MainViewModel>()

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
        context = WeakReference(this)
        setContent {
            App()
        }
        startVpnLauncher
    }

    override fun onDestroy() {
        super.onDestroy()
        context.clear()
        viewModel.stopRequest()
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
            viewModel.startTestRequest()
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
}

@Preview
@Composable
fun AppAndroidPreview() {
    App()
}