package com.nirapad.field.data

import androidx.room.Dao
import androidx.room.Insert
import androidx.room.OnConflictStrategy
import androidx.room.Query

@Dao
interface OutboxDao {
    @Insert(onConflict = OnConflictStrategy.IGNORE)
    suspend fun insert(entry: OutboxEntry)

    @Query("SELECT * FROM outbox WHERE state = :state ORDER BY createdAt LIMIT :limit")
    suspend fun pending(state: String, limit: Int): List<OutboxEntry>

    @Query("UPDATE outbox SET state = :state WHERE clientId IN (:ids)")
    suspend fun markState(ids: List<String>, state: String): Int

    @Query("UPDATE outbox SET state = :state, lastError = :reason WHERE clientId IN (:ids)")
    suspend fun recordResult(ids: List<String>, state: String, reason: String?): Int

    @Query("UPDATE outbox SET attempts = attempts + 1, lastError = :reason WHERE clientId IN (:ids)")
    suspend fun recordAttempt(ids: List<String>, reason: String?): Int

    @Query("UPDATE outbox SET lastError = :reason WHERE clientId IN (:ids)")
    suspend fun recordError(ids: List<String>, reason: String): Int

    @Query("SELECT COUNT(*) FROM outbox WHERE state = :state")
    suspend fun count(state: String): Int
}
