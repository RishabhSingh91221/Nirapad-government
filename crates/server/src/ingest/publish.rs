//! Publish a staged upload as an immutable dataset version. Only a data steward who did not
//! upload the file may publish it. Classification and row checks run before any write.

use super::store::{
    CommitVersion, IngestStore, IngestStoreError, StagedUpload, UploadStatus, VersionRecord,
};
use nirapad_domain::classification::{refuse_restricted, ClassificationError};
use nirapad_domain::dependency::DependencyGraph;
use nirapad_domain::temporal::ValidWindow;
use thiserror::Error;

#[derive(Debug, Error, PartialEq)]
pub enum PublishError {
    #[error("not found")]
    NotFound,
    #[error("not staged")]
    NotStaged,
    #[error("uploader cannot publish own upload")]
    UploaderExcluded,
    #[error("upload requires an approved steward review")]
    ReviewRequired,
    #[error("no rows")]
    NoRows,
    #[error("classification refused")]
    ClassificationRefused,
    #[error("role required")]
    RoleRequired,
    #[error("quality below threshold; a second approver must record an exception")]
    QualityBlocked,
    #[error("dataset has no schema")]
    UnknownDataset,
    #[error("store unavailable")]
    Unavailable,
    #[error("dependency graph contains a cycle")]
    DependencyCycle,
}

pub struct PublishRequest {
    pub upload_id: i64,
    pub publisher_id: i64,
    pub is_data_steward: bool,
}

pub struct PublishVersionRequest {
    pub upload_id: i64,
    pub publisher_id: i64,
    pub is_data_steward: bool,
    pub dataset_code: String,
    pub coverage_unit_id: Option<i64>,
    /// Current time (unix seconds), used for freshness checks. Supplied by the caller.
    pub now_unix: i64,
    /// Valid-time window of the data, already converted to UTC by the caller.
    pub valid: Option<ValidWindow>,
    /// Zone the window was written in, when the caller gave one.
    pub zone: Option<String>,
}

/// A published version and the datasets that must be recalculated after it, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishedVersion {
    pub record: VersionRecord,
    pub recalculation_order: Vec<String>,
}

/// Every check that must pass before an upload may be published. No writes happen here.
async fn check_publishable(
    store: &dyn IngestStore,
    req: &PublishRequest,
) -> Result<StagedUpload, PublishError> {
    if !req.is_data_steward {
        return Err(PublishError::RoleRequired);
    }
    let upload = store
        .get_upload(req.upload_id)
        .await
        .map_err(|_| PublishError::NotFound)?;
    if upload.status != UploadStatus::Staged && upload.status != UploadStatus::Validated {
        return Err(PublishError::NotStaged);
    }
    if upload.uploader_id == req.publisher_id {
        return Err(PublishError::UploaderExcluded);
    }
    if !store
        .has_approved_upload_review(req.upload_id)
        .await
        .map_err(|_| PublishError::Unavailable)?
    {
        return Err(PublishError::ReviewRequired);
    }
    if upload.row_count < 1 {
        return Err(PublishError::NoRows);
    }
    refuse_restricted(upload.classification).map_err(|e| match e {
        ClassificationError::RestrictedRefused | ClassificationError::SensitiveRefused => {
            PublishError::ClassificationRefused
        }
    })?;
    Ok(upload)
}

/// Status-only publication, kept for callers that manage their own version records.
pub async fn publish_staged(
    store: &dyn IngestStore,
    req: PublishRequest,
) -> Result<StagedUpload, PublishError> {
    check_publishable(store, &req).await?;
    // Compare-and-set: only one publisher can move the upload out of staged/validated.
    let moved = store
        .transition_from(
            req.upload_id,
            &[UploadStatus::Staged, UploadStatus::Validated],
            UploadStatus::Published,
        )
        .await
        .map_err(|_| PublishError::NotFound)?;
    if !moved {
        return Err(PublishError::NotStaged);
    }
    let mut published = store
        .get_upload(req.upload_id)
        .await
        .map_err(|_| PublishError::NotFound)?;
    published.status = UploadStatus::Published;
    Ok(published)
}

