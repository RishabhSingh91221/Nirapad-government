package com.nirapad.field.ui.screens

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import com.nirapad.field.evidence.EvidenceFiles
import android.net.Uri
import java.io.File

@Composable
fun EvidenceCaptureScreen(onDone: () -> Unit) {
    val context = LocalContext.current
    var pendingUri by remember { mutableStateOf<Uri?>(null) }
    var captured by remember { mutableStateOf<Uri?>(null) }
    val camera = rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { ok ->
        if (ok) captured = pendingUri
    }

    Column(
        modifier = Modifier.fillMaxSize().padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text("Evidence photo")
        Text("Photos stay on this device until the media upload is available.")
        Button(onClick = {
            val uri = EvidenceFiles.newPhotoUri(context)
            pendingUri = uri
            camera.launch(uri)
        }) { Text("Take photo") }
        captured?.let { uri ->
            val path = uri.path
            val sha = path?.let { EvidenceFiles.sha256(File(it)) }
            Text("Photo saved on this device.")
            sha?.let { Text("SHA-256: $it") }
        }
        Button(onClick = onDone) { Text("Back") }
    }
}
