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
    /** "accepted" or "duplicate" on the server. */
    val status: String,
)

data class SyncResponse(
    val results: List<ItemResult>,
    val accepted: Int,
    val duplicates: Int,
)
