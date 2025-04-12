package com.fancy2110.app.qianlier

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material.Button
import androidx.compose.material.MaterialTheme
import androidx.compose.material.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import com.fancy2110.app.qianlier.vm.MainViewModel
import androidx.lifecycle.viewmodel.compose.viewModel
import org.jetbrains.compose.resources.painterResource
import androidx.compose.runtime.Composable
import com.fancy2110.app.qianlier.home.Toolbar
import org.jetbrains.compose.ui.tooling.preview.Preview


import qianlier.desktopapp.generated.resources.Res
import qianlier.desktopapp.generated.resources.compose_multiplatform

@Composable
fun App(appViewModel: MainViewModel = viewModel { MainViewModel() }) {
    MaterialTheme {
        val showContent by appViewModel.showContent.collectAsState()
        Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
            Toolbar()


            Button(onClick = {
                appViewModel.connect()
            }) {
                Text("test connect")
            }

            Button(onClick = {
                appViewModel.disconnect()
            }) {
                Text("disconnect")
            }

            AnimatedVisibility(showContent) {
                val greeting = remember { Greeting().greet() }
                Column(
                    Modifier.fillMaxWidth(),
                    horizontalAlignment = Alignment.CenterHorizontally
                ) {
                    Image(painterResource(Res.drawable.compose_multiplatform), null)
                    Text("Compose: $greeting")
                }
            }
        }
    }
}

@Composable
@Preview
fun TestApp() {
    App(MainViewModel())
}
