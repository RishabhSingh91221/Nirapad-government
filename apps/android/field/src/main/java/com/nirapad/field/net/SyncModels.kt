package com.nirapad.field.net

import com.google.gson.JsonElement
import com.google.gson.annotations.SerializedName

/** Mirrors POST /v1/sync/observations in crates/server/src/http/sync.rs. */
data class SyncRequest(
    @SerializedName("device_uuid") val deviceUuid: String,
    val observations: List<ObservationOut>,
)

data class ObservationOut(
    @SerializedName("client_id") val clientId: String,
    @SerializedName("unit_id") val unitId: Long,
    @SerializedName("observed_at") val observedAt: Long,
    val payload: JsonElement,
)

data class ItemResult(
    @SerializedName("client_id") val clientId: String,
    /** accepted, duplicate, conflict, or rejected; unknown statuses remain queued for retry. */
    val status: String,
    val reason: String? = null,
)

data class SyncResponse(
    val results: List<ItemResult>,
    val accepted: Int,
    val duplicates: Int,
)
