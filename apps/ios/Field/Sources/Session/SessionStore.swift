import Foundation

struct Session: Codable, Equatable {
    let token: String
    let csrfToken: String
    let accountId: Int64
    let roles: [String]
}

/// Session in the Keychain so the background sync can run after the app restarts.
final class SessionStore {
    private let account = "session"

    func load() -> Session? {
        guard let data = Keychain.get(account: account) else { return nil }
        return try? JSONDecoder().decode(Session.self, from: data)
    }

    func save(_ session: Session) throws {
        try Keychain.set(try JSONEncoder().encode(session), account: account)
    }

    func clear() {
        Keychain.delete(account: account)
    }
}
