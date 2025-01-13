package com.fancy2110.app.qianlier

import androidx.compose.ui.window.Window
import androidx.compose.ui.window.application

fun main() = application {
    Window(
        onCloseRequest = ::exitApplication,
        title = "Qianlier",
    ) {
        App()
    }
}