import SwiftUI

/// Citizen sign-in. The bearer token goes to the Keychain so the session survives restarts.
struct CitizenLoginView: View {
    let onSignedIn: () -> Void
    @State private var username = ""
    @State private var password = ""
    @State private var failed = false
    @State private var busy = false

    var body: some View {
        Form {
            Section(header: Text(NSLocalizedString("sign_in", comment: ""))) {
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
            struct Body: Decodable {
                let token: String?
            }
            guard (response as? HTTPURLResponse)?.statusCode == 200,
                  let token = try JSONDecoder().decode(Body.self, from: data).token
            else {
                failed = true
                return
            }
            try Keychain.set(Data(token.utf8), account: "citizen_session")
            onSignedIn()
        } catch {
            failed = true
        }
    }
}
