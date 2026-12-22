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
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.nirapad.field.R
import com.nirapad.field.app.Session
import com.nirapad.field.app.SessionStore
import com.nirapad.field.net.ApiClient
import com.nirapad.field.net.MfaBody
import kotlinx.coroutines.launch

@Composable
fun MfaScreen(onSignedIn: () -> Unit) {
    val scope = rememberCoroutineScope()
    var code by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var failed by remember { mutableStateOf(false) }

    Column(
        modifier = Modifier.fillMaxSize().padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(stringResource(R.string.mfa_title))
        OutlinedTextField(
            value = code,
            onValueChange = { code = it.filter(Char::isDigit).take(8) },
            label = { Text(stringResource(R.string.mfa_code)) },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
        )
        if (failed) Text(stringResource(R.string.mfa_failed))
        Button(
            enabled = !busy && code.length >= 6,
            onClick = {
                busy = true
                failed = false
                scope.launch {
                    val ok = try {
                        val response = ApiClient.auth.mfa(MfaBody(code))
                        val body = response.body()
                        if (response.isSuccessful && body?.token != null) {
                            SessionStore.session = Session(
                                token = body.token,
                                csrfToken = body.csrfToken,
                                accountId = body.accountId,
                                roles = body.roles,
                            )
                            true
                        } else {
                            false
                        }
                    } catch (e: Exception) {
                        false
                    }
                    busy = false
                    if (ok) onSignedIn() else failed = true
                }
            },
        ) { Text(stringResource(R.string.verify)) }
    }
}
