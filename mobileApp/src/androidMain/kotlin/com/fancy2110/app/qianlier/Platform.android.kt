package com.fancy2110.app.qianlier

import android.os.Build
import android.util.Log
import com.fancy2110.app.qianlier.logger.Loggable

class AndroidPlatform : Platform, Loggable {
    override val name: String = "Android ${Build.VERSION.SDK_INT}"
    override val code: Int = 1
    override var vpnFactory: VpnFactory? = null
    override fun logger(): Loggable = this

    override fun v(tag: String, throwable: Throwable?, msg: (() -> String)?) {
        Log.v(tag, msg?.invoke(), throwable)
    }

    override fun d(tag: String, throwable: Throwable?, msg: (() -> String)?) {
        Log.d(tag, msg?.invoke(), throwable)
    }

    override fun i(tag: String, throwable: Throwable?, msg: (() -> String)?) {
        Log.i(tag, msg?.invoke(), throwable)
    }

    override fun w(tag: String, throwable: Throwable?, msg: (() -> String)?) {
        Log.w(tag, msg?.invoke(), throwable)
    }

    override fun e(tag: String, throwable: Throwable?, msg: (() -> String)?) {
        Log.e(tag, msg?.invoke(), throwable)
    }
}

actual fun getPlatform(): Platform = AndroidPlatform()