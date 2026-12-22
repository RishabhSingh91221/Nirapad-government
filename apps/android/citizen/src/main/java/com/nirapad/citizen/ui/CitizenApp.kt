package com.nirapad.citizen.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import com.nirapad.citizen.BuildConfig
import com.nirapad.citizen.app.CitizenSessionStore
import com.nirapad.citizen.ui.screens.CitizenHomeScreen
import com.nirapad.citizen.ui.screens.CitizenLoginScreen
import com.nirapad.citizen.ui.screens.EmergencyScreen
import com.nirapad.citizen.ui.screens.GuideListScreen
import com.nirapad.citizen.ui.screens.MyReportsScreen
import com.nirapad.citizen.ui.screens.PrivacyScreen
import com.nirapad.citizen.ui.screens.ReportFormScreen
import com.nirapad.citizen.guides.GuideRepository
import com.nirapad.citizen.guides.GuideVerifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.material3.Text

/** Citizen screens. Single state value for navigation; no ops, no observations, no sync. */
enum class CitizenScreen { Login, Home, Report, MyReports, Guides, Emergency, Privacy }

private const val GUIDE_PUBLIC_KEY_B64 = BuildConfig.GUIDE_PUBLIC_KEY_B64

@Composable
fun CitizenApp() {
    var screen by remember {
        mutableStateOf(if (CitizenSessionStore.session == null) CitizenScreen.Login else CitizenScreen.Home)
    }
    val context = LocalContext.current
    // A missing or invalid release key fail-closes guide verification.
    val guides = remember {
        val key = runCatching { GuideVerifier.publicKeyFromBase64(GUIDE_PUBLIC_KEY_B64) }.getOrNull()
        key?.let { GuideRepository(context, it) }
    }
    when (screen) {
        CitizenScreen.Login -> CitizenLoginScreen(onSignedIn = { screen = CitizenScreen.Home })
        CitizenScreen.Home -> CitizenHomeScreen(
            onReport = { screen = CitizenScreen.Report },
            onMyReports = { screen = CitizenScreen.MyReports },
            onGuides = { screen = CitizenScreen.Guides },
            onEmergency = { screen = CitizenScreen.Emergency },
            onPrivacy = { screen = CitizenScreen.Privacy },
        )
        CitizenScreen.Report -> ReportFormScreen(onDone = { screen = CitizenScreen.Home })
        CitizenScreen.MyReports -> MyReportsScreen(onBack = { screen = CitizenScreen.Home })
        CitizenScreen.Guides -> if (guides != null) {
            GuideListScreen(repository = guides, onBack = { screen = CitizenScreen.Home })
        } else {
            // Key missing: no guide is shown without a verifiable signature.
            Text("Guides are unavailable until the content key is configured.")
        }
        CitizenScreen.Emergency -> EmergencyScreen(onBack = { screen = CitizenScreen.Home })
        CitizenScreen.Privacy -> PrivacyScreen(onBack = { screen = CitizenScreen.Home })
    }
}
