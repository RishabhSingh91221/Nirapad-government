package com.nirapad.field.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import com.nirapad.field.BuildConfig
import com.nirapad.field.app.AppGraph

@Composable
fun SettingsScreen(onBack: () -> Unit) {
    val context = LocalContext.current
    Column(
        modifier = Modifier.fillMaxSize().padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text("Settings")
        Text("App version: ${BuildConfig.VERSION_NAME}")
        Text("Device: ${AppGraph.deviceUuid(context)}")
        Text("Language follows the device setting: English or Hindi.")
        Button(onClick = onBack) { Text("Back") }
    }
}
