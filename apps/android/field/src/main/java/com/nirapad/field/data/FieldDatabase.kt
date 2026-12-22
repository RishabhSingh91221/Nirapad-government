package com.nirapad.field.data

import android.content.Context
import androidx.room.Database
import androidx.room.Room
import androidx.room.RoomDatabase
import net.zetetic.database.sqlcipher.SupportOpenHelperFactory

/** Encrypted local store. The passphrase comes from the Android Keystore via KeyVault. */
@Database(entities = [OutboxEntry::class], version = 1, exportSchema = false)
abstract class FieldDatabase : RoomDatabase() {
    abstract fun outbox(): OutboxDao

    companion object {
        fun open(context: Context, passphrase: ByteArray): FieldDatabase =
            Room.databaseBuilder(context, FieldDatabase::class.java, "nirapad_field.db")
                .openHelperFactory(SupportOpenHelperFactory(passphrase))
                .build()
    }
}
