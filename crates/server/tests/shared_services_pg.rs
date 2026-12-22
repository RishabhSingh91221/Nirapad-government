//! Reply 4 and 5 stores on PostgreSQL: acquisition sources, ontology, dependency edges under the
//! advisory lock, the valid-window and zone columns on publish, and shadow notifications through the
//! outbox worker. Requires TEST_DATABASE_URL (runtime role) and TEST_MIGRATION_URL (owner role).

mod common_pg;

use std::sync::Arc;

use nirapad_domain::classification::DataClass;
use nirapad_domain::dependency::GraphError;
use nirapad_domain::notify::{Channel, Draft, Receipt};
use nirapad_domain::ontology::{OntologyError, Term};
use nirapad_domain::source::{Health, Outcome};
use nirapad_domain::temporal::valid_window;
use nirapad_server::db;
use nirapad_server::ingest::pg::PgIngestStore;
use nirapad_server::ingest::store::{
    CommitVersion, IngestStore, IngestStoreError, StagedUpload, UploadStatus,
};
use nirapad_server::metadata::pg::{MetadataError, PgMetadataStore};
use nirapad_server::notify;
use nirapad_server::outbox::store::{OutboxStatus, OutboxStore};
use nirapad_server::outbox::worker::{default_handler, handle_once};
use nirapad_server::outbox::PgOutbox;
use nirapad_server::sources::pg::{PgSourceStore, SourceStoreError};

use common_pg::*;

/// Shared tables (sources, ontology, dependency edges, the outbox) are serialised per test binary.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const NOW: i64 = 1_800_000_000;

/// A lowercase code that is unique per run and valid for sources, ontology and datasets.
fn code(prefix: &str) -> String {
    format!("{prefix}_{}", unique().replace('-', "_"))
}

fn staged(uploader: i64, rows: usize) -> StagedUpload {
    StagedUpload {
        id: 0,
        uploader_id: uploader,
        source_id: None,
        filename: "w.csv".into(),
        content_sha256: format!("sha-{}", unique()),
        byte_size: 42,
        status: UploadStatus::Staged,
        classification: DataClass::Internal,
        row_count: rows,
    }
}

async fn licensed_source(app: &db::Db, registrar: i64, reviewer: i64, dataset: &str) -> i64 {
    let sources = PgSourceStore::new(app.clone());
    let registered = sources
        .register(&code("source"), "file_drop", 3600, registrar, NOW)
        .await
        .unwrap();
    sources
        .review_license(
            registered.id,
            dataset,
            "LIC-TEST",
            "https://evidence.test/license",
            "approved",
            reviewer,
            NOW,
        )
        .await
        .unwrap();
    registered.id
}

async fn run_as_owner(owner: &db::Db, sql: &str) -> Result<u64, tokio_postgres::Error> {
    let c = owner.get().await.unwrap();
    c.execute(sql, &[]).await
}

// ---------- acquisition sources ----------

#[tokio::test]
async fn sources_register_duplicate_and_bad_kind() {
    let _g = SERIAL.lock().await;
    let (owner, app) = pools(8).await;
    let u = users(&owner, 1).await;
    let store = PgSourceStore::new(app);
    let c = code("src");

    let rec = store
        .register(&c, "file_drop", 3_600, u[0], NOW)
        .await
        .unwrap();
    assert_eq!(rec.health, Health::NeverReported);
    assert_eq!(rec.state.consecutive_failures, 0);

    assert_eq!(
        store
            .register(&c, "file_drop", 3_600, u[0], NOW)
            .await
            .unwrap_err(),
        SourceStoreError::Duplicate,
        "a second registration of the same code is refused"
    );
    assert_eq!(
        store
            .register(&code("kind"), "carrier_pigeon", 3_600, u[0], NOW)
            .await
            .unwrap_err(),
        SourceStoreError::BadKind
    );
    assert_eq!(
        store
            .register("Bad Code", "manual", 3_600, u[0], NOW)
            .await
            .unwrap_err(),
        SourceStoreError::Rule(nirapad_domain::source::SourceError::BadCode)
    );
}

