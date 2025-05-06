package com.fancy2110.app.qianlier

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.width
import androidx.compose.material.Button
import androidx.compose.material.MaterialTheme
import androidx.compose.material.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import com.fancy2110.app.qianlier.vm.ToolbarViewModel
import androidx.lifecycle.viewmodel.compose.viewModel
import org.jetbrains.compose.resources.painterResource
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.unit.dp
import com.fancy2110.app.qianlier.home.Toolbar
import org.jetbrains.compose.splitpane.ExperimentalSplitPaneApi
import org.jetbrains.compose.splitpane.HorizontalSplitPane
import org.jetbrains.compose.splitpane.VerticalSplitPane
import org.jetbrains.compose.splitpane.rememberSplitPaneState
import org.jetbrains.compose.ui.tooling.preview.Preview
import qianlier.desktopapp.generated.resources.Res
import qianlier.desktopapp.generated.resources.compose_multiplatform

@OptIn(ExperimentalSplitPaneApi::class)
@Composable
fun App(appViewModel: ToolbarViewModel = viewModel { ToolbarViewModel() }) {
    MaterialTheme {
        val showContent by appViewModel.showContent.collectAsState()
        val splitterState = rememberSplitPaneState()
        val hSplitterState = rememberSplitPaneState()
        Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
            Toolbar()

            HorizontalSplitPane(
                splitPaneState = splitterState
            ) {
                first(20.dp) {
                    Box(Modifier.background(Color.Red).fillMaxSize())
                }
                second(50.dp) {
                    VerticalSplitPane(splitPaneState = hSplitterState) {
                        first(50.dp) {
                            Box(Modifier.background(Color.Red.copy(alpha = 0.2f)).fillMaxSize())
                        }
                        second(20.dp) {
                            Box(Modifier.background(Color.Green.copy(alpha = 0.4f)).fillMaxSize())
                        }
                    }
                }
                splitter {
                    visiblePart {
                        Box(
                            Modifier
                                .width(1.dp)
                                .fillMaxHeight()
                                .background(MaterialTheme.colors.background)
                        )
                    }
                    handle {
                        Box(
                            Modifier
                                .markAsHandle()
//                                .cursorForHorizontalResize()
                                .background(SolidColor(Color.Gray), alpha = 0.50f)
                                .width(9.dp)
                                .fillMaxHeight()
                        )
                    }
                }
            }
        }
    }
}

@Composable
@Preview
fun TestApp() {
    App(ToolbarViewModel())
}
