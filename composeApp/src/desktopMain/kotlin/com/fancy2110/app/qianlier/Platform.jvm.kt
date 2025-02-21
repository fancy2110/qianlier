package com.fancy2110.app.qianlier

import com.fancy2110.app.qianlier.logger.Loggable

class JVMPlatform : Platform, Loggable {
    override val name: String = "Java ${System.getProperty("java.version")}"
    override val code: Int = 1
    override var vpnFactory: VpnFactory? = null
    override fun logger(): Loggable = this

    override fun v(tag: String, throwable: Throwable?, msg: (() -> String)?) {
        println("level:v tag:$tag, message:${msg?.invoke()}, throwable:$throwable\n")
    }

    override fun d(tag: String, throwable: Throwable?, msg: (() -> String)?) {
        println("level:d tag:$tag, message:${msg?.invoke()}, throwable:$throwable\n")
    }

    override fun i(tag: String, throwable: Throwable?, msg: (() -> String)?) {
        println("level:i tag:$tag, message:${msg?.invoke()}, throwable:$throwable\n")
    }

    override fun w(tag: String, throwable: Throwable?, msg: (() -> String)?) {
        println("level:w tag:$tag, message:${msg?.invoke()}, throwable:$throwable\n")
    }

    override fun e(tag: String, throwable: Throwable?, msg: (() -> String)?) {
        println("level:e tag:$tag, message:${msg?.invoke()}, throwable:$throwable\n")
    }
}

actual fun getPlatform(): Platform = JVMPlatform()

