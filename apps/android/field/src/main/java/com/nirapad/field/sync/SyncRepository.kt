package com.nirapad.field.sync

import com.google.gson.Gson
import com.google.gson.JsonParser
import com.nirapad.field.data.OutboxDao
import com.nirapad.field.data.OutboxEntry
import com.nirapad.field.net.ObservationOut
import com.nirapad.field.net.SyncApi
import com.nirapad.field.net.SyncRequest
import com.nirapad.field.net.SyncResponse
import kotlinx.coroutines.CancellationException

data class FlushResult(val sent: Int, val failed: Boolean, val conflicts: Int = 0)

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
        var conflicts = 0
        repeat(maxRounds) {
            val batch = dao.pending(OutboxEntry.STATE_PENDING, batchSize)
            if (batch.isEmpty()) return FlushResult(sent, failed = false, conflicts = conflicts)
            val observations = batch.mapNotNull { entry ->
                val payload = runCatching { JsonParser.parseString(entry.payloadJson) }
                    .getOrNull()
                    ?.takeIf { it.isJsonObject }
                if (payload == null) {
                    dao.recordResult(
                        listOf(entry.clientId),
                        OutboxEntry.STATE_REJECTED,
                        "invalid_local_payload",
                    )
                    null
                } else {
                    ObservationOut(
                        clientId = entry.clientId,
                        unitId = entry.unitId,
                        observedAt = entry.observedAt,
                        payload = payload,
                    )
                }
            }
            if (observations.isEmpty()) return@repeat
            val ids = observations.map { it.clientId }
            val request = SyncRequest(
                deviceUuid = deviceUuid,
                observations = observations,
            )
            val response = submit(request)
            if (response == null) {
                dao.recordAttempt(ids, "request_failed")
                return FlushResult(sent, failed = true, conflicts = conflicts)
            }
            dao.recordAttempt(ids, null)
            val requested = ids.toSet()
            val results = response.results
                .filter { it.clientId in requested }
                .associateBy { it.clientId }
            val accepted = results.values
                .filter { it.status == "accepted" || it.status == "duplicate" }
                .map { it.clientId }
            val conflicted = results.values
                .filter { it.status == "conflict" }
            val rejected = results.values
                .filter { it.status == "rejected" }
            if (accepted.isNotEmpty()) {
                dao.recordResult(accepted, OutboxEntry.STATE_SENT, null)
                sent += accepted.size
            }
            if (conflicted.isNotEmpty()) {
                conflicted.forEach {
                    dao.recordResult(listOf(it.clientId), OutboxEntry.STATE_CONFLICT, it.reason ?: "server_conflict")
                }
                conflicts += conflicted.size
            }
            if (rejected.isNotEmpty()) {
                rejected.forEach {
                    dao.recordResult(listOf(it.clientId), OutboxEntry.STATE_REJECTED, it.reason ?: "server_rejected")
                }
            }
            val unresolved = ids.filter { id -> id !in accepted && conflicted.none { it.clientId == id } && rejected.none { it.clientId == id } }
            if (unresolved.isNotEmpty()) dao.recordError(unresolved, "missing_or_unknown_result")
            if (accepted.isEmpty() && conflicted.isEmpty() && rejected.isEmpty()) {
                return FlushResult(sent, failed = true, conflicts = conflicts)
            }
        }
        return FlushResult(
            sent = sent,
            failed = dao.count(OutboxEntry.STATE_PENDING) > 0,
            conflicts = conflicts,
        )
    }

    private suspend fun submit(request: SyncRequest): SyncResponse? {
        return try {
            val response = api.submit(request)
            response.body()?.let { return it }
            if (response.code() == 409) {
                response.errorBody()?.string()?.let { gson.fromJson(it, SyncResponse::class.java) }
            } else {
                null
            }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            null
        }
    }
}