#[tokio::test]
async fn source_license_requires_an_independent_approval_and_revoke_takes_effect() {
    let _g = SERIAL.lock().await;
    let (owner, app) = pools(8).await;
    let u = users(&owner, 2).await;
    let sources = PgSourceStore::new(app.clone());
    let ingest = PgIngestStore::new(app);
    let dataset = code("lic");
    let source = sources
        .register(&code("src"), "file_drop", 3_600, u[0], NOW)
        .await
        .unwrap();
    let mut upload = staged(u[0], 1);
    upload.source_id = Some(source.id);
    let upload = ingest.create_upload(upload).await.unwrap();

    assert!(!ingest
        .source_license_allows(upload.id, &dataset)
        .await
        .unwrap());
    ingest
        .stage_rows(upload.id, &dataset, vec![(1, serde_json::json!({"v": 1}))])
        .await
        .unwrap();
    ingest
        .record_upload_review(upload.id, u[1], "approved", "verified test import", NOW)
        .await
        .unwrap();
    let unreviewed = ingest
        .commit_version(CommitVersion {
            upload_id: upload.id,
            publisher_id: u[1],
            dataset_code: dataset.clone(),
            schema_version: 1,
            coverage_unit_id: None,
            valid: None,
            zone: None,
            known_as_of: NOW,
        })
        .await
        .unwrap_err();
    assert_eq!(unreviewed, IngestStoreError::Conflict);
    assert_eq!(
        ingest.get_upload(upload.id).await.unwrap().status,
        UploadStatus::Validated
    );
    assert_eq!(
        sources
            .review_license(
                source.id,
                &dataset,
                "LIC-TEST",
                "https://evidence.test/license",
                "approved",
                u[0],
                NOW,
            )
            .await
            .unwrap_err(),
        SourceStoreError::Conflict,
        "the source registrar cannot approve their own license"
    );
    let approved = sources
        .review_license(
            source.id,
            &dataset,
            "LIC-TEST",
            "https://evidence.test/license",
            "approved",
            u[1],
            NOW,
        )
        .await
        .unwrap();
    assert!(ingest
        .source_license_allows(upload.id, &dataset)
        .await
        .unwrap());
    let published = ingest
        .commit_version(CommitVersion {
            upload_id: upload.id,
            publisher_id: u[1],
            dataset_code: dataset.clone(),
            schema_version: 1,
            coverage_unit_id: None,
            valid: None,
            zone: None,
            known_as_of: NOW,
        })
        .await
        .unwrap();
    assert_eq!(published.license_review_id, Some(approved.id));
    assert_eq!(
        ingest
            .lineage(&dataset, published.version_no)
            .await
            .unwrap()
            .unwrap()
            .license_review_id,
        Some(approved.id)
    );
    let mut revoked_upload = staged(u[0], 1);
    revoked_upload.source_id = Some(source.id);
    let revoked_upload = ingest.create_upload(revoked_upload).await.unwrap();
    ingest
        .stage_rows(
            revoked_upload.id,
            &dataset,
            vec![(1, serde_json::json!({"v": 2}))],
        )
        .await
        .unwrap();
    ingest
        .record_upload_review(
            revoked_upload.id,
            u[1],
            "approved",
            "verified test import",
            NOW,
        )
        .await
        .unwrap();
    sources
        .review_license(
            source.id,
            &dataset,
            "LIC-TEST",
            "https://evidence.test/license",
            "revoked",
            u[1],
            NOW + 1,
        )
        .await
        .unwrap();
    assert!(!ingest
        .source_license_allows(upload.id, &dataset)
        .await
        .unwrap());
    assert_eq!(
        ingest
            .commit_version(CommitVersion {
                upload_id: revoked_upload.id,
                publisher_id: u[1],
                dataset_code: dataset.clone(),
                schema_version: 1,
                coverage_unit_id: None,
                valid: None,
                zone: None,
                known_as_of: NOW + 1,
            })
            .await
            .unwrap_err(),
        IngestStoreError::Conflict
    );
    assert_eq!(
        ingest.get_upload(revoked_upload.id).await.unwrap().status,
        UploadStatus::Validated
    );

    let rejected = ingest.create_upload(staged(u[0], 1)).await.unwrap();
    ingest
        .stage_rows(
            rejected.id,
            &dataset,
            vec![(1, serde_json::json!({"v": 3}))],
        )
        .await
        .unwrap();
    ingest
        .record_upload_review(
            rejected.id,
            u[1],
            "rejected",
            "source evidence is insufficient",
            NOW + 2,
        )
        .await
        .unwrap();
    assert_eq!(
        ingest.get_upload(rejected.id).await.unwrap().status,
        UploadStatus::Rejected
    );
    assert!(!ingest
        .has_approved_upload_review(rejected.id)
        .await
        .unwrap());
    assert_eq!(
        ingest
            .record_upload_review(
                rejected.id,
                u[1],
                "approved",
                "try to approve after rejection",
                NOW + 3,
            )
            .await
            .unwrap_err(),
        IngestStoreError::Conflict
    );
}

