package com.fancy2110.app.qianlier

import com.fancy2110.app.qianlier.logger.Loggable
import platform.Foundation.NSLog
import platform.UIKit.UIDevice

object IOSPlatform : Platform, Loggable {
    override val name: String =
        UIDevice.currentDevice.systemName() + "-------" + UIDevice.currentDevice.systemVersion
    override val code: Int = 1
    override fun logger(): Loggable = this
    override var vpnFactory: VpnFactory? = null
        set(value) {
            field = value
            d("vpn") {"create vpn field:$field"}
        }

    override fun v(tag: String, throwable: Throwable?, msg: (() -> String)?) {
        NSLog("level:v tag:$tag, message:${msg?.invoke()}, throwable:$throwable")
    }

    override fun d(tag: String, throwable: Throwable?, msg: (() -> String)?) {
        NSLog("level:d tag:$tag, message:${msg?.invoke()}, throwable:$throwable")
    }

    override fun i(tag: String, throwable: Throwable?, msg: (() -> String)?) {
        NSLog("level:i tag:$tag, message:${msg?.invoke()}, throwable:$throwable")
    }

    override fun w(tag: String, throwable: Throwable?, msg: (() -> String)?) {
        NSLog("level:w tag:$tag, message:${msg?.invoke()}, throwable:$throwable")
    }

    override fun e(tag: String, throwable: Throwable?, msg: (() -> String)?) {
        NSLog("level:e tag:$tag, message:${msg?.invoke()}, throwable:$throwable")
    }
}

actual fun getPlatform(): Platform = IOSPlatform