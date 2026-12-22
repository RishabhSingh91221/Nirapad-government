package com.nirapad.citizen.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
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
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import com.nirapad.citizen.R
import com.nirapad.citizen.app.CitizenSession
import com.nirapad.citizen.app.CitizenSessionStore
import com.nirapad.citizen.guides.GuideRepository
import com.nirapad.citizen.guides.GuideVerifier
import com.nirapad.citizen.net.CitizenApiClient
import com.nirapad.citizen.net.CitizenLogin
import com.nirapad.citizen.net.SubmitRecommendation
import kotlinx.coroutines.launch
import java.time.LocalDate

/** Shared layout for every citizen screen: a padded column with spacing. */
@Composable
private fun Page(content: @Composable () -> Unit) {
    Column(
        modifier = Modifier.fillMaxSize().padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
        content = { content() },
    )
}

@Composable
fun CitizenLoginScreen(onSignedIn: () -> Unit) {
    val scope = rememberCoroutineScope()
    var username by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var failed by remember { mutableStateOf(false) }
    val failedText = stringResource(R.string.sign_in_failed)

    Page {
        OutlinedTextField(
            value = username, onValueChange = { username = it },
            label = { Text(stringResource(R.string.username)) },
            modifier = Modifier.fillMaxWidth(), singleLine = true,
        )
        OutlinedTextField(
            value = password, onValueChange = { password = it },
            label = { Text(stringResource(R.string.password)) },
            visualTransformation = PasswordVisualTransformation(),
            modifier = Modifier.fillMaxWidth(), singleLine = true,
        )
        if (failed) Text(failedText)
        Button(onClick = {
            scope.launch {
                failed = false
                val ok = try {
                    val response = CitizenApiClient.api.login(CitizenLogin(username.trim(), password))
                    val body = response.body()
                    if (response.isSuccessful && body?.token != null) {
                        CitizenSessionStore.session = CitizenSession(body.token, body.csrfToken, body.accountId)
                        true
                    } else false
                } catch (e: Exception) {
                    false
                }
                if (ok) onSignedIn() else failed = true
            }
        }) { Text(stringResource(R.string.sign_in)) }
    }
}

@Composable
fun CitizenHomeScreen(
    onReport: () -> Unit,
    onMyReports: () -> Unit,
    onGuides: () -> Unit,
    onEmergency: () -> Unit,
    onPrivacy: () -> Unit,
) {
    Page {
        Text(stringResource(R.string.home_title))
        Text(stringResource(R.string.advisory_note))
        Button(onClick = onReport) { Text(stringResource(R.string.report_issue)) }
        Button(onClick = onMyReports) { Text(stringResource(R.string.my_reports)) }
        Button(onClick = onGuides) { Text(stringResource(R.string.guides)) }
        Button(onClick = onEmergency) { Text(stringResource(R.string.emergency)) }
        Button(onClick = onPrivacy) { Text(stringResource(R.string.privacy)) }
    }
}

/** Pure check for the report form, so it can be unit tested without a device. */
sealed class ReportCheck {
    data class Valid(val unitId: Long, val category: String, val body: String) : ReportCheck()
    data class Invalid(val messageRes: Int) : ReportCheck()
}

fun checkReport(unitText: String, category: String, body: String): ReportCheck {
    val unit = unitText.trim().toLongOrNull()?.takeIf { it > 0 }
        ?: return ReportCheck.Invalid(R.string.unit_required)
    val text = body.trim()
    if (text.length < 10) return ReportCheck.Invalid(R.string.text_required)
    return ReportCheck.Valid(unit, category, text)
}

/** Days since 1970-01-01, as the server expects in `day`. */
fun todayEpochDay(): Int = LocalDate.now().toEpochDay().toInt()

@Composable
fun ReportFormScreen(onDone: () -> Unit) {
    val scope = rememberCoroutineScope()
    var unit by remember { mutableStateOf("") }
    var category by remember { mutableStateOf("waterlogging") }
    var body by remember { mutableStateOf("") }
    var message by remember { mutableStateOf<String?>(null) }
    val context = LocalContext.current

    Page {
        OutlinedTextField(
            value = unit, onValueChange = { unit = it },
            label = { Text(stringResource(R.string.unit_id)) },
            modifier = Modifier.fillMaxWidth(), singleLine = true,
        )
        OutlinedTextField(
            value = category, onValueChange = { category = it },
            label = { Text(stringResource(R.string.category)) },
            modifier = Modifier.fillMaxWidth(), singleLine = true,
        )
        OutlinedTextField(
            value = body, onValueChange = { body = it },
            label = { Text(stringResource(R.string.description)) },
            modifier = Modifier.fillMaxWidth(),
        )
        message?.let { Text(it) }
        Button(onClick = {
            when (val check = checkReport(unit, category, body)) {
                is ReportCheck.Invalid -> message = context.getString(check.messageRes)
                is ReportCheck.Valid -> scope.launch {
                    val response = CitizenApiClient.api.submit(
                        SubmitRecommendation(check.unitId, check.category, check.body, todayEpochDay())
                    )
                    message = if (response.isSuccessful) context.getString(R.string.submitted)
                    else context.getString(R.string.submit_failed)
                    if (response.isSuccessful) onDone()
                }
            }
        }) { Text(stringResource(R.string.submit)) }
        Button(onClick = onDone) { Text(stringResource(R.string.back)) }
    }
}

@Composable
fun GuideListScreen(repository: GuideRepository, onBack: () -> Unit) {
    val guides = remember { repository.load(listOf("flood-preparedness", "landslide-preparedness")) }
    Page {
        Text(stringResource(R.string.guides))
        guides.forEach { result ->
            result.fold(
                onSuccess = { Text("${it.titleEn} / ${it.titleHi}") },
                onFailure = { Text(stringResource(R.string.guide_unverified)) },
            )
        }
        Button(onClick = onBack) { Text(stringResource(R.string.back)) }
    }
}

@Composable
fun EmergencyScreen(onBack: () -> Unit) {
    Page {
        Text(stringResource(R.string.emergency))
        Text("Police, fire, and ambulance: 112")
        Text("Disaster helpline: confirm the current number with your district office before publishing.")
        Button(onClick = onBack) { Text(stringResource(R.string.back)) }
    }
}

@Composable
fun PrivacyScreen(onBack: () -> Unit) {
    Page {
        Text(stringResource(R.string.privacy))
        Text(stringResource(R.string.privacy_text))
        Button(onClick = onBack) { Text(stringResource(R.string.back)) }
    }
}

@Composable
fun MyReportsScreen(onBack: () -> Unit) {
    var lines by remember { mutableStateOf(listOf<String>()) }
    val scope = rememberCoroutineScope()
    Page {
        Text(stringResource(R.string.my_reports))
        Button(onClick = {
            scope.launch {
                val response = CitizenApiClient.api.mine()
                lines = response.body()?.map { r ->
                    "${r.category} · unit ${r.unitId} · ${r.decision ?: "pending"}"
                } ?: emptyList()
            }
        }) { Text("Refresh") }
        lines.forEach { Text(it) }
        Button(onClick = onBack) { Text(stringResource(R.string.back)) }
    }
}
