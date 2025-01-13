package com.fancy2110.app.qianlier

import android.content.Intent
import android.net.VpnService
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.ActivityResultLauncher
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.ui.tooling.preview.Preview
import com.fancy2110.app.qianlier.vpn.LocalVPNService
import java.lang.ref.WeakReference
import java.util.concurrent.atomic.AtomicLong

class MainActivity : ComponentActivity() {

    companion object {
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
        context = WeakReference(this)
        setContent {
            App()
        }
        startVpnLauncher
    }

    override fun onDestroy() {
        super.onDestroy()
        context.clear()
    }

    fun startVpn(): Boolean {


        val vpnIntent = VpnService.prepare(this)
        if (vpnIntent != null) {
            startVpnLauncher.launch(vpnIntent)
        } else {
            startService(Intent(this, LocalVPNService::class.java))
        }
        return true
    }
}

@Preview
@Composable
fun AppAndroidPreview() {
    App()
}