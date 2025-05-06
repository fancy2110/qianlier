package com.fancy2110.app.qianlier.vm

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.fancy2110.app.qianlier.getPlatform
import com.fancy2110.app.qianlier.logger.Logger
import io.ktor.client.HttpClient
import io.ktor.client.engine.cio.CIO
import io.ktor.client.request.get
import io.ktor.client.statement.HttpResponse
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

class ToolbarViewModel : ViewModel() {
    companion object Companion {
        private const val TAG = "VPN-Application"
    }

    private val _showContent = MutableStateFlow(false)
    var showContent: StateFlow<Boolean> = _showContent


    private var isOk = false
    private val vpn by lazy {
        getPlatform().vpnFactory?.create()
    }

    private fun startTestRequest() {
        isOk = true
        viewModelScope.launch {
            val client = HttpClient(CIO)
            while (isOk) {
                doRequest(client)
                delay(10000)
            }
            client.close()
        }
    }

    private suspend fun doRequest(client: HttpClient) {
        try {
            val response: HttpResponse = client.get("https://www.baidu.com/")
            Logger.d(TAG) { "request status:${response.status}" }
        } catch (e: Exception) {
            Logger.w(TAG, e) { "request failed" }
        }
    }

    private fun stopRequest() {
        isOk = false
    }

    fun connect() {
        val factory = getPlatform().vpnFactory
        val connected = vpn?.connect() ?: false
        Logger.d(TAG) {"start connect, factory:$factory, vpn:$vpn, result:$connected "}
        if (connected) {
            startTestRequest()
        }
        _showContent.value = true
    }

    fun disconnect() {
        vpn?.disconnect()
        Logger.d(TAG) {"disconnect"}
        stopRequest()
        _showContent.value = false
    }
}