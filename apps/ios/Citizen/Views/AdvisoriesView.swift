import SwiftUI

// Visible text uses keys from Resources/<lang>.lproj/Localizable.strings.
struct AdvisoriesView: View {
    var body: some View {
        NavigationView {
            List {
                Text("advisories_empty")
            }
            .navigationTitle("advisories_title")
        }
    }
}
