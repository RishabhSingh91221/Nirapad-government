package com.nirapad.field.ops

import android.view.WindowManager
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import com.nirapad.field.app.SessionStore
import com.nirapad.field.net.ApiClient
import kotlinx.coroutines.launch

/** Roles allowed into the operations module. Server policy is the real gate; this only hides the UI. */
private val operationsRoles = setOf("alert_approver", "data_steward", "model_steward", "admin")

fun canOperate(roles: List<String>): Boolean = roles.any { it in operationsRoles }

/**
 * Shadow-alert review for operations accounts. Approval here never dispatches anything: Phase 0
 * has no dispatch path. FLAG_SECURE blocks screenshots and the recent-apps preview.
 */
@Composable
fun OperationsScreen(onBack: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val roles = SessionStore.session?.roles ?: emptyList()

    DisposableEffect(Unit) {
        val window = (context as? android.app.Activity)?.window
        window?.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        onDispose { window?.clearFlags(WindowManager.LayoutParams.FLAG_SECURE) }
    }

    var alertId by remember { mutableStateOf("") }
    var reason by remember { mutableStateOf("") }
    var result by remember { mutableStateOf<String?>(null) }

    Column(
        modifier = Modifier.fillMaxSize().padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text("Operations")
        if (!canOperate(roles)) {
            Text("Operations screens need an operations role.")
            Button(onClick = onBack) { Text("Back") }
            return@Column
        }
        Text("Shadow alerts: approval records a decision only. Nothing is sent.")
        OutlinedTextField(
            value = alertId,
            onValueChange = { alertId = it.filter(Char::isDigit) },
            label = { Text("Alert ID") },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
        )
        OutlinedTextField(
            value = reason,
            onValueChange = { reason = it },
            label = { Text("Reason") },
            modifier = Modifier.fillMaxWidth(),
        )
        result?.let { Text(it) }
        Button(
            enabled = alertId.isNotEmpty(),
            onClick = {
                val id = alertId.toLongOrNull() ?: return@Button
                scope.launch {
                    val response = ApiClient.operations.approveAlert(id, OperationBody(reason.trim()))
                    result = if (response.isSuccessful) "Recorded in shadow." else "Not recorded (${response.code()})."
                }
            },
        ) { Text("Approve in shadow") }
        Button(
            enabled = alertId.isNotEmpty() && reason.isNotBlank(),
            onClick = {
                val id = alertId.toLongOrNull() ?: return@Button
                scope.launch {
                    val response = ApiClient.operations.rejectAlert(id, OperationBody(reason.trim()))
                    result = if (response.isSuccessful) "Rejection recorded." else "Not recorded (${response.code()})."
                }
            },
        ) { Text("Reject with reason") }
        Button(onClick = onBack) { Text("Back") }
    }
}
