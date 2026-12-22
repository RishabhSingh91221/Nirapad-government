package com.nirapad.field.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import com.nirapad.field.app.SessionStore
import com.nirapad.field.ui.screens.DashboardScreen
import com.nirapad.field.ui.screens.LoginOutcome
import com.nirapad.field.ui.screens.LoginScreen
import com.nirapad.field.ui.screens.MfaScreen
import com.nirapad.field.ui.screens.ObservationFormScreen
import com.nirapad.field.ui.screens.SyncCentreScreen
import com.nirapad.field.ui.screens.EvidenceCaptureScreen
import com.nirapad.field.ui.screens.MapScreen
import com.nirapad.field.ui.screens.SettingsScreen
import com.nirapad.field.ops.OperationsScreen
import com.nirapad.field.ui.screens.TaskInboxScreen

/** Screens the field app can show. Navigation is a single state value; there is no back stack. */
enum class FieldScreen { Login, Mfa, Dashboard, NewObservation, SyncCentre, Map, Settings, Evidence, Operations, Tasks }

@Composable
fun FieldApp() {
    var screen by remember {
        mutableStateOf(if (SessionStore.session == null) FieldScreen.Login else FieldScreen.Dashboard)
    }
    when (screen) {
        FieldScreen.Login -> LoginScreen { outcome ->
            screen = when (outcome) {
                LoginOutcome.SignedIn -> FieldScreen.Dashboard
                LoginOutcome.NeedsMfa -> FieldScreen.Mfa
                is LoginOutcome.Failed -> FieldScreen.Login
            }
        }
        FieldScreen.Mfa -> MfaScreen(onSignedIn = { screen = FieldScreen.Dashboard })
        FieldScreen.Dashboard -> DashboardScreen(
            onNewObservation = { screen = FieldScreen.NewObservation },
            onSyncCentre = { screen = FieldScreen.SyncCentre },
            onSignedOut = { screen = FieldScreen.Login },
            onMap = { screen = FieldScreen.Map },
            onEvidence = { screen = FieldScreen.Evidence },
            onOperations = { screen = FieldScreen.Operations },
            onSettings = { screen = FieldScreen.Settings },
            onTasks = { screen = FieldScreen.Tasks },
        )
        FieldScreen.NewObservation -> ObservationFormScreen(onDone = { screen = FieldScreen.Dashboard })
        FieldScreen.SyncCentre -> SyncCentreScreen(onBack = { screen = FieldScreen.Dashboard })
        FieldScreen.Map -> MapScreen(onBack = { screen = FieldScreen.Dashboard })
        FieldScreen.Settings -> SettingsScreen(onBack = { screen = FieldScreen.Dashboard })
        FieldScreen.Evidence -> EvidenceCaptureScreen(onDone = { screen = FieldScreen.Dashboard })
        FieldScreen.Operations -> OperationsScreen(onBack = { screen = FieldScreen.Dashboard })
        FieldScreen.Tasks -> TaskInboxScreen(onBack = { screen = FieldScreen.Dashboard })
    }
}
