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
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import com.nirapad.field.R
import com.nirapad.field.app.Session
import com.nirapad.field.app.SessionStore
import com.nirapad.field.net.ApiClient
import com.nirapad.field.net.LoginBody
import kotlinx.coroutines.launch

/** Outcome of a sign-in attempt, reported to the root so it can change screen. */
sealed class LoginOutcome {
    object SignedIn : LoginOutcome()
    object NeedsMfa : LoginOutcome()
    data class Failed(val messageRes: Int) : LoginOutcome()
}

@Composable
fun LoginScreen(onOutcome: (LoginOutcome) -> Unit) {
    val scope = rememberCoroutineScope()
    var username by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val failedText = stringResource(R.string.sign_in_failed)
    val enrolmentText = stringResource(R.string.enrolment_required)

    Column(
        modifier = Modifier.fillMaxSize().padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(stringResource(R.string.login_title))
        Text(stringResource(R.string.shadow_banner))
        OutlinedTextField(
            value = username,
            onValueChange = { username = it },
            label = { Text(stringResource(R.string.username)) },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
        )
        OutlinedTextField(
            value = password,
            onValueChange = { password = it },
            label = { Text(stringResource(R.string.password)) },
            visualTransformation = PasswordVisualTransformation(),
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
        )
        error?.let { Text(it) }
        Button(
            enabled = !busy && username.isNotBlank() && password.isNotBlank(),
            onClick = {
                busy = true
                error = null
                scope.launch {
                    val outcome = try {
                        val response = ApiClient.auth.login(LoginBody(username.trim(), password))
                        val body = response.body()
                        when {
                            response.isSuccessful && body?.token != null -> {
                                SessionStore.session = Session(
                                    token = body.token,
                                    csrfToken = body.csrfToken,
                                    accountId = body.accountId,
                                    roles = body.roles,
                                )
                                LoginOutcome.SignedIn
                            }
                            response.isSuccessful && body?.status == "mfa_required" -> LoginOutcome.NeedsMfa
                            response.isSuccessful && body?.status == "enrolment_required" ->
                                LoginOutcome.Failed(-1)
                            else -> LoginOutcome.Failed(-2)
                        }
                    } catch (e: Exception) {
                        LoginOutcome.Failed(-2)
                    }
                    busy = false
                    when (outcome) {
                        is LoginOutcome.Failed -> error = if (outcome.messageRes == -1) enrolmentText else failedText
                        else -> onOutcome(outcome)
                    }
                }
            },
        ) { Text(stringResource(R.string.sign_in)) }
    }
}
