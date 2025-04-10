package com.fancy2110.app.qianlier

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.Image
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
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
import androidx.compose.ui.unit.dp
import org.jetbrains.compose.ui.tooling.preview.Preview


import qianlier.desktopapp.generated.resources.Res
import qianlier.desktopapp.generated.resources.compose_multiplatform

@Composable
@Preview
fun App(appViewModel: MainViewModel = viewModel { MainViewModel() }) {
    val showContent by appViewModel.showContent.collectAsState()

    MaterialTheme {
        Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
            Row(Modifier.fillMaxWidth()
                .height(36.dp)
                .border(1.dp, MaterialTheme.colors.primary)
            ) {
                Text("Logo", modifier = Modifier.size(14.dp).align(Alignment.CenterVertically))
                Text("Logo1")
                Text("Logo3")
            }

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
