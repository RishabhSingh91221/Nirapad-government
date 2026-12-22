import SwiftUI
import PhotosUI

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
    let onEvidence: () -> Void
    let onSignOut: () -> Void
    @State private var pending = 0

    var body: some View {
        List {
            Text(NSLocalizedString("shadow_banner", comment: ""))
            Text(String(format: NSLocalizedString("pending_count", comment: ""), pending))
            Button(NSLocalizedString("new_observation", comment: ""), action: onNew)
            Button(NSLocalizedString("sync_centre", comment: ""), action: onSync)
            Button("Assigned work", action: onTasks)
            Button("Evidence photo", action: onEvidence)
            Button(NSLocalizedString("sign_out", comment: ""), action: onSignOut)
        }
        .navigationTitle(NSLocalizedString("dashboard_title", comment: ""))
        .task { pending = (try? graph.outbox.pendingCount()) ?? 0 }
    }
}

struct EvidenceCaptureView: View {
    let store: EvidenceStore
    let onBack: () -> Void
    @State private var selection: PhotosPickerItem?
    @State private var evidence: StoredEvidence?
    @State private var message: String?
    @State private var busy = false

    var body: some View {
        Form {
            Text("Evidence is encrypted on this device and is not uploaded.")
            PhotosPicker("Choose evidence photo", selection: $selection, matching: .images)
                .disabled(busy)
            if busy { ProgressView("Securing evidence…") }
            if let evidence {
                Text("Evidence ID: \(evidence.id)")
                Text("SHA-256: \(evidence.sha256)")
            }
            if let message { Text(message) }
            Button("Back", action: onBack)
        }
        .navigationTitle("Evidence")
        .onChange(of: selection) { item in
            guard let item else { return }
            Task { await secure(item) }
        }
    }

    @MainActor
    private func secure(_ item: PhotosPickerItem) async {
        busy = true
        defer { busy = false }
        do {
            guard let image = try await item.loadTransferable(type: Data.self) else {
                message = "The selected photo could not be read."
                return
            }
            evidence = try store.save(image)
            message = "Evidence encrypted and saved on this device."
        } catch {
            message = "Evidence could not be secured."
        }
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
    @State private var clientId = UUID().uuidString
    @State private var message: String?
    @State private var saved = false

    var body: some View {
        Form {
            TextField(NSLocalizedString("unit_id", comment: ""), text: $unit).keyboardType(.numberPad)
            TextField(NSLocalizedString("water_level_m", comment: ""), text: $level).keyboardType(.decimalPad)
            TextField(NSLocalizedString("note", comment: ""), text: $note)
            if let message { Text(message) }
            Button(NSLocalizedString("save", comment: "")) { save() }
                .disabled(saved)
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
            let submissionId = clientId.isEmpty ? UUID().uuidString : clientId
            clientId = submissionId
            let record = OutboxRecord(
                clientId: submissionId,
                unitId: unitId,
                observedAt: Int64(Date().timeIntervalSince1970),
                payloadJson: payload,
                state: OutboxRecord.pending,
                createdAt: Int64(Date().timeIntervalSince1970 * 1000)
            )
            do {
                try graph.outbox.insert(record)
                saved = true
                unit = ""
                level = ""
                note = ""
                clientId = UUID().uuidString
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
    @State private var conflicts = 0
    @State private var rejected = 0
    @State private var statusMessage: String?
    @State private var syncing = false

    var body: some View {
        List {
            Text(String(format: NSLocalizedString("pending_count", comment: ""), pending))
            Text("Needs review: \(conflicts)")
            Text("Rejected by server: \(rejected)")
            Button(NSLocalizedString("sync_now", comment: "")) {
                Task {
                    syncing = true
                    let result = await SyncRepository(
                        outbox: graph.outbox,
                        api: graph.api,
                        deviceUuid: graph.deviceUuid
                    ).flush()
                    refreshCounts()
                    if result.failed {
                        statusMessage = "Sync will resume when the connection is available."
                    } else if result.conflicts > 0 {
                        statusMessage = "Some records need review before they can be synced."
                    } else {
                        statusMessage = NSLocalizedString("sync_done", comment: "")
                    }
                    syncing = false
                }
            }
            .disabled(syncing)
            if let statusMessage { Text(statusMessage) }
            Button(NSLocalizedString("back", comment: ""), action: onBack)
        }
        .navigationTitle(NSLocalizedString("sync_title", comment: ""))
        .task { refreshCounts() }
    }

    private func refreshCounts() {
        pending = (try? graph.outbox.pendingCount()) ?? 0
        conflicts = (try? graph.outbox.conflictCount()) ?? 0
        rejected = (try? graph.outbox.rejectedCount()) ?? 0
    }
}
