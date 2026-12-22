package com.nirapad.field.app

import android.content.Context
import com.google.gson.Gson

/** Signed-in state. The token is encrypted at rest and restored when the app or worker starts. */
data class Session(
    val token: String,
    val csrfToken: String,
    val accountId: Long,
    val roles: List<String>,
)

object SessionStore {
    private const val PREFS = "nirapad_session"
    private const val BLOB = "session_blob"
    private const val ALIAS = "nirapad_session_wrap"
    private val gson = Gson()

    private var appContext: Context? = null
    @Volatile private var current: Session? = null

    var session: Session?
        get() = current
        set(value) {
            current = value
            appContext?.let { persist(it, value) }
        }

    /** Called once from Application.onCreate. Loads the stored session, if any. */
    fun attach(context: Context) {
        appContext = context.applicationContext
        current = load(context.applicationContext)
    }

    fun clear() {
        session = null
    }

    private fun persist(context: Context, value: Session?) {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        if (value == null) {
            prefs.edit().remove(BLOB).apply()
        } else {
            val encrypted = SecretBox(ALIAS).encrypt(gson.toJson(value))
            prefs.edit().putString(BLOB, encrypted).apply()
        }
    }

    private fun load(context: Context): Session? {
        val encrypted = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getString(BLOB, null) ?: return null
        return runCatching { gson.fromJson(SecretBox(ALIAS).decrypt(encrypted), Session::class.java) }
            .getOrNull()
    }
}
