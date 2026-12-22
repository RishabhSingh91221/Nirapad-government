import Foundation
import CryptoKit

/// Preparedness guides ship in the bundle. Each has a detached P-256 signature from the content
/// key. A guide whose signature does not verify is never shown.
enum GuideVerifier {
    /// Base64 X9.63 or DER public key from the release configuration. Placeholder until the
    /// production content key is issued; with the placeholder no guide verifies and none is shown.
    static let contentKeyBase64 = "REPLACE_WITH_PRODUCTION_CONTENT_KEY"

    static func verified(payload: Data, signatureDER: Data) -> Bool {
        guard
            let keyData = Data(base64Encoded: contentKeyBase64),
            let key = try? P256.Signing.PublicKey(derRepresentation: keyData),
            let signature = try? P256.Signing.ECDSASignature(derRepresentation: signatureDER)
        else { return false }
        return key.isValidSignature(signature, for: payload)
    }
}

struct Guide: Decodable, Identifiable {
    let id: String
    let titleEn: String
    let titleHi: String
    let textEn: String

    enum CodingKeys: String, CodingKey {
        case id
        case titleEn = "title_en"
        case titleHi = "title_hi"
        case textEn = "text_en"
    }
}

enum GuideLoader {
    /// Loads guideID.json with guideID.json.sig from the bundle. Unverified guides are dropped.
    static func load(ids: [String], bundle: Bundle = .main) -> [Guide] {
        ids.compactMap { id in
            guard
                let url = bundle.url(forResource: id, withExtension: "json"),
                let sigURL = bundle.url(forResource: "\(id).json", withExtension: "sig"),
                let payload = try? Data(contentsOf: url),
                let signature = try? Data(contentsOf: sigURL),
                GuideVerifier.verified(payload: payload, signatureDER: signature)
            else { return nil }
            return try? JSONDecoder().decode(Guide.self, from: payload)
        }
    }
}
