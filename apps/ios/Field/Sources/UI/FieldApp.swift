import SwiftUI

/// Root of the iOS field app. The graph is built once and shared by the views.
@MainActor
final class FieldGraph: ObservableObject {
    let sessions = SessionStore()
    let outbox: OutboxStore
    let evidence: EvidenceStore
    let api: SyncApi
    let deviceUuid: String
    @Published var session: Session?

    init() throws {
        let passphrase = try Self.databasePassphrase()
        let path = try Self.databasePath()
        outbox = try OutboxStore(path: path, passphrase: passphrase)
        evidence = try EvidenceStore()
        deviceUuid = try Self.deviceUuid()
        let base = URL(string: "https://localhost:8443/")!
        let store = sessions
        api = SyncApi(baseURL: base) {
            guard let s = store.load() else { return nil }
            return (token: s.token, csrf: s.csrfToken)
        }
        session = sessions.load()
    }

    /// Random 32-byte passphrase, created once and kept in the Keychain.
    private static func databasePassphrase() throws -> Data {
        if let existing = Keychain.get(account: "db_passphrase") { return existing }
        var bytes = [UInt8](repeating: 0, count: 32)
        let status = SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes)
        guard status == errSecSuccess else { throw KeychainError.status(status) }
        let data = Data(bytes)
        try Keychain.set(data, account: "db_passphrase")
        return data
    }

    private static func databasePath() throws -> String {
        let dir = try FileManager.default.url(
            for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true
        )
        return dir.appendingPathComponent("nirapad_field.sqlite").path
    }

    private static func deviceUuid() throws -> String {
        if let data = Keychain.get(account: "device_uuid"), let s = String(data: data, encoding: .utf8) {
            return s
        }
        let id = UUID().uuidString
        try Keychain.set(Data(id.utf8), account: "device_uuid")
        return id
    }
}

@main
struct NirapadFieldApp: App {
    @StateObject private var graphHolder = GraphHolder()

    var body: some Scene {
        WindowGroup {
            if let graph = graphHolder.graph {
                RootView(graph: graph)
            } else {
                Text(graphHolder.failure ?? "Starting")
            }
        }
    }
}

/// Builds the graph once; keeps a readable message when the device cannot open its store.
@MainActor
final class GraphHolder: ObservableObject {
    @Published var graph: FieldGraph?
    @Published var failure: String?

    init() {
        do {
            graph = try FieldGraph()
        } catch {
            failure = "Could not open the secure store on this device."
        }
    }
}

struct RootView: View {
    @ObservedObject var graph: FieldGraph
    @State private var route: Route = .root

    enum Route { case root, observation, syncCentre, tasks, evidence }

    var body: some View {
        NavigationStack {
            if graph.session == nil {
                LoginView(graph: graph)
            } else {
                switch route {
                case .root:
                    DashboardView(
                        graph: graph,
                        onNew: { route = .observation },
                        onSync: { route = .syncCentre },
                        onTasks: { route = .tasks },
                        onEvidence: { route = .evidence },
                        onSignOut: { graph.sessions.clear(); graph.session = nil }
                    )
                case .observation:
                    ObservationFormView(graph: graph, onDone: { route = .root })
                case .syncCentre:
                    SyncCentreView(graph: graph, onBack: { route = .root })
                case .tasks:
                    TaskInboxView(graph: graph, onBack: { route = .root })
                case .evidence:
                    EvidenceCaptureView(store: graph.evidence, onBack: { route = .root })
                }
            }
        }
    }
}