#[tokio::test]
async fn sources_report_success_failure_and_fail_after_three() {
    let _g = SERIAL.lock().await;
    let (owner, app) = pools(8).await;
    let u = users(&owner, 1).await;
    let store = PgSourceStore::new(app);
    let rec = store
        .register(&code("src"), "api_pull", 3_600, u[0], NOW)
        .await
        .unwrap();

    let ok = store
        .report(rec.id, Outcome::Success, u[0], "pulled", NOW)
        .await
        .unwrap();
    assert_eq!(ok.health, Health::Healthy);

    for (i, t) in [NOW + 1, NOW + 2, NOW + 3].into_iter().enumerate() {
        let r = store
            .report(rec.id, Outcome::Failure, u[0], "timeout", t)
            .await
            .unwrap();
        assert_eq!(r.state.consecutive_failures as usize, i + 1);
    }
    let listed = store.list(NOW + 4).await.unwrap();
    let mine = listed.iter().find(|r| r.id == rec.id).expect("listed");
    assert_eq!(
        mine.health,
        Health::Failing,
        "three consecutive failures make it failing"
    );

    // A success clears the failure run.
    let back = store
        .report(rec.id, Outcome::Success, u[0], "ok", NOW + 5)
        .await
        .unwrap();
    assert_eq!(back.state.consecutive_failures, 0);
    assert_eq!(back.health, Health::Healthy);

    assert_eq!(
        store
            .report(i64::MAX - 1, Outcome::Success, u[0], "", NOW)
            .await
            .unwrap_err(),
        SourceStoreError::NotFound
    );
}

#[tokio::test]
async fn sources_concurrent_reports_are_serialised_by_the_row_lock() {
    let _g = SERIAL.lock().await;
    let (owner, app) = pools(8).await;
    let u = users(&owner, 1).await;
    let store = Arc::new(PgSourceStore::new(app));
    let rec = store
        .register(&code("src"), "sensor_feed", 3_600, u[0], NOW)
        .await
        .unwrap();

    // Eight concurrent failures on one source. FOR UPDATE makes each read see the previous write,
    // so none is lost: the count must be exactly eight. The reports share one timestamp because
    // the rule refuses a report earlier than the last one, and the tasks may lock in any order.
    let mut handles = Vec::new();
    for _ in 0..8 {
        let s = store.clone();
        let id = rec.id;
        let by = u[0];
        handles.push(tokio::spawn(async move {
            s.report(id, Outcome::Failure, by, "x", NOW + 10).await
        }));
    }
    for h in handles {
        h.await.unwrap().expect("every report is applied");
    }
    let listed = store.list(NOW + 100).await.unwrap();
    let mine = listed.iter().find(|r| r.id == rec.id).unwrap();
    assert_eq!(
        mine.state.consecutive_failures, 8,
        "no failure report was lost"
    );
}

