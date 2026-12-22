import SwiftUI

// Visible text uses keys from Resources/<lang>.lproj/Localizable.strings.
// A string literal passed to Text is looked up as a localisation key.
struct DashboardView: View {
    var body: some View {
        VStack(spacing: 12) {
            Text("shadow_banner")
                .font(.footnote.weight(.semibold))
                .padding(8)
                .frame(maxWidth: .infinity)
                .background(Color.yellow.opacity(0.3))
            Text("app_name")
                .font(.title)
            Text("dashboard_scope")
            Spacer()
        }
        .padding()
    }
}
