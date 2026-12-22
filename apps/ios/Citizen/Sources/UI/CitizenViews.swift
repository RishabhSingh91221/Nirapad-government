import SwiftUI

/// Pure check for the report form, so the rules can be tested without a simulator.
enum ReportCheck: Equatable {
    case valid(unitId: Int64, category: String, body: String)
    case invalid(String)

    static func check(unit: String, category: String, body: String) -> ReportCheck {
        guard let unitId = Int64(unit.trimmingCharacters(in: .whitespaces)), unitId > 0 else {
            return .invalid("unit_required")
        }
        let text = body.trimmingCharacters(in: .whitespacesAndNewlines)
        guard text.count >= 10 else { return .invalid("text_required") }
        return .valid(unitId: unitId, category: category, body: text)
    }
}

/// Days since 1970-01-01, as the server expects in `day`.
func todayEpochDay(now: Date = Date()) -> Int32 {
    Int32(floor(now.timeIntervalSince1970 / 86_400))
}

struct CitizenHomeView: View {
    var body: some View {
        List {
            Text(NSLocalizedString("advisory_note", comment: ""))
            NavigationLink(NSLocalizedString("report_issue", comment: ""), destination: ReportFormView())
            NavigationLink(NSLocalizedString("my_reports", comment: ""), destination: MyReportsView())
            NavigationLink(NSLocalizedString("guides", comment: ""), destination: GuidesView())
            NavigationLink(NSLocalizedString("emergency", comment: ""), destination: EmergencyView())
            NavigationLink(NSLocalizedString("privacy", comment: ""), destination: PrivacyView())
        }
        .navigationTitle(NSLocalizedString("home_title", comment: ""))
    }
}

struct ReportFormView: View {
    @State private var unit = ""
    @State private var category = "waterlogging"
    @State private var body_ = ""
    @State private var message: String?
    private let api = CitizenAppContext.api

    var body: some View {
        Form {
            TextField(NSLocalizedString("unit_id", comment: ""), text: $unit).keyboardType(.numberPad)
            TextField(NSLocalizedString("category", comment: ""), text: $category)
            TextField(NSLocalizedString("description", comment: ""), text: $body_, axis: .vertical)
            if let message { Text(message) }
            Button(NSLocalizedString("submit", comment: "")) {
                switch ReportCheck.check(unit: unit, category: category, body: body_) {
                case .invalid(let key):
                    message = NSLocalizedString(key, comment: "")
                case .valid(let unitId, let category, let text):
                    Task {
                        do {
                            _ = try await api.submit(CitizenSubmit(unitId: unitId, category: category, body: text, day: todayEpochDay()))
                            message = NSLocalizedString("submitted", comment: "")
                        } catch {
                            message = NSLocalizedString("submit_failed", comment: "")
                        }
                    }
                }
            }
        }
        .navigationTitle(NSLocalizedString("report_issue", comment: ""))
    }
}

struct MyReportsView: View {
    @State private var reports: [RecommendationView] = []
    private let api = CitizenAppContext.api

    var body: some View {
        List(reports) { r in
            Text("\(r.category) · unit \(r.unitId) · \(r.decision ?? "pending")")
        }
        .navigationTitle(NSLocalizedString("my_reports", comment: ""))
        .task { reports = (try? await api.mine()) ?? [] }
    }
}

struct GuidesView: View {
    private let guides = GuideLoader.load(ids: ["flood-preparedness", "landslide-preparedness"])

    var body: some View {
        List {
            if guides.isEmpty {
                Text(NSLocalizedString("guide_unverified", comment: ""))
            }
            ForEach(guides) { g in
                VStack(alignment: .leading) {
                    Text(g.titleEn).font(.headline)
                    Text(g.titleHi)
                    Text(g.textEn).font(.body)
                }
            }
        }
        .navigationTitle(NSLocalizedString("guides", comment: ""))
    }
}

struct EmergencyView: View {
    var body: some View {
        List {
            Text("Police, fire, and ambulance: 112")
            Text("Disaster helpline: confirm the current number with your district office before publishing.")
        }
        .navigationTitle(NSLocalizedString("emergency", comment: ""))
    }
}

struct PrivacyView: View {
    var body: some View {
        List {
            Text(NSLocalizedString("privacy_text", comment: ""))
        }
        .navigationTitle(NSLocalizedString("privacy", comment: ""))
    }
}

/// Shared API handle for the citizen screens. The token comes from the Keychain session store.
enum CitizenAppContext {
    static let api = CitizenApi(baseURL: URL(string: "https://localhost:8443/")!) {
        SessionKeychain.token()
    }
}

enum SessionKeychain {
    static func token() -> String? {
        guard let data = Keychain.get(account: "citizen_session") else { return nil }
        return String(data: data, encoding: .utf8)
    }
}
