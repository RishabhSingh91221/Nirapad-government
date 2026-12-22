package com.nirapad.citizen

import android.app.Application
import com.nirapad.citizen.app.CitizenSessionStore

class CitizenApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        CitizenSessionStore.attach(this)
    }
}