#[tokio::test]
async fn source_outcomes_are_append_only_for_owner_and_runtime() {
    let _g = SERIAL.lock().await;
    let (owner, app) = pools(8).await;
    let u = users(&owner, 1).await;
    let store = PgSourceStore::new(app.clone());
    let rec = store
        .register(&code("src"), "manual", 3_600, u[0], NOW)
        .await
        .unwrap();
    store
        .report(rec.id, Outcome::Success, u[0], "first", NOW)
        .await
        .unwrap();

    // The runtime role has no UPDATE or DELETE on the outcome log.
    let rt = app.get().await.unwrap();
    let e = rt
        .execute(
            "UPDATE acquisition_outcomes SET detail = 'changed' WHERE source_id = $1",
            &[&rec.id],
        )
        .await
        .unwrap_err();
    assert!(
        e.to_string().contains("permission denied") || e.to_string().contains("append-only"),
        "runtime UPDATE refused: {e}"
    );
    let e = rt
        .execute(
            "DELETE FROM acquisition_outcomes WHERE source_id = $1",
            &[&rec.id],
        )
        .await
        .unwrap_err();
    assert!(
        e.to_string().contains("permission denied") || e.to_string().contains("append-only"),
        "runtime DELETE refused: {e}"
    );

    // Even the owner is stopped by the trigger.
    let e = run_as_owner(
        &owner,
        &format!(
            "UPDATE acquisition_outcomes SET detail = 'x' WHERE source_id = {}",
            rec.id
        ),
    )
    .await
    .unwrap_err();
    assert!(
        e.to_string().contains("append"),
        "owner UPDATE refused by trigger: {e}"
    );
    let e = run_as_owner(
        &owner,
        &format!(
            "DELETE FROM acquisition_outcomes WHERE source_id = {}",
            rec.id
        ),
    )
    .await
    .unwrap_err();
    assert!(
        e.to_string().contains("append"),
        "owner DELETE refused by trigger: {e}"
    );
}

// ---------- ontology ----------

#[tokio::test]
async fn ontology_parent_must_exist_and_required_fields_are_inherited() {
    let _g = SERIAL.lock().await;
    let (owner, app) = pools(8).await;
    let u = users(&owner, 1).await;
    let store = PgMetadataStore::new(app);
    let parent = format!("p{}", unique().replace('-', "_"));
    let child = format!("c{}", unique().replace('-', "_"));

    // A term whose parent is not stored is refused by the rule, before anything is written.
    let orphan = Term {
        code: child.clone(),
        label: "Child".into(),
        parent: Some("no_such_parent".into()),
        required_fields: vec!["village_name".into()],
    };
    assert_eq!(
        store.add_term(orphan, u[0], NOW).await.unwrap_err(),
        MetadataError::Ontology(OntologyError::UnknownParent)
    );

    store
        .add_term(
            Term {
                code: parent.clone(),
                label: "Parent".into(),
                parent: None,
                required_fields: vec!["district_code".into()],
            },
            u[0],
            NOW,
        )
        .await
        .unwrap();
    store
        .add_term(
            Term {
                code: child.clone(),
                label: "Child".into(),
                parent: Some(parent.clone()),
                required_fields: vec!["village_name".into()],
            },
            u[0],
            NOW,
        )
        .await
        .unwrap();

    // The child's required fields include the parent's, so a record with neither is missing both.
    let onto = store.ontology().await.unwrap();
    let missing = onto
        .missing_fields(&child, &std::collections::BTreeSet::new())
        .unwrap();
    assert_eq!(
        missing,
        vec!["district_code".to_string(), "village_name".to_string()]
    );

    // Duplicate codes are refused.
    assert!(store
        .add_term(
            Term {
                code: child.clone(),
                label: "Again".into(),
                parent: None,
                required_fields: vec![]
            },
            u[0],
            NOW,
        )
        .await
        .is_err());
}

#[tokio::test]
async fn ontology_database_refuses_a_parentless_or_self_parented_term() {
    let _g = SERIAL.lock().await;
    let (owner, _app) = pools(2).await;
    let u = users(&owner, 1).await;
    let c = owner.get().await.unwrap();

    // Foreign key: the parent must exist in the table, even for a write that skips the rule.
    let ghost = format!("g{}", unique().replace('-', "_"));
    let e = c
        .execute(
            "INSERT INTO ontology_terms (code, label, parent_code, created_by, created_at)
             VALUES ($1, 'orphan', 'does_not_exist_term', $2, $3)",
            &[&ghost, &u[0], &NOW],
        )
        .await
        .unwrap_err();
    assert!(
        e.to_string().contains("foreign key"),
        "parent must exist: {e}"
    );

    // Check: a term cannot name itself as its parent, which is the only cycle an insert can form.
    let selfish = format!("s{}", unique().replace('-', "_"));
    let e = c
        .execute(
            "INSERT INTO ontology_terms (code, label, parent_code, created_by, created_at)
             VALUES ($1, 'self', $1, $2, $3)",
            &[&selfish, &u[0], &NOW],
        )
        .await
        .unwrap_err();
    assert!(e.to_string().contains("check"), "self parent refused: {e}");
}

