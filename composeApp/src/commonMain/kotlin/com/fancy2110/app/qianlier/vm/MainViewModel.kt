package com.fancy2110.app.qianlier.vm

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.fancy2110.app.qianlier.logger.Logger
import io.ktor.client.HttpClient
import io.ktor.client.engine.cio.CIO
import io.ktor.client.request.get
import io.ktor.client.statement.HttpResponse
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

class MainViewModel : ViewModel() {
    companion object {
        private const val TAG = "VPN-Main"
    }

    private var isOk = false

    fun startTestRequest() {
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

    fun stopRequest() {
        isOk = false
    }
}