package com.nirapad.field.sync

import com.google.gson.Gson
import com.google.gson.JsonParser
import com.nirapad.field.data.OutboxDao
import com.nirapad.field.data.OutboxEntry
import com.nirapad.field.net.ObservationOut
import com.nirapad.field.net.SyncApi
import com.nirapad.field.net.SyncRequest
import com.nirapad.field.net.SyncResponse

data class FlushResult(val sent: Int, val failed: Boolean)

/**
 * Sends pending observations in batches. An item leaves the outbox only when the server reports
 * it as accepted or duplicate, so a retry after a timeout can never create a second record.
 */
class SyncRepository(
    private val dao: OutboxDao,
    private val api: SyncApi,
    private val deviceUuid: String,
    private val gson: Gson = Gson(),
    private val maxRounds: Int = 10,
) {
    suspend fun flush(batchSize: Int = 100): FlushResult {
        var sent = 0
        repeat(maxRounds) {
            val batch = dao.pending(OutboxEntry.STATE_PENDING, batchSize)
            if (batch.isEmpty()) return FlushResult(sent, failed = false)
            val request = SyncRequest(
                deviceUuid = deviceUuid,
                observations = batch.map {
                    ObservationOut(
                        clientId = it.clientId,
                        unitId = it.unitId,
                        observedAt = it.observedAt,
                        payload = JsonParser.parseString(it.payloadJson),
                    )
                },
            )
            val response = submit(request) ?: return FlushResult(sent, failed = true)
            val done = response.results
                .filter { it.status == "accepted" || it.status == "duplicate" }
                .map { it.clientId }
            if (done.isEmpty()) return FlushResult(sent, failed = true)
            dao.markState(done, OutboxEntry.STATE_SENT)
            sent += done.size
        }
        return FlushResult(sent, failed = dao.count(OutboxEntry.STATE_PENDING) > 0)
    }

    private suspend fun submit(request: SyncRequest): SyncResponse? {
        val response = api.submit(request)
        response.body()?.let { return it }
        if (response.code() == 409) {
            return response.errorBody()?.string()?.let { gson.fromJson(it, SyncResponse::class.java) }
        }
        return null
    }
}
