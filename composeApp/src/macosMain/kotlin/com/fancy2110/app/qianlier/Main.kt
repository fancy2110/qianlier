package com.fancy2110.app.qianlier

import androidx.compose.foundation.layout.Column
import androidx.compose.material.Button
import androidx.compose.material.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.window.Window

fun main() = application {
    Window(
        onCloseRequest = ::exitApplication,
        title = "Qianlier",
    ) {
        App()
    }
}