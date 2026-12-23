use async_trait::async_trait;
use nirapad_domain::classification::DataClass;
use nirapad_domain::subsystems::gunavatta::QualityReport;
use nirapad_domain::temporal::ValidWindow;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UploadStatus {
    Staged,
    Validated,
    Published,
    Rejected,
}

#[derive(Debug, Clone)]
pub struct StagedUpload {
    pub id: i64,
    pub uploader_id: i64,
    pub source_id: Option<i64>,
    pub filename: String,
    pub content_sha256: String,
    pub byte_size: usize,
    pub status: UploadStatus,
    pub classification: DataClass,
    pub row_count: usize,
}

#[derive(Debug, Clone, thiserror::Error, PartialEq, Eq)]
pub enum IngestStoreError {
    #[error("not found")]
    NotFound,
    #[error("duplicate checksum")]
    DuplicateChecksum,
    #[error("conflict")]
    Conflict,
    #[error("store unavailable")]
    Unavailable,
}

/// A data row that failed validation. Kept with its reasons; never published.
#[derive(Debug, Clone, PartialEq)]
pub struct RejectedRow {
    pub row_no: i32,
    pub payload: serde_json::Value,
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagingSummary {
    pub dataset_code: String,
    pub schema_version: i32,
    pub accepted_rows: usize,
    pub rejected_rows: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntakeSpec {
    pub dataset_code: String,
    pub schema_version: i32,
    pub parser_version: String,
    /// The uploaded bytes as received, archived for deterministic replay.
    pub raw_bytes: Vec<u8>,
}

/// The original uploaded bytes with their pinned parser version, for deterministic replay.
#[derive(Debug, Clone, PartialEq)]
pub struct ArchivedUpload {
    pub upload_id: i64,
    pub raw_bytes: Vec<u8>,
    pub sha256: String,
    pub parser_version: Option<String>,
    pub status: UploadStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
pub struct UploadReviewDecision {
    pub id: i64,
    pub upload_id: i64,
    pub decision: String,
    pub reason: String,
    pub reviewed_by: i64,
    pub reviewed_at: i64,
}

/// Request to publish a staged upload as the next version of a dataset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitVersion {
    pub upload_id: i64,
    pub publisher_id: i64,
    pub dataset_code: String,
    pub schema_version: i32,
    pub coverage_unit_id: Option<i64>,
    /// Valid time of the data, in UTC seconds. `None` when the publisher gave no window.
    pub valid: Option<ValidWindow>,
    /// Zone the publisher's wall-clock window was written in.
    pub zone: Option<String>,
    /// When the system took the version in (unix seconds): the ingestion time.
    pub known_as_of: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionRecord {
    pub dataset_code: String,
    pub version_no: i32,
    pub schema_version: i32,
    pub source_upload_id: i64,
    pub source_sha256: String,
    pub source_id: Option<i64>,
    pub license_review_id: Option<i64>,
    pub accepted_rows: usize,
    pub known_as_of: i64,
}

/// A published, immutable version with its accepted rows in row order.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredVersion {
    pub dataset_code: String,
    pub version_no: i32,
    pub schema_version: i32,
    pub source_upload_id: i64,
    pub source_sha256: String,
    pub source_id: Option<i64>,
    pub classification: DataClass,
    pub coverage_unit_id: Option<i64>,
    /// Ingestion time of the version (unix seconds).
    pub known_as_of: i64,
    pub rows: Vec<(i32, serde_json::Value)>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct DatasetSchema {
    pub dataset_code: String,
    pub schema_version: i32,
    pub definition: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
pub struct LineageInput {
    pub dataset_code: String,
    pub version_no: i32,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, schemars::JsonSchema)]
pub struct DatasetLineage {
    pub dataset_code: String,
    pub version_no: i32,
    pub schema_version: i32,
    pub parser_version: Option<String>,
    pub source_upload_id: i64,
    pub source_filename: String,
    pub source_sha256: String,
    pub source_id: Option<i64>,
    pub license_review_id: Option<i64>,
    pub inputs: Vec<LineageInput>,
}

#[async_trait]
pub trait IngestStore: Send + Sync {
    async fn create_upload(&self, upload: StagedUpload) -> Result<StagedUpload, IngestStoreError>;
    async fn create_upload_for_intake(
        &self,
        upload: StagedUpload,
        spec: IntakeSpec,
    ) -> Result<StagedUpload, IngestStoreError>;
    async fn get_upload(&self, id: i64) -> Result<StagedUpload, IngestStoreError>;
    async fn get_upload_by_checksum(
        &self,
        checksum: &str,
    ) -> Result<StagedUpload, IngestStoreError>;
    async fn staging_summary(
        &self,
        upload_id: i64,
    ) -> Result<Option<StagingSummary>, IngestStoreError>;
    async fn intake_spec(
        &self,
        upload_id: i64,
    ) -> Result<Option<IntakeSpec>, IngestStoreError>;
    async fn record_upload_review(
        &self,
        upload_id: i64,
        reviewed_by: i64,
        decision: &str,
        reason: &str,
        reviewed_at: i64,
    ) -> Result<UploadReviewDecision, IngestStoreError>;
    async fn upload_reviews(
        &self,
        upload_id: i64,
    ) -> Result<Vec<UploadReviewDecision>, IngestStoreError>;
    async fn has_approved_upload_review(&self, upload_id: i64) -> Result<bool, IngestStoreError>;
    async fn set_status(&self, id: i64, status: UploadStatus) -> Result<(), IngestStoreError>;
    /// Atomically move an upload from `from` to `to`. Returns false when its current status
    /// is not in `from`, so two concurrent publishers cannot both succeed.
    async fn transition_from(
        &self,
        id: i64,
        from: &[UploadStatus],
        to: UploadStatus,
    ) -> Result<bool, IngestStoreError>;
    /// Replace everything staged for an upload in one atomic step: accepted rows (published
    /// later) and rejected rows (kept with reasons, never published).
    async fn stage_batch(
        &self,
        upload_id: i64,
        dataset_code: &str,
        schema_version: i32,
        accepted: Vec<(i32, serde_json::Value)>,
        rejected: Vec<RejectedRow>,
    ) -> Result<(), IngestStoreError>;
    /// Stage accepted rows only.
    async fn stage_rows(
        &self,
        upload_id: i64,
        dataset_code: &str,
        rows: Vec<(i32, serde_json::Value)>,
    ) -> Result<(), IngestStoreError> {
        self.stage_batch(upload_id, dataset_code, 1, rows, Vec::new())
            .await
    }
    /// Create the next version of a dataset from the staged rows and mark the upload published.
    /// One atomic step: either the version and its rows exist, or nothing changed.
    /// Conflict when the upload is not staged, has no rows, or was staged for another dataset.
    async fn commit_version(
        &self,
        commit: CommitVersion,
    ) -> Result<VersionRecord, IngestStoreError>;
    async fn read_version(
        &self,
        dataset_code: &str,
        version_no: i32,
    ) -> Result<Option<StoredVersion>, IngestStoreError>;
    /// Accepted rows of one upload in row order. Rejected rows are excluded.
    async fn staged_accepted(
        &self,
        upload_id: i64,
    ) -> Result<Vec<(i32, serde_json::Value)>, IngestStoreError>;
    /// Accepted rows of the latest published version of a dataset; empty when there is none.
    async fn latest_version_rows(
        &self,
        dataset_code: &str,
    ) -> Result<Vec<(i32, serde_json::Value)>, IngestStoreError>;
    /// Whether a second person has recorded a quality exception for this upload.
    async fn has_quality_exception(&self, upload_id: i64) -> Result<bool, IngestStoreError>;

    /// Dependency edges as (upstream dataset code, downstream dataset code).
    async fn dependency_edges(&self) -> Result<Vec<(String, String)>, IngestStoreError>;
    /// Stores the quality report of one publication attempt. Append-only.
    async fn record_quality_report(
        &self,
        upload_id: i64,
        report: &QualityReport,
        exception_recorded: bool,
    ) -> Result<(), IngestStoreError>;
    /// Records an exception against the latest quality report of an upload. Conflict when there
    /// is no report, or when the approver is the uploader.
    async fn record_quality_exception(
        &self,
        upload_id: i64,
        approver_id: i64,
        reason: &str,
        threshold: f64,
    ) -> Result<(), IngestStoreError>;
    async fn quarantined_rows(&self, upload_id: i64) -> Result<Vec<RejectedRow>, IngestStoreError>;
    async fn schema(&self, dataset_code: &str) -> Result<Option<DatasetSchema>, IngestStoreError>;
    async fn active_version(&self, dataset_code: &str) -> Result<Option<i32>, IngestStoreError>;
    async fn set_active_version(
        &self,
        dataset_code: &str,
        version_no: Option<i32>,
        changed_by: i64,
        reason: &str,
    ) -> Result<Option<i32>, IngestStoreError>;
    async fn lineage(
        &self,
        dataset_code: &str,
        version_no: i32,
    ) -> Result<Option<DatasetLineage>, IngestStoreError>;
    async fn source_license_allows(
        &self,
        upload_id: i64,
        dataset_code: &str,
    ) -> Result<bool, IngestStoreError>;
    /// The original uploaded bytes and their pinned parser version, when archived.
    async fn archived_upload(
        &self,
        upload_id: i64,
    ) -> Result<Option<ArchivedUpload>, IngestStoreError>;
    /// Records the parser version used to parse an upload, so a later replay can pin it.
    async fn record_parser_version(
        &self,
        upload_id: i64,
        parser_version: &str,
    ) -> Result<(), IngestStoreError>;
}

#[derive(Default)]
pub struct MemoryIngestStore {
    inner: Mutex<Mem>,
}

#[derive(Default)]
struct Mem {
    next_id: i64,
    by_id: HashMap<i64, StagedUpload>,
    by_sha: HashMap<String, i64>,
    staged: HashMap<i64, (String, i32, Vec<(i32, serde_json::Value)>)>,
    intake_specs: HashMap<i64, IntakeSpec>,
    archived: HashMap<i64, ArchivedUpload>,
    rejected: HashMap<i64, Vec<RejectedRow>>,
    versions: Vec<StoredVersion>,
    exceptions: HashSet<i64>,
    reports: Vec<(i64, QualityReport)>,
    deps: Vec<(String, String)>,
    active_versions: HashMap<String, Option<i32>>,
    lineage: HashMap<(String, i32), Vec<(String, i32)>>,
    upload_reviews: HashMap<i64, Vec<UploadReviewDecision>>,
}

impl MemoryIngestStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Test helper: set the dependency edges the store reports.
    pub fn with_dependencies(&self, edges: Vec<(String, String)>) {
        if let Ok(mut m) = self.inner.lock() {
            m.deps = edges;
        }
    }
}

#[async_trait]
impl IngestStore for MemoryIngestStore {
    async fn create_upload(
        &self,
        mut upload: StagedUpload,
    ) -> Result<StagedUpload, IngestStoreError> {
        let mut m = self.inner.lock().expect("ingest lock");
        if m.by_sha.contains_key(&upload.content_sha256) {
            return Err(IngestStoreError::DuplicateChecksum);
        }
        m.next_id += 1;
        upload.id = m.next_id;
        m.by_sha.insert(upload.content_sha256.clone(), upload.id);
        m.by_id.insert(upload.id, upload.clone());
        Ok(upload)
    }

    async fn create_upload_for_intake(
        &self,
        mut upload: StagedUpload,
        spec: IntakeSpec,
    ) -> Result<StagedUpload, IngestStoreError> {
        let mut m = self.inner.lock().expect("ingest lock");
        if m.by_sha.contains_key(&upload.content_sha256) {
            return Err(IngestStoreError::DuplicateChecksum);
        }
        m.next_id += 1;
        upload.id = m.next_id;
        m.by_sha.insert(upload.content_sha256.clone(), upload.id);
        m.archived.insert(
            upload.id,
            ArchivedUpload {
                upload_id: upload.id,
                raw_bytes: spec.raw_bytes.clone(),
                sha256: upload.content_sha256.clone(),
                parser_version: Some(spec.parser_version.clone()),
                status: upload.status,
            },
        );
        m.intake_specs.insert(upload.id, spec);
        m.by_id.insert(upload.id, upload.clone());
        Ok(upload)
    }

    async fn get_upload(&self, id: i64) -> Result<StagedUpload, IngestStoreError> {
        let m = self.inner.lock().expect("ingest lock");
        m.by_id.get(&id).cloned().ok_or(IngestStoreError::NotFound)
    }

    async fn get_upload_by_checksum(
        &self,
        checksum: &str,
    ) -> Result<StagedUpload, IngestStoreError> {
        let m = self.inner.lock().expect("ingest lock");
        m.by_sha
            .get(checksum)
            .and_then(|id| m.by_id.get(id))
            .cloned()
            .ok_or(IngestStoreError::NotFound)
    }

    async fn staging_summary(
        &self,
        upload_id: i64,
    ) -> Result<Option<StagingSummary>, IngestStoreError> {
        let m = self.inner.lock().expect("ingest lock");
        if !m.by_id.contains_key(&upload_id) {
            return Err(IngestStoreError::NotFound);
        }
        let Some((dataset_code, schema_version, accepted)) = m.staged.get(&upload_id) else {
            return Ok(None);
        };
        let rejected_rows = m
            .rejected
            .get(&upload_id)
            .map_or(0, |rejected| rejected.len());
        Ok(Some(StagingSummary {
            dataset_code: dataset_code.clone(),
            schema_version: *schema_version,
            accepted_rows: accepted.len(),
            rejected_rows,
        }))
    }

    async fn intake_spec(
        &self,
        upload_id: i64,
    ) -> Result<Option<IntakeSpec>, IngestStoreError> {
        let m = self.inner.lock().expect("ingest lock");
        if !m.by_id.contains_key(&upload_id) {
            return Err(IngestStoreError::NotFound);
        }
        Ok(m.intake_specs.get(&upload_id).cloned())
    }

    async fn record_upload_review(
        &self,
        upload_id: i64,
        reviewed_by: i64,
        decision: &str,
        reason: &str,
        reviewed_at: i64,
    ) -> Result<UploadReviewDecision, IngestStoreError> {
        let mut m = self.inner.lock().expect("ingest lock");
        let upload = m.by_id.get(&upload_id).ok_or(IngestStoreError::NotFound)?;
        if upload.uploader_id == reviewed_by
            || !matches!(
                upload.status,
                UploadStatus::Staged | UploadStatus::Validated
            )
            || !matches!(decision, "approved" | "rejected")
            || !(3..=1000).contains(&reason.trim().chars().count())
        {
            return Err(IngestStoreError::Conflict);
        }
        let history = m.upload_reviews.entry(upload_id).or_default();
        let review = UploadReviewDecision {
            id: history.last().map_or(1, |last| last.id + 1),
            upload_id,
            decision: decision.to_string(),
            reason: reason.trim().to_string(),
            reviewed_by,
            reviewed_at,
        };
        history.push(review.clone());
        if let Some(upload) = m.by_id.get_mut(&upload_id) {
            upload.status = if decision == "approved" {
                UploadStatus::Validated
            } else {
                UploadStatus::Rejected
            };
        }
        Ok(review)
    }

    async fn has_approved_upload_review(&self, upload_id: i64) -> Result<bool, IngestStoreError> {
        let m = self.inner.lock().expect("ingest lock");
        if !m.by_id.contains_key(&upload_id) {
            return Err(IngestStoreError::NotFound);
        }
        Ok(m.upload_reviews
            .get(&upload_id)
            .and_then(|history| history.last())
            .is_some_and(|review| review.decision == "approved"))
    }

    async fn set_status(&self, id: i64, status: UploadStatus) -> Result<(), IngestStoreError> {
        let mut m = self.inner.lock().expect("ingest lock");
        let u = m.by_id.get_mut(&id).ok_or(IngestStoreError::NotFound)?;
        u.status = status;
        Ok(())
    }

    async fn transition_from(
        &self,
        id: i64,
        from: &[UploadStatus],
        to: UploadStatus,
    ) -> Result<bool, IngestStoreError> {
        let mut m = self.inner.lock().expect("ingest lock");
        let u = m.by_id.get_mut(&id).ok_or(IngestStoreError::NotFound)?;
        if !from.contains(&u.status) {
            return Ok(false);
        }
        u.status = to;
        Ok(true)
    }

    async fn upload_reviews(
        &self,
        upload_id: i64,
    ) -> Result<Vec<UploadReviewDecision>, IngestStoreError> {
        let m = self.inner.lock().expect("ingest lock");
        if !m.by_id.contains_key(&upload_id) {
            return Err(IngestStoreError::NotFound);
        }
        Ok(m.upload_reviews
            .get(&upload_id)
            .cloned()
            .unwrap_or_default())
    }

    async fn stage_batch(
        &self,
        upload_id: i64,
        dataset_code: &str,
        schema_version: i32,
        accepted: Vec<(i32, serde_json::Value)>,
        rejected: Vec<RejectedRow>,
    ) -> Result<(), IngestStoreError> {
        let mut m = self.inner.lock().expect("ingest lock");
        if !m.by_id.contains_key(&upload_id) {
            return Err(IngestStoreError::NotFound);
        }
        if m.staged
            .get(&upload_id)
            .is_some_and(|(existing_dataset, existing_version, _)| {
                existing_dataset != dataset_code || *existing_version != schema_version
            })
        {
            return Err(IngestStoreError::Conflict);
        }
        m.staged.insert(
            upload_id,
            (dataset_code.to_string(), schema_version, accepted),
        );
        m.rejected.insert(upload_id, rejected);
        Ok(())
    }

    async fn commit_version(
        &self,
        commit: CommitVersion,
    ) -> Result<VersionRecord, IngestStoreError> {
        let mut m = self.inner.lock().expect("ingest lock");
        let (status, class) = m
            .by_id
            .get(&commit.upload_id)
            .map(|u| (u.status, u.classification))
            .ok_or(IngestStoreError::NotFound)?;
        if status != UploadStatus::Staged && status != UploadStatus::Validated {
            return Err(IngestStoreError::Conflict);
        }
        if !m
            .upload_reviews
            .get(&commit.upload_id)
            .and_then(|history| history.last())
            .is_some_and(|review| review.decision == "approved")
        {
            return Err(IngestStoreError::Conflict);
        }
        let (staged_code, schema_version, rows) = m
            .staged
            .get(&commit.upload_id)
            .cloned()
            .ok_or(IngestStoreError::Conflict)?;
        if staged_code != commit.dataset_code
            || schema_version != commit.schema_version
            || rows.is_empty()
        {
            return Err(IngestStoreError::Conflict);
        }
        let version_no = m
            .versions
            .iter()
            .filter(|v| v.dataset_code == commit.dataset_code)
            .map(|v| v.version_no)
            .max()
            .unwrap_or(0)
            + 1;
        let accepted_rows = rows.len();
        let (source_sha256, source_id) = m
            .by_id
            .get(&commit.upload_id)
            .map(|source| (source.content_sha256.clone(), source.source_id))
            .ok_or(IngestStoreError::NotFound)?;
        m.versions.push(StoredVersion {
            dataset_code: commit.dataset_code.clone(),
            version_no,
            schema_version,
            source_upload_id: commit.upload_id,
            source_sha256: source_sha256.clone(),
            source_id,
            classification: class,
            coverage_unit_id: commit.coverage_unit_id,
            known_as_of: commit.known_as_of,
            rows,
        });
        let inputs = m
            .deps
            .iter()
            .filter(|(_, downstream)| downstream == &commit.dataset_code)
            .filter_map(|(upstream, _)| {
                m.active_versions
                    .get(upstream)
                    .and_then(|v| *v)
                    .map(|v| (upstream.clone(), v))
            })
            .collect();
        m.lineage
            .insert((commit.dataset_code.clone(), version_no), inputs);
        m.active_versions
            .insert(commit.dataset_code.clone(), Some(version_no));
        if let Some(u) = m.by_id.get_mut(&commit.upload_id) {
            u.status = UploadStatus::Published;
        }
        Ok(VersionRecord {
            dataset_code: commit.dataset_code,
            version_no,
            schema_version,
            source_upload_id: commit.upload_id,
            source_sha256,
            source_id,
            license_review_id: None,
            accepted_rows,
            known_as_of: commit.known_as_of,
        })
    }

    async fn read_version(
        &self,
        dataset_code: &str,
        version_no: i32,
    ) -> Result<Option<StoredVersion>, IngestStoreError> {
        let m = self.inner.lock().expect("ingest lock");
        Ok(m.versions
            .iter()
            .find(|v| v.dataset_code == dataset_code && v.version_no == version_no)
            .cloned())
    }

    async fn staged_accepted(
        &self,
        upload_id: i64,
    ) -> Result<Vec<(i32, serde_json::Value)>, IngestStoreError> {
        let m = self.inner.lock().expect("ingest lock");
        Ok(m.staged
            .get(&upload_id)
            .map(|(_, _, rows)| rows.clone())
            .unwrap_or_default())
    }

    async fn latest_version_rows(
        &self,
        dataset_code: &str,
    ) -> Result<Vec<(i32, serde_json::Value)>, IngestStoreError> {
        let m = self.inner.lock().expect("ingest lock");
        let active = m.active_versions.get(dataset_code).copied().flatten();
        Ok(active
            .and_then(|version_no| {
                m.versions.iter().find(|version| {
                    version.dataset_code == dataset_code && version.version_no == version_no
                })
            })
            .map(|version| version.rows.clone())
            .unwrap_or_default())
    }

    async fn dependency_edges(&self) -> Result<Vec<(String, String)>, IngestStoreError> {
        let m = self.inner.lock().expect("ingest lock");
        Ok(m.deps.clone())
    }

    async fn has_quality_exception(&self, upload_id: i64) -> Result<bool, IngestStoreError> {
        Ok(self
            .inner
            .lock()
            .expect("ingest lock")
            .exceptions
            .contains(&upload_id))
    }

    async fn record_quality_report(
        &self,
        upload_id: i64,
        report: &QualityReport,
        _exception_recorded: bool,
    ) -> Result<(), IngestStoreError> {
        self.inner
            .lock()
            .expect("ingest lock")
            .reports
            .push((upload_id, report.clone()));
        Ok(())
    }

    async fn record_quality_exception(
        &self,
        upload_id: i64,
        approver_id: i64,
        _reason: &str,
        _threshold: f64,
    ) -> Result<(), IngestStoreError> {
        let mut m = self.inner.lock().expect("ingest lock");
        let uploader = m
            .by_id
            .get(&upload_id)
            .map(|u| u.uploader_id)
            .ok_or(IngestStoreError::NotFound)?;
        if uploader == approver_id {
            return Err(IngestStoreError::Conflict);
        }
        if !m.reports.iter().any(|(id, _)| *id == upload_id) {
            return Err(IngestStoreError::Conflict);
        }
        m.exceptions.insert(upload_id);
        Ok(())
    }

    async fn quarantined_rows(&self, upload_id: i64) -> Result<Vec<RejectedRow>, IngestStoreError> {
        let m = self.inner.lock().expect("ingest lock");
        if !m.by_id.contains_key(&upload_id) {
            return Err(IngestStoreError::NotFound);
        }
        Ok(m.rejected.get(&upload_id).cloned().unwrap_or_default())
    }

    async fn schema(&self, dataset_code: &str) -> Result<Option<DatasetSchema>, IngestStoreError> {
        Ok(
            crate::ingest::schema::definition_for(dataset_code).map(|definition| DatasetSchema {
                dataset_code: dataset_code.to_string(),
                schema_version: 1,
                definition,
            }),
        )
    }

    async fn active_version(&self, dataset_code: &str) -> Result<Option<i32>, IngestStoreError> {
        let m = self.inner.lock().expect("ingest lock");
        if !m.versions.iter().any(|v| v.dataset_code == dataset_code) {
            return Err(IngestStoreError::NotFound);
        }
        Ok(m.active_versions.get(dataset_code).copied().flatten())
    }

    async fn set_active_version(
        &self,
        dataset_code: &str,
        version_no: Option<i32>,
        _changed_by: i64,
        _reason: &str,
    ) -> Result<Option<i32>, IngestStoreError> {
        let mut m = self.inner.lock().expect("ingest lock");
        let exists = m
            .versions
            .iter()
            .any(|v| v.dataset_code == dataset_code && Some(v.version_no) == version_no);
        if version_no.is_some() && !exists {
            return Err(IngestStoreError::NotFound);
        }
        let current = m.active_versions.get(dataset_code).copied().flatten();
        if current == version_no {
            return Ok(current);
        }
        if current.is_none() && version_no.is_none() {
            return Err(IngestStoreError::Conflict);
        }
        m.active_versions
            .insert(dataset_code.to_string(), version_no);
        Ok(version_no)
    }

    async fn lineage(
        &self,
        dataset_code: &str,
        version_no: i32,
    ) -> Result<Option<DatasetLineage>, IngestStoreError> {
        let m = self.inner.lock().expect("ingest lock");
        let Some(version) = m
            .versions
            .iter()
            .find(|v| v.dataset_code == dataset_code && v.version_no == version_no)
        else {
            return Ok(None);
        };
        let source = m
            .by_id
            .get(&version.source_upload_id)
            .ok_or(IngestStoreError::NotFound)?;
        let inputs = m
            .lineage
            .get(&(dataset_code.to_string(), version_no))
            .into_iter()
            .flatten()
            .map(|(dataset_code, version_no)| LineageInput {
                dataset_code: dataset_code.clone(),
                version_no: *version_no,
            })
            .collect();
        Ok(Some(DatasetLineage {
            dataset_code: dataset_code.to_string(),
            version_no,
            schema_version: version.schema_version,
            parser_version: m
                .intake_specs
                .get(&version.source_upload_id)
                .map(|spec| spec.parser_version.clone()),
            source_upload_id: version.source_upload_id,
            source_filename: source.filename.clone(),
            source_sha256: version.source_sha256.clone(),
            source_id: version.source_id,
            license_review_id: None,
            inputs,
        }))
    }

    async fn source_license_allows(
        &self,
        upload_id: i64,
        _dataset_code: &str,
    ) -> Result<bool, IngestStoreError> {
        let m = self.inner.lock().expect("ingest lock");
        m.by_id.get(&upload_id).ok_or(IngestStoreError::NotFound)?;
        Ok(false)
    }

    async fn archived_upload(
        &self,
        upload_id: i64,
    ) -> Result<Option<ArchivedUpload>, IngestStoreError> {
        let m = self.inner.lock().expect("ingest lock");
        m.by_id.get(&upload_id).ok_or(IngestStoreError::NotFound)?;
        Ok(m.archived.get(&upload_id).cloned())
    }

    async fn record_parser_version(
        &self,
        upload_id: i64,
        parser_version: &str,
    ) -> Result<(), IngestStoreError> {
        let mut m = self.inner.lock().expect("ingest lock");
        m.by_id.get(&upload_id).ok_or(IngestStoreError::NotFound)?;
        if let Some(spec) = m.intake_specs.get_mut(&upload_id) {
            spec.parser_version = parser_version.to_string();
        }
        if let Some(archive) = m.archived.get_mut(&upload_id) {
            archive.parser_version = Some(parser_version.to_string());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn duplicate_checksum() {
        let store = MemoryIngestStore::new();
        let u = StagedUpload {
            id: 0,
            uploader_id: 1,
            source_id: None,
            filename: "a.csv".into(),
            content_sha256: "abc".into(),
            byte_size: 10,
            status: UploadStatus::Staged,
            classification: DataClass::Internal,
            row_count: 1,
        };
        store.create_upload(u.clone()).await.unwrap();
        assert_eq!(
            store.create_upload(u).await.unwrap_err(),
            IngestStoreError::DuplicateChecksum
        );
    }
}
