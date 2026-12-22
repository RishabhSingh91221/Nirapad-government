package com.nirapad.field.evidence

import android.content.Context
import android.net.Uri
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import androidx.core.content.FileProvider
import java.io.CipherOutputStream
import java.io.File
import java.io.FileOutputStream
import java.security.KeyStore
import java.security.MessageDigest
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

data class PhotoCapture(val file: File, val uri: Uri)
data class EncryptedEvidence(val id: String, val sha256: String, val file: File)

/** Encrypts retained evidence with a non-exportable Android Keystore AES-GCM key. */
object EvidenceFiles {
    fun newPhotoCapture(context: Context): PhotoCapture {
        val dir = File(context.cacheDir, "evidence").apply { mkdirs() }
        val file = File.createTempFile("capture_", ".jpg", dir)
        return PhotoCapture(
            file,
            FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", file),
        )
    }

    fun clearAbandonedCaptures(context: Context) {
        File(context.cacheDir, "evidence").listFiles()
            ?.filter { it.name.startsWith("capture_") }
            ?.forEach { it.delete() }
    }

    fun encryptPhoto(context: Context, capture: PhotoCapture): EncryptedEvidence {
        val id = java.util.UUID.randomUUID().toString()
        val dir = File(context.noBackupFilesDir, "evidence").apply { mkdirs() }
        val destination = File(dir, "$id.enc")
        val digest = MessageDigest.getInstance("SHA-256")
        try {
            val cipher = Cipher.getInstance(TRANSFORM)
            cipher.init(Cipher.ENCRYPT_MODE, key())
            FileOutputStream(destination).use { raw ->
                raw.write(cipher.iv)
                CipherOutputStream(raw, cipher).use { encrypted ->
                    capture.file.inputStream().use { input ->
                        val buffer = ByteArray(8192)
                        var totalBytes = 0L
                        while (true) {
                            val read = input.read(buffer)
                            if (read < 0) break
                            totalBytes += read
                            if (totalBytes > MAX_PHOTO_BYTES) {
                                throw IllegalArgumentException("Evidence image exceeds the size limit")
                            }
                            digest.update(buffer, 0, read)
                            encrypted.write(buffer, 0, read)
                        }
                    }
                }
            }
            return EncryptedEvidence(id, digest.digest().toHex(), destination)
        } catch (error: Exception) {
            destination.delete()
            throw error
        } finally {
            capture.file.delete()
        }
    }

    private fun key(): SecretKey {
        val store = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
        (store.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, ANDROID_KEYSTORE).run {
            init(
                KeyGenParameterSpec.Builder(
                    ALIAS,
                    KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
                )
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setKeySize(256)
                    .build(),
            )
            generateKey()
        }
    }

    private fun ByteArray.toHex(): String = joinToString("") { "%02x".format(it) }

    private const val ANDROID_KEYSTORE = "AndroidKeyStore"
    private const val ALIAS = "nirapad_evidence_wrap"
    private const val TRANSFORM = "AES/GCM/NoPadding"
    private const val MAX_PHOTO_BYTES = 50L * 1024 * 1024
}
