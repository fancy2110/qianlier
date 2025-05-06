package com.fancy2110.app.qianlier.home

import androidx.compose.foundation.Image
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.material.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.viewmodel.compose.viewModel
import com.fancy2110.app.qianlier.logger.Logger
import com.fancy2110.app.qianlier.vm.ToolbarViewModel
import org.jetbrains.compose.resources.painterResource
import org.jetbrains.compose.resources.stringResource
import org.jetbrains.compose.ui.tooling.preview.Preview
import qianlier.desktopapp.generated.resources.Res
import qianlier.desktopapp.generated.resources.compose_multiplatform
import qianlier.desktopapp.generated.resources.contact_us
import qianlier.desktopapp.generated.resources.feedback


@Composable
@Preview
fun Toolbar(appViewModel: ToolbarViewModel = viewModel { ToolbarViewModel()} ) {
    val connectStatus by appViewModel.showContent.collectAsState()

    Logger.d("Toolbar") {"connect status:$connectStatus"}
    Row(
        Modifier.fillMaxWidth()
            .height(36.dp)
            .border(1.dp, MaterialTheme.colors.primary)
    ) {
        Image(
            painterResource(Res.drawable.compose_multiplatform), null,
            modifier = Modifier.size(36.dp).align(Alignment.CenterVertically)
        )

        Row(
            modifier = Modifier.fillMaxWidth()
                .align(Alignment.CenterVertically),
            horizontalArrangement = Arrangement.End
        ) {
            Switch(
                checked = connectStatus,
                onCheckedChange = {
                    Logger.d("Toolbar") {"on switch changed status:$connectStatus, $it"}
                    if (it) {
                        appViewModel.connect()
                    } else {
                        appViewModel.disconnect()
                    }
                },
            )
            TextButton(onClick = { }) {
                Icon(imageVector = Icons.Filled.Feedback, contentDescription = null)
                Spacer(modifier = Modifier.size(ButtonDefaults.IconSpacing))
                Text(stringResource(Res.string.feedback))
            }
            Spacer(modifier = Modifier.size(ButtonDefaults.IconSpacing))
            TextButton(onClick = { }) {
                Icon(imageVector = Icons.Default.Call, contentDescription = null)
                Spacer(modifier = Modifier.size(ButtonDefaults.IconSpacing))
                Text(stringResource(Res.string.contact_us))
            }
            Spacer(modifier = Modifier.size(ButtonDefaults.IconSpacing))
            TextButton(onClick = { }) {
                Icon(imageVector = Icons.Filled.Settings, contentDescription = null)
            }
        }
    }
}


@Composable
@Preview
fun PreviewToolbar() {
   Toolbar(ToolbarViewModel())
}