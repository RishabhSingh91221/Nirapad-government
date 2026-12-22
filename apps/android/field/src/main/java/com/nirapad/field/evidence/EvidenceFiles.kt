package com.nirapad.field.evidence

import android.content.Context
import android.net.Uri
import androidx.core.content.FileProvider
import java.io.File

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
}
