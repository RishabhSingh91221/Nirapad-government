import Foundation
import CryptoKit

/// Wire shapes from crates/server/src/http/sync.rs.
struct ObservationOut: Codable {
    let clientId: String
    let unitId: Int64
    let observedAt: Int64
    let payload: [String: String]

    enum CodingKeys: String, CodingKey {
        case clientId = "client_id"
        case unitId = "unit_id"
        case observedAt = "observed_at"
        case payload
    }
}

struct SyncRequest: Codable {
    let deviceUuid: String
    let observations: [ObservationOut]

    enum CodingKeys: String, CodingKey {
        case deviceUuid = "device_uuid"
        case observations
    }
}

struct ItemResult: Codable {
    let clientId: String
    let status: String

    enum CodingKeys: String, CodingKey {
        case clientId = "client_id"
        case status
    }
}

struct SyncResponse: Codable {
    let results: [ItemResult]
    let accepted: Int
    let duplicates: Int
}

struct FieldTask: Codable, Identifiable {
    let id: Int64
    let unitId: Int64
    let assigneeId: Int64
    let supervisorId: Int64
    let title: String
    let instructions: String
    let priority: String
    let status: String
    let schemaVersion: Int64
    let evidenceRequired: Bool
    let dueAt: Int64?

    enum CodingKeys: String, CodingKey {
        case id
        case unitId = "unit_id"
        case assigneeId = "assignee_id"
        case supervisorId = "supervisor_id"
        case title, instructions, priority, status
        case schemaVersion = "schema_version"
        case evidenceRequired = "evidence_required"
        case dueAt = "due_at"
    }
}

struct TaskListResponse: Codable {
    let tasks: [FieldTask]
}

struct TaskActionRequest: Codable {
    let action: String
    let reason: String
}

struct TaskResponse: Codable {
    let task: FieldTask
}

/// Certificate pinning: the server's public key hash must match one of the pinned values.
/// The placeholder below must be replaced with the production key hash before release.
final class PinningDelegate: NSObject, URLSessionDelegate {
    static let pinnedKeyHashes: Set<String> = ["REPLACE_WITH_PRODUCTION_SPKI_SHA256"]

    func urlSession(
        _ session: URLSession,
        didReceive challenge: URLAuthenticationChallenge,
        completionHandler: @escaping (URLSession.AuthChallengeDisposition, URLCredential?) -> Void
    ) {
        guard
            challenge.protectionSpace.authenticationMethod == NSURLAuthenticationMethodServerTrust,
            let trust = challenge.protectionSpace.serverTrust,
            let certificate = SecTrustGetCertificateAtIndex(trust, 0),
            let key = SecCertificateCopyKey(certificate),
            let keyData = SecKeyCopyExternalRepresentation(key, nil) as Data?
        else {
            completionHandler(.cancelAuthenticationChallenge, nil)
            return
        }
        let hash = Data(SHA256.hash(data: keyData)).base64EncodedString()
        if Self.pinnedKeyHashes.contains(hash) {
            completionHandler(.useCredential, URLCredential(trust: trust))
        } else {
            completionHandler(.cancelAuthenticationChallenge, nil)
        }
    }
}

/// Talks to the server. Sends the bearer token and CSRF token when a session exists.
final class SyncApi {
    private let baseURL: URL
    private let session: URLSession
    private let tokenProvider: () -> (token: String, csrf: String)?

    init(baseURL: URL, tokenProvider: @escaping () -> (token: String, csrf: String)?) {
        self.baseURL = baseURL
        self.tokenProvider = tokenProvider
        self.session = URLSession(
            configuration: .ephemeral,
            delegate: PinningDelegate(),
            delegateQueue: nil
        )
    }

    /// 200 when every item is new; 409 when some were already stored. Both carry a SyncResponse.
    func submit(_ body: SyncRequest) async throws -> SyncResponse {
        var request = URLRequest(url: baseURL.appendingPathComponent("v1/sync/observations"))
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue("native", forHTTPHeaderField: "x-nirapad-client")
        if let auth = tokenProvider() {
            request.setValue("Bearer \(auth.token)", forHTTPHeaderField: "Authorization")
            request.setValue(auth.csrf, forHTTPHeaderField: "x-csrf-token")
        }
        request.httpBody = try JSONEncoder().encode(body)
        let (data, response) = try await session.data(for: request)
        guard let http = response as? HTTPURLResponse,
              http.statusCode == 200 || http.statusCode == 409
        else {
            throw URLError(.badServerResponse)
        }
        return try JSONDecoder().decode(SyncResponse.self, from: data)
    }

    func tasks() async throws -> [FieldTask] {
        var request = URLRequest(url: baseURL.appendingPathComponent("v1/field/tasks"))
        request.httpMethod = "GET"
        request.setValue("native", forHTTPHeaderField: "x-nirapad-client")
        if let auth = tokenProvider() {
            request.setValue("Bearer \(auth.token)", forHTTPHeaderField: "Authorization")
            request.setValue(auth.csrf, forHTTPHeaderField: "x-csrf-token")
        }
        let (data, response) = try await session.data(for: request)
        guard let http = response as? HTTPURLResponse, http.statusCode == 200 else {
            throw URLError(.badServerResponse)
        }
        return try JSONDecoder().decode(TaskListResponse.self, from: data).tasks
    }

    func acceptTask(_ id: Int64) async throws -> FieldTask {
        var request = URLRequest(url: baseURL.appendingPathComponent("v1/field/tasks/\(id)/action"))
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue("native", forHTTPHeaderField: "x-nirapad-client")
        if let auth = tokenProvider() {
            request.setValue("Bearer \(auth.token)", forHTTPHeaderField: "Authorization")
            request.setValue(auth.csrf, forHTTPHeaderField: "x-csrf-token")
        }
        request.httpBody = try JSONEncoder().encode(TaskActionRequest(action: "accept", reason: ""))
        let (data, response) = try await session.data(for: request)
        guard let http = response as? HTTPURLResponse, http.statusCode == 200 else {
            throw URLError(.badServerResponse)
        }
        return try JSONDecoder().decode(TaskResponse.self, from: data).task
    }
}
