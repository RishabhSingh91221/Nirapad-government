import Foundation
import GRDB

/// One field observation waiting to sync. `clientId` is the idempotency key set on the device.
struct OutboxRecord: Codable, FetchableRecord, PersistableRecord, Equatable {
    static let databaseTableName = "outbox"
    var clientId: String
    var unitId: Int64
    var observedAt: Int64
    var payloadJson: String
    var state: String
    var createdAt: Int64
    var attempts: Int = 0
    var lastError: String?

    static let pending = "pending"
    static let sent = "sent"
    static let conflict = "conflict"
    static let rejected = "rejected"
}

/// Encrypted outbox. The passphrase comes from the Keychain; the database is SQLCipher-backed.
final class OutboxStore {
    private let dbQueue: DatabaseQueue

    init(path: String, passphrase: Data) throws {
        var config = Configuration()
        config.prepareDatabase { db in
            try db.usePassphrase(passphrase)
        }
        dbQueue = try DatabaseQueue(path: path, configuration: config)
        try migrate()
    }

    private func migrate() throws {
        var migrator = DatabaseMigrator()
        migrator.registerMigration("v1_outbox") { db in
            try db.create(table: "outbox") { t in
                t.column("clientId", .text).primaryKey()
                t.column("unitId", .integer).notNull()
                t.column("observedAt", .integer).notNull()
                t.column("payloadJson", .text).notNull()
                t.column("state", .text).notNull()
                t.column("createdAt", .integer).notNull()
            }
        }
        migrator.registerMigration("v2_sync_recovery") { db in
            try db.alter(table: "outbox") { t in
                t.add(column: "attempts", .integer).notNull().defaults(to: 0)
                t.add(column: "lastError", .text)
            }
        }
        try migrator.migrate(dbQueue)
    }

    func insert(_ record: OutboxRecord) throws {
        try dbQueue.write { db in
            if try OutboxRecord.fetchOne(db, key: record.clientId) == nil {
                try record.insert(db)
            }
        }
    }

    func pending(limit: Int) throws -> [OutboxRecord] {
        try dbQueue.read { db in
            try OutboxRecord
                .filter(Column("state") == OutboxRecord.pending)
                .order(Column("createdAt"))
                .limit(limit)
                .fetchAll(db)
        }
    }

    func markSent(_ ids: [String]) throws {
        try recordResult(ids, state: OutboxRecord.sent, reason: nil)
    }

    func recordResult(_ ids: [String], state: String, reason: String?) throws {
        guard !ids.isEmpty else { return }
        try dbQueue.write { db in
            try OutboxRecord
                .filter(ids.contains(Column("clientId")))
                .updateAll(
                    db,
                    Column("state").set(to: state),
                    Column("lastError").set(to: reason)
                )
        }
    }

    func recordAttempt(_ ids: [String], error: String?) throws {
        guard !ids.isEmpty else { return }
        try dbQueue.write { db in
            for id in ids {
                try db.execute(
                    sql: "UPDATE outbox SET attempts = attempts + 1, lastError = ? WHERE clientId = ?",
                    arguments: [error, id]
                )
            }
        }
    }

    func recordError(_ ids: [String], error: String) throws {
        guard !ids.isEmpty else { return }
        try dbQueue.write { db in
            try OutboxRecord
                .filter(ids.contains(Column("clientId")))
                .updateAll(db, Column("lastError").set(to: error))
        }
    }

    func pendingCount() throws -> Int {
        try dbQueue.read { db in
            try OutboxRecord.filter(Column("state") == OutboxRecord.pending).fetchCount(db)
        }
    }

    func conflictCount() throws -> Int {
        try dbQueue.read { db in
            try OutboxRecord.filter(Column("state") == OutboxRecord.conflict).fetchCount(db)
        }
    }

    func rejectedCount() throws -> Int {
        try dbQueue.read { db in
            try OutboxRecord.filter(Column("state") == OutboxRecord.rejected).fetchCount(db)
        }
    }

}
