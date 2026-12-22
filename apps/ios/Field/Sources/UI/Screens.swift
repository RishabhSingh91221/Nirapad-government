import SwiftUI

struct LoginView: View {
    @ObservedObject var graph: FieldGraph
    @State private var username = ""
    @State private var password = ""
    @State private var failed = false
    @State private var busy = false

    var body: some View {
        Form {
            Section(header: Text(NSLocalizedString("login_title", comment: ""))) {
                TextField(NSLocalizedString("username", comment: ""), text: $username)
                    .textContentType(.username)
                    .autocapitalization(.none)
                SecureField(NSLocalizedString("password", comment: ""), text: $password)
                    .textContentType(.password)
            }
            if failed {
                Text(NSLocalizedString("sign_in_failed", comment: "")).foregroundColor(.red)
            }
            Button(NSLocalizedString("sign_in", comment: "")) {
                Task { await signIn() }
            }
            .disabled(busy || username.isEmpty || password.isEmpty)
        }
    }

    private func signIn() async {
        busy = true
        failed = false
        defer { busy = false }
        var request = URLRequest(url: URL(string: "https://localhost:8443/v1/auth/login")!)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue("native", forHTTPHeaderField: "x-nirapad-client")
        request.httpBody = try? JSONEncoder().encode(["username": username, "password": password])
        do {
            let (data, response) = try await URLSession.shared.data(for: request)
            guard (response as? HTTPURLResponse)?.statusCode == 200,
                  let body = try? JSONDecoder().decode(LoginBody.self, from: data),
                  let token = body.token, let csrf = body.csrfToken
            else {
                failed = true
                return
            }
            let session = Session(token: token, csrfToken: csrf, accountId: body.accountId, roles: body.roles ?? [])
            try graph.sessions.save(session)
            graph.session = session
        } catch {
            failed = true
        }
    }
}

struct LoginBody: Decodable {
    let token: String?
    let csrfToken: String?
    let accountId: Int64
    let roles: [String]?

    enum CodingKeys: String, CodingKey {
        case token
        case csrfToken = "csrf_token"
        case accountId = "account_id"
        case roles
    }
}

struct DashboardView: View {
    @ObservedObject var graph: FieldGraph
    let onNew: () -> Void
    let onSync: () -> Void
    let onTasks: () -> Void
    let onSignOut: () -> Void
    @State private var pending = 0

    var body: some View {
        List {
            Text(NSLocalizedString("shadow_banner", comment: ""))
            Text(String(format: NSLocalizedString("pending_count", comment: ""), pending))
            Button(NSLocalizedString("new_observation", comment: ""), action: onNew)
            Button(NSLocalizedString("sync_centre", comment: ""), action: onSync)
            Button("Assigned work", action: onTasks)
            Button(NSLocalizedString("sign_out", comment: ""), action: onSignOut)
        }
        .navigationTitle(NSLocalizedString("dashboard_title", comment: ""))
        .task { pending = (try? graph.outbox.pendingCount()) ?? 0 }
    }
}

/// Pure check so the form rules can be unit tested without a simulator.
enum ObservationCheck: Equatable {
    case valid(unitId: Int64, levelM: Double, note: String)
    case invalid(String)

    static func check(unit: String, level: String, note: String) -> ObservationCheck {
        guard let unitId = Int64(unit.trimmingCharacters(in: .whitespaces)), unitId > 0 else {
            return .invalid("unit_required")
        }
        guard let levelM = Double(level.trimmingCharacters(in: .whitespaces)) else {
            return .invalid("number_required")
        }
        guard levelM >= 0, levelM <= 200 else { return .invalid("out_of_range") }
        return .valid(unitId: unitId, levelM: levelM, note: note.trimmingCharacters(in: .whitespaces))
    }
}

struct ObservationFormView: View {
    @ObservedObject var graph: FieldGraph
    let onDone: () -> Void
    @State private var unit = ""
    @State private var level = ""
    @State private var note = ""
    @State private var message: String?

    var body: some View {
        Form {
            TextField(NSLocalizedString("unit_id", comment: ""), text: $unit).keyboardType(.numberPad)
            TextField(NSLocalizedString("water_level_m", comment: ""), text: $level).keyboardType(.decimalPad)
            TextField(NSLocalizedString("note", comment: ""), text: $note)
            if let message { Text(message) }
            Button(NSLocalizedString("save", comment: "")) { save() }
            Button(NSLocalizedString("back", comment: ""), action: onDone)
        }
        .navigationTitle(NSLocalizedString("observation_title", comment: ""))
    }

    private func save() {
        switch ObservationCheck.check(unit: unit, level: level, note: note) {
        case .invalid(let key):
            message = NSLocalizedString(key, comment: "")
        case .valid(let unitId, let levelM, let note):
            var fields = ["level_m": String(levelM)]
            if !note.isEmpty { fields["note"] = note }
            let payload = (try? JSONEncoder().encode(fields)).flatMap { String(data: $0, encoding: .utf8) } ?? "{}"
            let record = OutboxRecord(
                clientId: UUID().uuidString,
                unitId: unitId,
                observedAt: Int64(Date().timeIntervalSince1970),
                payloadJson: payload,
                state: OutboxRecord.pending,
                createdAt: Int64(Date().timeIntervalSince1970 * 1000)
            )
            do {
                try graph.outbox.insert(record)
                message = NSLocalizedString("saved_locally", comment: "")
            } catch {
                message = NSLocalizedString("save_failed", comment: "")
            }
        }
    }
}

struct SyncCentreView: View {
    @ObservedObject var graph: FieldGraph
    let onBack: () -> Void
    @State private var pending = 0
    @State private var queued = false

    var body: some View {
        List {
            Text(String(format: NSLocalizedString("pending_count", comment: ""), pending))
            Button(NSLocalizedString("sync_now", comment: "")) {
                Task {
                    _ = await SyncRepository(outbox: graph.outbox, api: graph.api, deviceUuid: graph.deviceUuid).flush()
                    pending = (try? graph.outbox.pendingCount()) ?? 0
                    queued = true
                }
            }
            if queued { Text(NSLocalizedString("sync_done", comment: "")) }
            Button(NSLocalizedString("back", comment: ""), action: onBack)
        }
        .navigationTitle(NSLocalizedString("sync_title", comment: ""))
        .task { pending = (try? graph.outbox.pendingCount()) ?? 0 }
    }
}
