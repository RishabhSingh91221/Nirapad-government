package com.nirapad.field.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.nirapad.field.R
import com.nirapad.field.app.AppGraph
import com.nirapad.field.app.SessionStore
import com.nirapad.field.data.OutboxEntry
import com.nirapad.field.net.ApiClient
import kotlinx.coroutines.launch

@Composable
fun DashboardScreen(
    onNewObservation: () -> Unit,
    onSyncCentre: () -> Unit,
    onSignedOut: () -> Unit,
    onMap: () -> Unit = {},
    onEvidence: () -> Unit = {},
    onOperations: () -> Unit = {},
    onSettings: () -> Unit = {},
    onTasks: () -> Unit = {},
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var pending by remember { mutableIntStateOf(0) }
    val session = SessionStore.session

    LaunchedEffect(Unit) {
        pending = AppGraph.database(context).outbox().count(OutboxEntry.STATE_PENDING)
    }

    Column(
        modifier = Modifier.fillMaxSize().padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(stringResource(R.string.dashboard_title))
        Text(stringResource(R.string.shadow_banner))
        Text("${stringResource(R.string.role_label)}: ${session?.roles?.joinToString() ?: "-"}")
        Text(stringResource(R.string.pending_count, pending))
        Button(onClick = onNewObservation) { Text(stringResource(R.string.new_observation)) }
        Button(onClick = onSyncCentre) { Text(stringResource(R.string.sync_centre)) }
        Button(onClick = onTasks) { Text("Assigned work") }
        Button(onClick = onMap) { Text("Map") }
        Button(onClick = onEvidence) { Text("Evidence photo") }
        Button(onClick = onOperations) { Text("Operations") }
        Button(onClick = onSettings) { Text("Settings") }
        Button(onClick = {
            scope.launch {
                try {
                    ApiClient.auth.logout()
                } catch (e: Exception) {
                    // Local sign-out still happens if the network is unavailable.
                }
                SessionStore.clear()
                onSignedOut()
            }
        }) { Text(stringResource(R.string.sign_out)) }
    }
}
