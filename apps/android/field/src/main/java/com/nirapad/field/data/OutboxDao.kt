package com.nirapad.field.data

import androidx.room.Dao
import androidx.room.Insert
import androidx.room.OnConflictStrategy
import androidx.room.Query

@Dao
interface OutboxDao {
    @Insert(onConflict = OnConflictStrategy.ABORT)
    suspend fun insert(entry: OutboxEntry)

    @Query("SELECT * FROM outbox WHERE state = :state ORDER BY createdAt LIMIT :limit")
    suspend fun pending(state: String, limit: Int): List<OutboxEntry>

    @Query("UPDATE outbox SET state = :state WHERE clientId IN (:ids)")
    suspend fun markState(ids: List<String>, state: String): Int

    @Query("SELECT COUNT(*) FROM outbox WHERE state = :state")
    suspend fun count(state: String): Int
}