// ---------- dependency graph under advisory lock 7102 ----------

#[tokio::test]
async fn dependency_cycle_is_refused_under_the_lock() {
    let _g = SERIAL.lock().await;
    let (owner, app) = pools(8).await;
    let u = users(&owner, 1).await;
    let store = PgMetadataStore::new(app);
    let a = code("dsa");
    let b = code("dsb");

    store.add_dependency(&a, &b, u[0], NOW).await.unwrap();
    let e = store.add_dependency(&b, &a, u[0], NOW).await.unwrap_err();
    assert!(
        matches!(e, MetadataError::Graph(GraphError::Cycle { .. })),
        "the reverse edge closes a cycle: {e:?}"
    );
    let edges = store.dependency_edges().await.unwrap();
    assert!(edges.contains(&(a.clone(), b.clone())));
    assert!(
        !edges.contains(&(b.clone(), a.clone())),
        "the refused edge is not stored"
    );
}

#[tokio::test]
async fn concurrent_opposite_edges_cannot_both_pass_the_cycle_check() {
    let _g = SERIAL.lock().await;
    let (owner, app) = pools(8).await;
    let u = users(&owner, 1).await;
    let store = Arc::new(PgMetadataStore::new(app));
    let a = code("dsx");
    let b = code("dsy");

    // The two edges are checked against the same stored state. The advisory lock serialises them,
    // so exactly one may succeed.
    let s1 = store.clone();
    let (a1, b1, by1) = (a.clone(), b.clone(), u[0]);
    let s2 = store.clone();
    let (a2, b2, by2) = (a.clone(), b.clone(), u[0]);
    let (r1, r2) = tokio::join!(
        tokio::spawn(async move { s1.add_dependency(&a1, &b1, by1, NOW).await }),
        tokio::spawn(async move { s2.add_dependency(&b2, &a2, by2, NOW).await }),
    );
    let results = [r1.unwrap(), r2.unwrap()];
    let ok = results.iter().filter(|r| r.is_ok()).count();
    assert_eq!(
        ok, 1,
        "exactly one of two opposite edges is accepted: {results:?}"
    );
}

// ---------- valid window and zone on publish ----------

#[tokio::test]
async fn publish_stores_the_valid_window_and_zone() {
    let _g = SERIAL.lock().await;
    let (owner, app) = pools(8).await;
    let u = users(&owner, 2).await;
    let store = PgIngestStore::new(app.clone());
    let dataset = code("wnd");
    let source_id = licensed_source(&app, u[0], u[1], &dataset).await;
    let mut upload = staged(u[0], 1);
    upload.source_id = Some(source_id);
    let created = store.create_upload(upload).await.unwrap();
    store
        .stage_rows(created.id, &dataset, vec![(1, serde_json::json!({"v": 1}))])
        .await
        .unwrap();
    store
        .record_upload_review(created.id, u[1], "approved", "verified test import", NOW)
        .await
        .unwrap();

    // 2026-06-01 00:00 to 2026-06-08 00:00 in Asia/Kolkata (UTC+05:30) is 2026-05-31 18:30 UTC.
    let from = 1_780_000_000_i64;
    let to = from + 7 * 86_400;
    let window = valid_window(from, Some(to)).unwrap();
    let version = store
        .commit_version(CommitVersion {
            upload_id: created.id,
            publisher_id: u[1],
            dataset_code: dataset.clone(),
            schema_version: 1,
            coverage_unit_id: None,
            valid: Some(window),
            zone: Some("Asia/Kolkata".into()),
            known_as_of: 1_800_000_000,
        })
        .await
        .unwrap();

    assert_eq!(version.dataset_code, dataset);
    assert_eq!(version.version_no, 1);
    let row = owner
        .get()
        .await
        .unwrap()
        .query_one(
            "SELECT dv.valid_from, dv.valid_to, dv.zone
               FROM dataset_versions dv JOIN datasets d ON d.id = dv.dataset_id
              WHERE d.code = $1 AND dv.version_no = $2",
            &[&dataset, &version.version_no],
        )
        .await
        .unwrap();
    assert_eq!(row.get::<_, i64>(0), from);
    assert_eq!(row.get::<_, i64>(1), to);
    assert_eq!(row.get::<_, String>(2), "Asia/Kolkata");
}

