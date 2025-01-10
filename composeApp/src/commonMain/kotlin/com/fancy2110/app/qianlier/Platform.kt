package com.fancy2110.app.qianlier

interface Platform {
    val name: String
}

expect fun getPlatform(): Platform