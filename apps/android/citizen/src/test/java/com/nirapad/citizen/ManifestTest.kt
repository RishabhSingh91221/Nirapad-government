package com.nirapad.citizen

import java.io.File
import org.junit.Assert.assertFalse
import org.junit.Test

/** Fails the build if the public app gains location, contacts, or camera permissions. */
class ManifestTest {
    private val manifest = File("src/main/AndroidManifest.xml").readText()

    @Test
    fun no_background_location() {
        assertFalse(manifest.contains("ACCESS_BACKGROUND_LOCATION"))
    }

    @Test
    fun no_contacts() {
        assertFalse(manifest.contains("READ_CONTACTS"))
        assertFalse(manifest.contains("WRITE_CONTACTS"))
    }

    @Test
    fun no_camera_or_storage() {
        assertFalse(manifest.contains("CAMERA"))
        assertFalse(manifest.contains("READ_EXTERNAL_STORAGE"))
    }
}
