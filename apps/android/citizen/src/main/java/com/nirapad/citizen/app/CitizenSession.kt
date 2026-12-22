package com.nirapad.citizen.app

import android.content.Context
import com.google.gson.Gson

data class CitizenSession(val token: String, val csrfToken: String, val accountId: Long)

/** Citizen session, encrypted at rest and restored when the app starts. */
object CitizenSessionStore {
    private const val PREFS = "nirapad_citizen_session"
    private const val BLOB = "session_blob"
    private const val ALIAS = "nirapad_citizen_session_wrap"
    private val gson = Gson()

    private var appContext: Context? = null
    @Volatile private var current: CitizenSession? = null

    var session: CitizenSession?
        get() = current
        set(value) {
            current = value
            appContext?.let { persist(it, value) }
        }

    fun attach(context: Context) {
        appContext = context.applicationContext
        current = load(context.applicationContext)
    }

    fun clear() {
        session = null
    }

    private fun persist(context: Context, value: CitizenSession?) {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        if (value == null) {
            prefs.edit().remove(BLOB).apply()
        } else {
            prefs.edit().putString(BLOB, SecretBox(ALIAS).encrypt(gson.toJson(value))).apply()
        }
    }

    private fun load(context: Context): CitizenSession? {
        val encrypted = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getString(BLOB, null) ?: return null
        return runCatching { gson.fromJson(SecretBox(ALIAS).decrypt(encrypted), CitizenSession::class.java) }
            .getOrNull()
    }
}
