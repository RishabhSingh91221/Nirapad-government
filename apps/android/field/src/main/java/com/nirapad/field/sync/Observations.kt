package com.nirapad.field.sync

import com.google.gson.JsonObject
import com.nirapad.field.data.OutboxDao
import com.nirapad.field.data.OutboxEntry
import java.util.UUID

/** Records an observation locally. Nothing leaves the device until the sync worker runs. */
class Observations(
    private val dao: OutboxDao,
    private val clock: () -> Long = { System.currentTimeMillis() / 1000 },
) {
    /** Returns the client id given to the observation. */
    suspend fun record(
        unitId: Long,
        observedAtUnix: Long,
        fields: Map<String, String>,
        clientId: String = UUID.randomUUID().toString(),
    ): String {
        val payload = JsonObject()
        fields.toSortedMap().forEach { (key, value) -> payload.addProperty(key, value) }
        dao.insert(
            OutboxEntry(
                clientId = clientId,
                unitId = unitId,
                observedAt = observedAtUnix,
                payloadJson = payload.toString(),
                state = OutboxEntry.STATE_PENDING,
                createdAt = clock(),
            )
        )
        return clientId
    }
}
