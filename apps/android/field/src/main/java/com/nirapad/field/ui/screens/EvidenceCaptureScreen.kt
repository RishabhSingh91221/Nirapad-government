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
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import com.nirapad.field.evidence.EvidenceFiles
import com.nirapad.field.evidence.EncryptedEvidence
import com.nirapad.field.evidence.PhotoCapture
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@Composable
fun EvidenceCaptureScreen(onDone: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var pendingCapture by remember { mutableStateOf<PhotoCapture?>(null) }
    var captured by remember { mutableStateOf<EncryptedEvidence?>(null) }
    var message by remember { mutableStateOf<String?>(null) }
    val camera = rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { ok ->
        val capture = pendingCapture
        pendingCapture = null
        if (ok && capture != null) {
            scope.launch {
                message = "Encrypting evidence…"
                try {
                    captured = withContext(Dispatchers.IO) { EvidenceFiles.encryptPhoto(context, capture) }
                    message = "Evidence encrypted and saved on this device."
                } catch (_: Exception) {
                    message = "Evidence could not be secured."
                }
            }
        } else {
            capture?.file?.delete()
        }
    }

    Column(
        modifier = Modifier.fillMaxSize().padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text("Evidence photo")
        Text("Photos are encrypted on this device and are not uploaded.")
        Button(onClick = {
            val capture = EvidenceFiles.newPhotoCapture(context)
            pendingCapture = capture
            camera.launch(capture.uri)
        }) { Text("Take photo") }
        captured?.let { evidence ->
            Text("Evidence ID: ${evidence.id}")
            Text("SHA-256: ${evidence.sha256}")
        }
        message?.let { Text(it) }
        Button(onClick = onDone) { Text("Back") }
    }
}
