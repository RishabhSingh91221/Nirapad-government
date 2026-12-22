package com.nirapad.field.ui

/**
 * Dashboard: jurisdiction, tasks, warnings, sync status.
 * Operations screens require role gate; FLAG_SECURE on approval screens.
 */
class Dashboard {
    fun shadowBannerText(): String =
        "PHASE 0 SHADOW — No alerts are dispatched from this device."
}
