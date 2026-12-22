package com.nirapad.field.app

import android.app.Application
import com.nirapad.field.evidence.EvidenceFiles

class FieldApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        SessionStore.attach(this)
        EvidenceFiles.clearAbandonedCaptures(this)
    }
}
