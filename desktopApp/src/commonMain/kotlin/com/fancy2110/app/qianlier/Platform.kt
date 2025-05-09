package com.fancy2110.app.qianlier

import com.fancy2110.app.qianlier.logger.Loggable

interface Platform {
    val name: String
    val code: Int

    /**
     * create platform deps Loggable
     * */
    fun logger(): Loggable

    val vpnFactory: VpnFactory?
}

expect fun getPlatform(): Platform