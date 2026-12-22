package com.nirapad.citizen.guides

import android.content.Context
import java.security.PublicKey

data class Guide(val id: String, val titleEn: String, val titleHi: String, val text: String)

/**
 * Loads each guide from assets/guides/<id>.json with a matching <id>.json.sig. A guide whose
 * signature fails is left out, and the caller shows the "could not be verified" message.
 */
class GuideRepository(private val context: Context, private val publicKey: PublicKey) {
    fun load(ids: List<String>): List<Result<Guide>> = ids.map { id ->
        runCatching {
            val payload = context.assets.open("guides/$id.json").use { it.readBytes() }
            val signature = context.assets.open("guides/$id.json.sig").use { it.readBytes() }
            require(GuideVerifier.verify(payload, signature, publicKey)) { "signature" }
            parse(id, String(payload, Charsets.UTF_8))
        }
    }

    private fun parse(id: String, json: String): Guide {
        val obj = com.google.gson.JsonParser.parseString(json).asJsonObject
        return Guide(
            id = id,
            titleEn = obj.get("title_en").asString,
            titleHi = obj.get("title_hi").asString,
            text = obj.get("text_en").asString,
        )
    }
}
