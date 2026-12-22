package com.nirapad.field.data

import androidx.room.Entity
import androidx.room.PrimaryKey

/**
 * One field observation waiting to reach the server. `clientId` is generated on the device and
 * is the idempotency key: the server returns the original result for a replayed id.
 */
@Entity(tableName = "outbox")
data class OutboxEntry(
    @PrimaryKey val clientId: String,
    val unitId: Long,
    val observedAt: Long,
    val payloadJson: String,
    val state: String,
    val createdAt: Long,
    val attempts: Int = 0,
    val lastError: String? = null,
) {
    companion object {
        const val STATE_PENDING = "pending"
        const val STATE_SENT = "sent"
        const val STATE_CONFLICT = "conflict"
        const val STATE_REJECTED = "rejected"
    }
}