#[tokio::test]
async fn publish_refuses_an_unknown_zone_and_leaves_the_upload_staged() {
    let _g = SERIAL.lock().await;
    let (owner, app) = pools(8).await;
    let u = users(&owner, 2).await;
    let store = PgIngestStore::new(app.clone());
    let dataset = code("bad");
    let source_id = licensed_source(&app, u[0], u[1], &dataset).await;
    let mut upload = staged(u[0], 1);
    upload.source_id = Some(source_id);
    let created = store.create_upload(upload).await.unwrap();
    store
        .stage_rows(created.id, &dataset, vec![(1, serde_json::json!({"v": 1}))])
        .await
        .unwrap();
    store
        .record_upload_review(created.id, u[1], "approved", "verified test import", NOW)
        .await
        .unwrap();

    // The zone CHECK in migration 0027 refuses a zone outside the fixed list. The publish is one
    // transaction, so the upload must still be staged afterwards.
    let from = 1_780_000_000_i64;
    let err = store
        .commit_version(CommitVersion {
            upload_id: created.id,
            publisher_id: u[1],
            dataset_code: dataset.clone(),
            schema_version: 1,
            coverage_unit_id: None,
            valid: Some(valid_window(from, None).unwrap()),
            zone: Some("Mars/Olympus_Mons".into()),
            known_as_of: 1_800_000_000,
        })
        .await
        .unwrap_err();
    assert_eq!(
        err,
        IngestStoreError::Unavailable,
        "the database refused the row"
    );

    let still = store.get_upload(created.id).await.unwrap();
    assert_eq!(
        still.status,
        UploadStatus::Validated,
        "the refused publish changed nothing"
    );
    let versions: i64 = owner
        .get()
        .await
        .unwrap()
        .query_one(
            "SELECT count(*) FROM dataset_versions dv JOIN datasets d ON d.id = dv.dataset_id WHERE d.code = $1",
            &[&dataset],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(versions, 0, "no version row was written");
}

// ---------- shadow notifications through the outbox worker ----------

#[tokio::test]
async fn notification_is_recorded_then_completed_by_the_worker_with_no_effect() {
    let _g = SERIAL.lock().await;
    let (owner, app) = pools(8).await;
    let outbox = PgOutbox::new(app);
    let n = (std::process::id() as u64 * 1_000_003
        + std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .subsec_nanos() as u64)
        % 1_000_000_000;
    let recipient = format!("device:{n}");
    let draft = Draft {
        channel: Channel::Sms,
        recipient_ref: recipient.clone(),
        template_key: "advisory_flood".into(),
        subject_ref: format!("alert:{n}"),
    };
    let receipt = notify::record(&outbox, &draft, NOW).await.unwrap();
    assert_eq!(receipt, Receipt::Recorded);

    // The draft is an outbox row on the shadow topic, with its mode marked.
    let row = owner
        .get()
        .await
        .unwrap()
        .query_one(
            "SELECT id, payload::text FROM outbox_events
              WHERE topic = 'notification.shadow' AND payload::text LIKE $1
              ORDER BY id DESC LIMIT 1",
            &[&format!("%{recipient}%")],
        )
        .await
        .unwrap();
    let event_id: i64 = row.get(0);
    let payload: String = row.get(1);
    let parsed: serde_json::Value = serde_json::from_str(&payload).expect("payload is JSON");
    assert_eq!(
        parsed["mode"],
        serde_json::json!("shadow"),
        "payload marks shadow mode"
    );
    assert_eq!(parsed["recipient_ref"], serde_json::json!(recipient));

    // Drain the queue through the real worker until this event completes.
    let mut done = false;
    for _ in 0..500 {
        handle_once(&outbox, "notify-test", NOW + 1, 60, default_handler, 0.5)
            .await
            .unwrap();
        if outbox.get(event_id).await.unwrap().status == OutboxStatus::Completed {
            done = true;
            break;
        }
    }
    assert!(done, "the shadow handler completes the notification");
    assert_eq!(
        outbox.get(event_id).await.unwrap().status,
        OutboxStatus::Completed
    );
}
