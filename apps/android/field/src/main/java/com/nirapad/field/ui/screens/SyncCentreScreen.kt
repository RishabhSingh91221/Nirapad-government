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
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.nirapad.field.R
import com.nirapad.field.app.AppGraph
import com.nirapad.field.data.OutboxEntry
import com.nirapad.field.sync.SyncWorker

@Composable
fun SyncCentreScreen(onBack: () -> Unit) {
    val context = LocalContext.current
    var pending by remember { mutableIntStateOf(0) }
    var conflicts by remember { mutableIntStateOf(0) }
    var rejected by remember { mutableIntStateOf(0) }
    var queued by remember { mutableStateOf(false) }

    LaunchedEffect(queued) {
        val dao = AppGraph.database(context).outbox()
        pending = dao.count(OutboxEntry.STATE_PENDING)
        conflicts = dao.count(OutboxEntry.STATE_CONFLICT)
        rejected = dao.count(OutboxEntry.STATE_REJECTED)
    }

    Column(
        modifier = Modifier.fillMaxSize().padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(stringResource(R.string.sync_title))
        Text(stringResource(R.string.pending_count, pending))
        Text(stringResource(R.string.conflict_count, conflicts))
        Text(stringResource(R.string.rejected_count, rejected))
        Button(onClick = {
            SyncWorker.enqueue(context)
            queued = !queued
        }) { Text(stringResource(R.string.sync_now)) }
        if (queued) Text(stringResource(R.string.sync_queued))
        Button(onClick = onBack) { Text(stringResource(R.string.back)) }
    }
}
