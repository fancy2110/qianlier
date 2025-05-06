package com.fancy2110.app.qianlier

import androidx.compose.runtime.Composable
import androidx.compose.ui.window.Window
import androidx.compose.ui.window.application
import com.fancy2110.app.qianlier.vm.ToolbarViewModel
import org.jetbrains.compose.ui.tooling.preview.Preview

fun main() = application {
    Window(
        onCloseRequest = ::exitApplication,
        title = "Qianlier",
    ) {
        App()
    }
}