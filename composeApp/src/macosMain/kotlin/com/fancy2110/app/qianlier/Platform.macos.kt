package com.fancy2110.app.qianlier


class MacosPlatform: Platform {
    override val name: String = "macos"
    override val code: Int = 1
}

actual fun getPlatform(): Platform = MacosPlatform()