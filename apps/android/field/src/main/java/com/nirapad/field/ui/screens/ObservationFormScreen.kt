package com.nirapad.field.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.nirapad.field.R
import com.nirapad.field.app.AppGraph
import kotlinx.coroutines.launch

/** Validation result for the water-level form. Pure, so it can be unit tested. */
sealed class ObservationCheck {
    data class Valid(val unitId: Long, val levelM: Double, val note: String) : ObservationCheck()
    data class Invalid(val messageRes: Int) : ObservationCheck()
}

fun checkObservation(unitText: String, levelText: String, note: String): ObservationCheck {
    val unit = unitText.trim().toLongOrNull()?.takeIf { it > 0 }
        ?: return ObservationCheck.Invalid(R.string.unit_required)
    val level = levelText.trim().toDoubleOrNull()
        ?: return ObservationCheck.Invalid(R.string.number_required)
    if (level < 0.0 || level > 200.0) return ObservationCheck.Invalid(R.string.out_of_range)
    return ObservationCheck.Valid(unit, level, note.trim())
}

@Composable
fun ObservationFormScreen(onDone: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var unit by remember { mutableStateOf("") }
    var level by remember { mutableStateOf("") }
    var note by remember { mutableStateOf("") }
    var message by remember { mutableStateOf<String?>(null) }
    var saved by remember { mutableStateOf(false) }

    Column(
        modifier = Modifier.fillMaxSize().padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(stringResource(R.string.observation_title))
        OutlinedTextField(
            value = unit,
            onValueChange = { unit = it },
            label = { Text(stringResource(R.string.unit_id)) },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
        )
        OutlinedTextField(
            value = level,
            onValueChange = { level = it },
            label = { Text(stringResource(R.string.water_level_m)) },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
        )
        OutlinedTextField(
            value = note,
            onValueChange = { note = it },
            label = { Text(stringResource(R.string.note)) },
            modifier = Modifier.fillMaxWidth(),
        )
        message?.let { Text(it) }
        Button(onClick = {
            when (val check = checkObservation(unit, level, note)) {
                is ObservationCheck.Invalid -> message = context.getString(check.messageRes)
                is ObservationCheck.Valid -> {
                    scope.launch {
                        val fields = mutableMapOf("level_m" to check.levelM.toString())
                        if (check.note.isNotEmpty()) fields["note"] = check.note
                        AppGraph.observations(context).record(
                            unitId = check.unitId,
                            observedAtUnix = System.currentTimeMillis() / 1000,
                            fields = fields,
                        )
                        saved = true
                        message = context.getString(R.string.saved_locally)
                    }
                }
            }
        }) { Text(stringResource(R.string.save)) }
        if (saved) Button(onClick = onDone) { Text(stringResource(R.string.back)) }
    }
}