/// Publish as the next immutable version of a dataset, copying the accepted rows. Version
/// creation, row copy and status change happen in one store transaction.
pub async fn publish_version(
    store: &dyn IngestStore,
    req: PublishVersionRequest,
) -> Result<PublishedVersion, PublishError> {
    let base = PublishRequest {
        upload_id: req.upload_id,
        publisher_id: req.publisher_id,
        is_data_steward: req.is_data_steward,
    };
    check_publishable(store, &base).await?;
    let specs =
        crate::ingest::schema::spec_for(&req.dataset_code).ok_or(PublishError::UnknownDataset)?;
    let schema_version = crate::ingest::schema::version_for(&req.dataset_code)
        .ok_or(PublishError::UnknownDataset)?;
    let staged = store
        .staged_accepted(req.upload_id)
        .await
        .map_err(|_| PublishError::Unavailable)?;
    let previous = store
        .latest_version_rows(&req.dataset_code)
        .await
        .map_err(|_| PublishError::Unavailable)?;
    let exception = store
        .has_quality_exception(req.upload_id)
        .await
        .map_err(|_| PublishError::Unavailable)?;
    let today = req.now_unix.div_euclid(86_400);
    let found = crate::ingest::quality::findings(
        &specs,
        &staged,
        &previous,
        today,
        &nirapad_domain::subsystems::gunavatta::QualityThresholds::default(),
    );
    let outcome = crate::ingest::quality::gate(req.upload_id, found, exception);
    // The attempt and its findings are recorded whether or not it passes.
    store
        .record_quality_report(req.upload_id, &outcome.report, exception)
        .await
        .map_err(|_| PublishError::Unavailable)?;
    if outcome.blocked {
        return Err(PublishError::QualityBlocked);
    }
    // Dependency wiring is decided before anything is written: a stored cycle is reported
    // without publishing this version, so no published version sits behind an error response.
    let edges = store
        .dependency_edges()
        .await
        .map_err(|_| PublishError::Unavailable)?;
    let mut graph = DependencyGraph::new();
    for (upstream, downstream) in edges {
        graph
            .add_edge(&upstream, &downstream)
            .map_err(|_| PublishError::DependencyCycle)?;
    }
    let recalculation_order = graph.recalculation_order(&req.dataset_code);

    let record = store
        .commit_version(CommitVersion {
            upload_id: req.upload_id,
            publisher_id: req.publisher_id,
            dataset_code: req.dataset_code,
            schema_version,
            coverage_unit_id: req.coverage_unit_id,
            valid: req.valid,
            zone: req.zone,
            known_as_of: req.now_unix,
        })
        .await
        .map_err(|e| match e {
            IngestStoreError::NotFound => PublishError::NotFound,
            IngestStoreError::Conflict => PublishError::NotStaged,
            _ => PublishError::Unavailable,
        })?;
    Ok(PublishedVersion {
        record,
        recalculation_order,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ingest::store::MemoryIngestStore;
    use nirapad_domain::classification::DataClass;

    /// A reading that passes every gate rule when checked on `test_now()`.
    fn reading_row() -> serde_json::Value {
        serde_json::json!({"unit_code": "A", "observed_on": "2026-12-20", "level_m": "1.5"})
    }

    /// One day after the reading, so it is fresh.
    fn test_now() -> i64 {
        (crate::ingest::quality::parse_day("2026-12-20").expect("date") + 1) * 86_400
    }

    fn staged(uploader: i64, class: DataClass, rows: usize) -> StagedUpload {
        StagedUpload {
            id: 0,
            uploader_id: uploader,
            source_id: None,
            filename: "x.csv".into(),
            content_sha256: format!("sha-{uploader}-{rows}"),
            byte_size: 100,
            status: UploadStatus::Staged,
            classification: class,
            row_count: rows,
        }
    }

    async fn approve(store: &MemoryIngestStore, upload_id: i64) {
        store
            .record_upload_review(upload_id, 2, "approved", "verified test import", test_now())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn publish_ok() {
        let store = MemoryIngestStore::new();
        let u = store
            .create_upload(staged(1, DataClass::Internal, 5))
            .await
            .unwrap();
        approve(&store, u.id).await;
        let p = publish_staged(
            &store,
            PublishRequest {
                upload_id: u.id,
                publisher_id: 2,
                is_data_steward: true,
            },
        )
        .await
        .unwrap();
        assert_eq!(p.status, UploadStatus::Published);
    }

    #[tokio::test]
    async fn uploader_excluded() {
        let store = MemoryIngestStore::new();
        let u = store
            .create_upload(staged(1, DataClass::Internal, 5))
            .await
            .unwrap();
        assert_eq!(
            publish_staged(
                &store,
                PublishRequest {
                    upload_id: u.id,
                    publisher_id: 1,
                    is_data_steward: true,
                },
            )
            .await
            .unwrap_err(),
            PublishError::UploaderExcluded
        );
    }

    #[tokio::test]
    async fn restricted_refused() {
        let store = MemoryIngestStore::new();
        let u = store
            .create_upload(staged(1, DataClass::Restricted, 5))
            .await
            .unwrap();
        approve(&store, u.id).await;
        assert_eq!(
            publish_staged(
                &store,
                PublishRequest {
                    upload_id: u.id,
                    publisher_id: 2,
                    is_data_steward: true,
                },
            )
            .await
            .unwrap_err(),
            PublishError::ClassificationRefused
        );
    }

    #[tokio::test]
    async fn version_is_created_with_rows_and_increments() {
        let store = MemoryIngestStore::new();
        let mut versions = Vec::new();
        for n in 0..2 {
            let mut up = staged(1, DataClass::Internal, 2);
            up.content_sha256 = format!("sha-version-{n}");
            let u = store.create_upload(up).await.unwrap();
            store
                .stage_rows(u.id, "water_level_readings", vec![(1, reading_row())])
                .await
                .unwrap();
            approve(&store, u.id).await;
            let record = publish_version(
                &store,
                PublishVersionRequest {
                    upload_id: u.id,
                    publisher_id: 2,
                    is_data_steward: true,
                    dataset_code: "water_level_readings".into(),
                    coverage_unit_id: None,
                    now_unix: test_now(),
                    valid: None,
                    zone: None,
                },
            )
            .await
            .unwrap();
            versions.push(record.record.version_no);
        }
        assert_eq!(versions, vec![1, 2]);
        let read = store
            .read_version("water_level_readings", 2)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(read.rows.len(), 1);
    }

    #[tokio::test]
    async fn publishing_twice_is_refused() {
        let store = MemoryIngestStore::new();
        let u = store
            .create_upload(staged(1, DataClass::Internal, 2))
            .await
            .unwrap();
        store
            .stage_rows(u.id, "water_level_readings", vec![(1, reading_row())])
            .await
            .unwrap();
        approve(&store, u.id).await;
        let req = || PublishVersionRequest {
            upload_id: u.id,
            publisher_id: 2,
            is_data_steward: true,
            dataset_code: "water_level_readings".into(),
            coverage_unit_id: None,
            now_unix: test_now(),
            valid: None,
            zone: None,
        };
        publish_version(&store, req()).await.unwrap();
        assert_eq!(
            publish_version(&store, req()).await.unwrap_err(),
            PublishError::NotStaged
        );
    }
}
