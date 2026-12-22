import Foundation

struct CitizenSubmit: Codable {
    let unitId: Int64
    let category: String
    let body: String
    let day: Int32

    enum CodingKeys: String, CodingKey {
        case unitId = "unit_id"
        case category, body, day
    }
}

struct RecommendationView: Codable, Identifiable {
    let id: Int64
    let unitId: Int64
    let category: String
    let body: String
    let reviewPriority: Bool
    let decision: String?

    enum CodingKeys: String, CodingKey {
        case id
        case unitId = "unit_id"
        case category, body
        case reviewPriority = "review_priority"
        case decision
    }
}

/// Citizen calls. Matches crates/server/src/http/citizen.rs. The server reads the submitter
/// from the session; no user id is sent.
final class CitizenApi {
    private let baseURL: URL
    private let session: URLSession
    private let token: () -> String?

    init(baseURL: URL, session: URLSession = .shared, token: @escaping () -> String?) {
        self.baseURL = baseURL
        self.session = session
        self.token = token
    }

    func submit(_ report: CitizenSubmit) async throws -> RecommendationView {
        try await send(path: "v1/recommendations", method: "POST", body: report)
    }

    func mine() async throws -> [RecommendationView] {
        try await send(path: "v1/recommendations/mine", method: "GET", body: Optional<Bool>.none)
    }

    private func send<Body: Encodable, Out: Decodable>(path: String, method: String, body: Body?) async throws -> Out {
        var request = URLRequest(url: baseURL.appendingPathComponent(path))
        request.httpMethod = method
        request.setValue("native", forHTTPHeaderField: "x-nirapad-client")
        if let token = token() {
            request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        }
        if let body {
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
            request.httpBody = try JSONEncoder().encode(body)
        }
        let (data, response) = try await session.data(for: request)
        guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode) else {
            throw URLError(.badServerResponse)
        }
        return try JSONDecoder().decode(Out.self, from: data)
    }
}
