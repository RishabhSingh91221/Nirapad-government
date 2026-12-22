package com.nirapad.field.evidence

import android.content.Context
import android.net.Uri
import androidx.core.content.FileProvider
import java.io.File
import java.security.MessageDigest

/**
 * Evidence photos stay on the device in the app cache until the media upload path exists.
 * They are never added to an observation payload, because a local path means nothing to the server.
 */
object EvidenceFiles {
    fun newPhotoUri(context: Context): Uri {
        val dir = File(context.cacheDir, "evidence").apply { mkdirs() }
        val file = File.createTempFile("photo_", ".jpg", dir)
        return FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", file)
    }

    fun sha256(file: File): String {
        val digest = MessageDigest.getInstance("SHA-256")
        file.inputStream().use { input ->
            val buffer = ByteArray(8192)
            while (true) {
                val read = input.read(buffer)
                if (read < 0) break
                digest.update(buffer, 0, read)
            }
        }
        return digest.digest().joinToString("") { "%02x".format(it) }
    }
}
