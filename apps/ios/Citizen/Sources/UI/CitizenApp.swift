import SwiftUI

@main
struct NirapadCitizenApp: App {
    @State private var signedIn = SessionKeychain.token() != nil

    var body: some Scene {
        WindowGroup {
            NavigationStack {
                if signedIn {
                    CitizenHomeView()
                } else {
                    CitizenLoginView(onSignedIn: { signedIn = true })
                }
            }
        }
    }
}
