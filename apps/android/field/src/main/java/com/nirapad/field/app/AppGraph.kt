package com.nirapad.field.app

import android.content.Context
import com.nirapad.field.data.FieldDatabase
import com.nirapad.field.net.ApiClient
import com.nirapad.field.sync.Observations
import com.nirapad.field.sync.SyncRepository

/** Hand-written dependency graph. One database and one device identity, shared by UI and worker. */
object AppGraph {
    @Volatile private var database: FieldDatabase? = null

    fun database(context: Context): FieldDatabase =
        database ?: synchronized(this) {
            database ?: FieldDatabase.open(
                context.applicationContext,
                KeyVault(context.applicationContext).databasePassphrase(),
            ).also { database = it }
        }

    fun deviceUuid(context: Context): String {
        val prefs = context.getSharedPreferences("nirapad_device", Context.MODE_PRIVATE)
        return prefs.getString("device_uuid", null) ?: java.util.UUID.randomUUID().toString().also {
            check(prefs.edit().putString("device_uuid", it).commit()) {
                "Could not persist device identity"
            }
        }
    }

    fun observations(context: Context): Observations = Observations(database(context).outbox())

    fun syncRepository(context: Context): SyncRepository = SyncRepository(
        dao = database(context).outbox(),
        api = ApiClient.sync,
        deviceUuid = deviceUuid(context),
    )
}
