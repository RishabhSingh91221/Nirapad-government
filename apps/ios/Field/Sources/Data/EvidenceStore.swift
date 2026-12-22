import CryptoKit
import Foundation

struct StoredEvidence {
    let id: String
    let sha256: String
}

/// Stores encrypted evidence in Application Support; plaintext is never written to disk.
final class EvidenceStore {
    private let directory: URL
    private let keyAccount = "evidence_key"

    init() throws {
        let support = try FileManager.default.url(
            for: .applicationSupportDirectory,
            in: .userDomainMask,
            appropriateFor: nil,
            create: true
        )
        directory = support.appendingPathComponent("evidence", isDirectory: true)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        var protectedDirectory = directory
        try protectedDirectory.setResourceValues(values)
    }

    func save(_ plaintext: Data) throws -> StoredEvidence {
        guard !plaintext.isEmpty else { throw EvidenceStoreError.empty }
        guard plaintext.count <= 50 * 1024 * 1024 else { throw EvidenceStoreError.tooLarge }
        let key = try encryptionKey()
        let sealed = try AES.GCM.seal(plaintext, using: key)
        guard let encrypted = sealed.combined else { throw EvidenceStoreError.encryptionFailed }
        let id = UUID().uuidString
        let destination = directory.appendingPathComponent("\(id).enc")
        try encrypted.write(to: destination, options: [.atomic, .completeFileProtectionUnlessOpen])
        return StoredEvidence(id: id, sha256: SHA256.hash(data: plaintext).map { String(format: "%02x", $0) }.joined())
    }

    private func encryptionKey() throws -> SymmetricKey {
        if let data = Keychain.get(account: keyAccount) {
            guard data.count == 32 else { throw EvidenceStoreError.invalidKey }
            return SymmetricKey(data: data)
        }
        let data = Data((0..<32).map { _ in UInt8.random(in: .min ... .max) })
        try Keychain.set(data, account: keyAccount)
        return SymmetricKey(data: data)
    }
}

enum EvidenceStoreError: Error {
    case empty
    case tooLarge
    case encryptionFailed
    case invalidKey
}
