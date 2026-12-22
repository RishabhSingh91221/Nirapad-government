package com.nirapad.field.data

import android.content.Context
import androidx.room.Database
import androidx.room.migration.Migration
import androidx.room.Room
import androidx.room.RoomDatabase
import androidx.sqlite.db.SupportSQLiteDatabase
import net.sqlcipher.database.SupportFactory

/** Encrypted local store. The passphrase comes from the Android Keystore via KeyVault. */
@Database(entities = [OutboxEntry::class], version = 2, exportSchema = false)
abstract class FieldDatabase : RoomDatabase() {
    abstract fun outbox(): OutboxDao

    companion object {
        fun open(context: Context, passphrase: ByteArray): FieldDatabase =
            Room.databaseBuilder(context, FieldDatabase::class.java, "nirapad_field.db")
                .openHelperFactory(SupportFactory(passphrase))
                .addMigrations(MIGRATION_1_2)
                .build()

        private val MIGRATION_1_2 = object : Migration(1, 2) {
            override fun migrate(database: SupportSQLiteDatabase) {
                database.execSQL("ALTER TABLE outbox ADD COLUMN attempts INTEGER NOT NULL DEFAULT 0")
                database.execSQL("ALTER TABLE outbox ADD COLUMN lastError TEXT")
            }
        }
    }
}
