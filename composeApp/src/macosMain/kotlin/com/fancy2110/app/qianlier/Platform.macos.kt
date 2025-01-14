package com.fancy2110.app.qianlier


class IOSPlatform: Platform {
    override val name: String = "macos"
}

actual fun getPlatform(): Platform = IOSPlatform()