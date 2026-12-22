package com.nirapad.field.app

import android.app.Application

class FieldApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        SessionStore.attach(this)
    }
}
