package com.nirapad.field

import android.app.Application

class App : Application() {
    override fun onCreate() {
        super.onCreate()
        // DI graph and Rust core load land here.
    }
}
