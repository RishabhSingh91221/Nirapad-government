package com.nirapad.citizen.guides

import java.security.KeyFactory
import java.security.PublicKey
import java.security.Signature
import java.security.spec.X509EncodedKeySpec
import java.util.Base64

/**
 * Preparedness guides ship inside the app. Each guide has a detached ECDSA-P256 signature made
 * by the NIRAPAD content key. A guide whose signature does not verify is never shown.
 * The public key is compiled in; the private key never leaves the publisher.
 */
object GuideVerifier {
    fun verify(payload: ByteArray, signatureDer: ByteArray, publicKey: PublicKey): Boolean {
        val verifier = Signature.getInstance("SHA256withECDSA")
        verifier.initVerify(publicKey)
        verifier.update(payload)
        return try {
            verifier.verify(signatureDer)
        } catch (e: Exception) {
            false
        }
    }

    /** Parses a base64 X.509 public key, as stored in the app's configuration. */
    fun publicKeyFromBase64(encoded: String): PublicKey {
        val spec = X509EncodedKeySpec(Base64.getDecoder().decode(encoded))
        return KeyFactory.getInstance("EC").generatePublic(spec)
    }
}
