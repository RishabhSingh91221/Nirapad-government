import Foundation

struct FlushResult: Equatable {
    let sent: Int
    let failed: Bool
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
        for _ in 0..<maxRounds {
            guard let batch = try? outbox.pending(limit: batchSize) else {
                return FlushResult(sent: sent, failed: true)
            }
            if batch.isEmpty { return FlushResult(sent: sent, failed: false) }
            let observations = batch.map { record in
                ObservationOut(
                    clientId: record.clientId,
                    unitId: record.unitId,
                    observedAt: record.observedAt,
                    payload: decodePayload(record.payloadJson)
                )
            }
            guard let response = try? await api.submit(SyncRequest(deviceUuid: deviceUuid, observations: observations)) else {
                return FlushResult(sent: sent, failed: true)
            }
            let done = response.results
                .filter { $0.status == "accepted" || $0.status == "duplicate" }
                .map(\.clientId)
            if done.isEmpty { return FlushResult(sent: sent, failed: true) }
            try? outbox.markSent(done)
            sent += done.count
        }
        let stillPending = (try? outbox.pendingCount()) ?? 1
        return FlushResult(sent: sent, failed: stillPending > 0)
    }

    private func decodePayload(_ json: String) -> [String: String] {
        guard let data = json.data(using: .utf8),
              let object = try? JSONDecoder().decode([String: String].self, from: data)
        else { return [:] }
        return object
    }
}
