package com.nirapad.field.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.nirapad.field.net.ApiClient
import com.nirapad.field.net.FieldTask
import com.nirapad.field.net.TaskActionRequest
import kotlinx.coroutines.launch

@Composable
fun TaskInboxScreen(onBack: () -> Unit) {
    val scope = rememberCoroutineScope()
    var tasks by remember { mutableStateOf<List<FieldTask>>(emptyList()) }
    var message by remember { mutableStateOf("Loading assigned work…") }
    val actingOn = remember { mutableStateListOf<Long>() }

    suspend fun refresh() {
        try {
            tasks = ApiClient.tasks.list().tasks
            message = if (tasks.isEmpty()) "No assigned work is currently available." else ""
        } catch (_: Exception) {
            message = "Assigned work could not be refreshed. The server receipt is unavailable."
        }
    }

    LaunchedEffect(Unit) { refresh() }

    Column(
        modifier = Modifier.fillMaxSize().padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text("Assigned work")
        Text(message)
        LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.weight(1f)) {
            items(tasks, key = { it.id }) { task ->
                Card(modifier = Modifier.fillMaxWidth()) {
                    Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Text(task.title)
                        Text("${task.priority} • ${task.status}")
                        if (task.instructions.isNotBlank()) Text(task.instructions)
                        if (task.status == "assigned") {
                            Button(onClick = {
                                if (task.id in actingOn) return@Button
                                actingOn.add(task.id)
                                scope.launch {
                                    try {
                                        ApiClient.tasks.action(task.id, TaskActionRequest("accept"))
                                        tasks = tasks.filterNot { it.id == task.id }
                                        refresh()
                                    } catch (_: Exception) {
                                        message = "Task acceptance was not acknowledged."
                                    } finally {
                                        actingOn.remove(task.id)
                                    }
                                }
                            }, enabled = task.id !in actingOn) { Text("Accept") }
                        }
                    }
                }
            }
        }
        Button(onClick = onBack) { Text("Back") }
    }
}
