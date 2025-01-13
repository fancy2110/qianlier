package com.fancy2110.app.qianlier

import platform.UIKit.UIDevice

class IOSPlatform: Platform {
    override val name: String = UIDevice.currentDevice.systemName() + "-------" + UIDevice.currentDevice.systemVersion
}

actual fun getPlatform(): Platform = IOSPlatform()