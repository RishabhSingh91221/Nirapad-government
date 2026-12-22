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

    static let pending = "pending"
    static let sent = "sent"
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
        try migrator.migrate(dbQueue)
    }

    func insert(_ record: OutboxRecord) throws {
        try dbQueue.write { db in try record.insert(db) }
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
        try dbQueue.write { db in
            try OutboxRecord
                .filter(ids.contains(Column("clientId")))
                .updateAll(db, Column("state").set(to: OutboxRecord.sent))
        }
    }

    func pendingCount() throws -> Int {
        try dbQueue.read { db in
            try OutboxRecord.filter(Column("state") == OutboxRecord.pending).fetchCount(db)
        }
    }
}
