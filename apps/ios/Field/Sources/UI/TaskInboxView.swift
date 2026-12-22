import SwiftUI

struct TaskInboxView: View {
    let graph: FieldGraph
    let onBack: () -> Void
    @State private var tasks: [FieldTask] = []
    @State private var message = "Loading assigned work…"

    var body: some View {
        List {
            Section {
                Text(message)
                ForEach(tasks) { task in
                    VStack(alignment: .leading, spacing: 6) {
                        Text(task.title).font(.headline)
                        Text("\(task.priority) • \(task.status)").font(.caption)
                        if !task.instructions.isEmpty { Text(task.instructions) }
                        if task.status == "assigned" {
                            Button("Accept") {
                                Task {
                                    do {
                                        _ = try await graph.api.acceptTask(task.id)
                                        tasks = try await graph.api.tasks()
                                        message = ""
                                    } catch {
                                        message = "Task acceptance was not acknowledged."
                                    }
                                }
                            }
                        }
                    }
                    .padding(.vertical, 4)
                }
            }
        }
        .navigationTitle("Assigned work")
        .task {
            do {
                tasks = try await graph.api.tasks()
                message = tasks.isEmpty ? "No assigned work is currently available." : ""
            } catch {
                message = "Assigned work could not be refreshed. The server receipt is unavailable."
            }
        }
        .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Back", action: onBack) } }
    }
}
