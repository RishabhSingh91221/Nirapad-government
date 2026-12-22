import Foundation

struct FlushResult: Equatable {
    let sent: Int
    let failed: Bool
    let conflicts: Int
}

/// Sends pending observations in batches. An item leaves the outbox only when the server reports
/// it accepted or duplicate, so a retry after a timeout cannot create a second record.
final class SyncRepository {
    private let outbox: OutboxStore
    private let api: SyncApi
    private let deviceUuid: String
    private let maxRounds: Int

    init(outbox: OutboxStore, api: SyncApi, deviceUuid: String, maxRounds: Int = 10) {
        self.outbox = outbox
        self.api = api
        self.deviceUuid = deviceUuid
        self.maxRounds = maxRounds
    }

    func flush(batchSize: Int = 100) async -> FlushResult {
        var sent = 0
        var conflicts = 0
        for _ in 0..<maxRounds {
            guard let batch = try? outbox.pending(limit: batchSize) else {
                return FlushResult(sent: sent, failed: true, conflicts: conflicts)
            }
            if batch.isEmpty { return FlushResult(sent: sent, failed: false, conflicts: conflicts) }
            let observations = batch.compactMap { record -> ObservationOut? in
                guard let payload = decodePayload(record.payloadJson) else {
                    try? outbox.recordResult(
                        [record.clientId],
                        state: OutboxRecord.rejected,
                        reason: "invalid_local_payload"
                    )
                    return nil
                }
                return ObservationOut(
                    clientId: record.clientId,
                    unitId: record.unitId,
                    observedAt: record.observedAt,
                    payload: payload
                )
            }
            if observations.isEmpty { continue }
            let ids = observations.map(\.clientId)
            let response: SyncResponse
            do {
                response = try await api.submit(SyncRequest(deviceUuid: deviceUuid, observations: observations))
            } catch is CancellationError {
                throw CancellationError()
            } catch {
                try? outbox.recordAttempt(ids, error: "request_failed")
                return FlushResult(sent: sent, failed: true, conflicts: conflicts)
            }
            try? outbox.recordAttempt(ids, error: nil)
            let requested = Set(ids)
            let results = Dictionary(
                response.results.filter { requested.contains($0.clientId) }.map { ($0.clientId, $0) },
                uniquingKeysWith: { _, latest in latest }
            )
            let accepted = results.values
                .filter { $0.status == "accepted" || $0.status == "duplicate" }
                .map(\.clientId)
            let conflicted = results.values.filter { $0.status == "conflict" }
            let rejected = results.values.filter { $0.status == "rejected" }
            do {
                try outbox.recordResult(accepted, state: OutboxRecord.sent, reason: nil)
                for item in conflicted {
                    try outbox.recordResult([item.clientId], state: OutboxRecord.conflict, reason: item.reason ?? "server_conflict")
                }
                for item in rejected {
                    try outbox.recordResult([item.clientId], state: OutboxRecord.rejected, reason: item.reason ?? "server_rejected")
                }
            } catch {
                return FlushResult(sent: sent, failed: true, conflicts: conflicts)
            }
            sent += accepted.count
            conflicts += conflicted.count
            let resolved = Set(accepted + conflicted.map(\.clientId) + rejected.map(\.clientId))
            let unresolved = ids.filter { !resolved.contains($0) }
            if !unresolved.isEmpty {
                try? outbox.recordError(unresolved, error: "missing_or_unknown_result")
            }
            if resolved.isEmpty {
                return FlushResult(sent: sent, failed: true, conflicts: conflicts)
            }
        }
        let stillPending = (try? outbox.pendingCount()) ?? 1
        return FlushResult(sent: sent, failed: stillPending > 0, conflicts: conflicts)
    }

    private func decodePayload(_ json: String) -> [String: String]? {
        guard let data = json.data(using: .utf8),
              let object = try? JSONDecoder().decode([String: String].self, from: data)
        else { return nil }
        return object
    }
}
