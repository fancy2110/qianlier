package com.fancy2110.app.qianlier

import com.fancy2110.app.qianlier.logger.Loggable


class MacosPlatform: Platform {
    override val name: String = "macos"
    override val code: Int = 1
    override fun logger(): Loggable = object : Loggable {
        override fun v(tag: String, throwable: Throwable?, msg: (() -> String)?) {
            println("level:v tag:$tag, message:${msg?.invoke()}, throwable:$throwable\n")
        }

        override fun d(tag: String, throwable: Throwable?, msg: (() -> String)?) {
            println("level:v tag:$tag, message:${msg?.invoke()}, throwable:$throwable\n")
        }

        override fun i(tag: String, throwable: Throwable?, msg: (() -> String)?) {
            println("level:v tag:$tag, message:${msg?.invoke()}, throwable:$throwable\n")
        }

        override fun w(tag: String, throwable: Throwable?, msg: (() -> String)?) {
            println("level:v tag:$tag, message:${msg?.invoke()}, throwable:$throwable\n")
        }

        override fun e(tag: String, throwable: Throwable?, msg: (() -> String)?) {
            println("level:v tag:$tag, message:${msg?.invoke()}, throwable:$throwable\n")
        }
    }

    override val vpnFactory: VpnFactory = MaxVpnFactory()
}

actual fun getPlatform(): Platform = MacosPlatform()