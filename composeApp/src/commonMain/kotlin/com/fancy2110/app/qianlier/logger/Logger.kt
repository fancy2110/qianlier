package com.fancy2110.app.qianlier.logger

import com.fancy2110.app.qianlier.getPlatform


interface Loggable {
    fun v(tag: String, throwable: Throwable? = null, msg: (() -> String)? = null)
    fun d(tag: String, throwable: Throwable? = null, msg: (() -> String)? = null)
    fun i(tag: String, throwable: Throwable? = null, msg: (() -> String)? = null)
    fun w(tag: String, throwable: Throwable? = null, msg: (() -> String)? = null)
    fun e(tag: String, throwable: Throwable? = null, msg: (() -> String)? = null)
}


/**
 * global logger service
 * */
object Logger: Loggable {

    private val delegate: Loggable by lazy {
        val platform = getPlatform()
        platform.logger()
    }

    override fun v(tag: String, throwable: Throwable?, msg: (() -> String)?) {
        delegate.v(tag, throwable, msg)
    }

    override fun d(tag: String, throwable: Throwable?, msg: (() -> String)?) {
        delegate.d(tag, throwable, msg)
    }

    override fun i(tag: String, throwable: Throwable?, msg: (() -> String)?) {
        delegate.i(tag, throwable, msg)
    }

    override fun w(tag: String, throwable: Throwable?, msg: (() -> String)?) {
        delegate.w(tag, throwable, msg)
    }

    override fun e(tag: String, throwable: Throwable?, msg: (() -> String)?) {
        delegate.e(tag, throwable, msg)
    }
}