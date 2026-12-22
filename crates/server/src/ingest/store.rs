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

/// Request to publish a staged upload as the next version of a dataset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitVersion {
    pub upload_id: i64,
    pub publisher_id: i64,
    pub dataset_code: String,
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
    pub accepted_rows: usize,
    pub known_as_of: i64,
}

/// A published, immutable version with its accepted rows in row order.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredVersion {
    pub dataset_code: String,
    pub version_no: i32,
    pub classification: DataClass,
    pub coverage_unit_id: Option<i64>,
    /// Ingestion time of the version (unix seconds).
    pub known_as_of: i64,
    pub rows: Vec<(i32, serde_json::Value)>,
}

#[async_trait]
pub trait IngestStore: Send + Sync {
    async fn create_upload(&self, upload: StagedUpload) -> Result<StagedUpload, IngestStoreError>;
    async fn get_upload(&self, id: i64) -> Result<StagedUpload, IngestStoreError>;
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
        self.stage_batch(upload_id, dataset_code, rows, Vec::new())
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
    staged: HashMap<i64, (String, Vec<(i32, serde_json::Value)>)>,
    rejected: HashMap<i64, Vec<RejectedRow>>,
    versions: Vec<StoredVersion>,
    exceptions: HashSet<i64>,
    reports: Vec<(i64, QualityReport)>,
    deps: Vec<(String, String)>,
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

    async fn get_upload(&self, id: i64) -> Result<StagedUpload, IngestStoreError> {
        let m = self.inner.lock().expect("ingest lock");
        m.by_id.get(&id).cloned().ok_or(IngestStoreError::NotFound)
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

    async fn stage_batch(
        &self,
        upload_id: i64,
        dataset_code: &str,
        accepted: Vec<(i32, serde_json::Value)>,
        rejected: Vec<RejectedRow>,
    ) -> Result<(), IngestStoreError> {
        let mut m = self.inner.lock().expect("ingest lock");
        if !m.by_id.contains_key(&upload_id) {
            return Err(IngestStoreError::NotFound);
        }
        m.staged
            .insert(upload_id, (dataset_code.to_string(), accepted));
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
        let (staged_code, rows) = m
            .staged
            .get(&commit.upload_id)
            .cloned()
            .ok_or(IngestStoreError::Conflict)?;
        if staged_code != commit.dataset_code || rows.is_empty() {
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
        m.versions.push(StoredVersion {
            dataset_code: commit.dataset_code.clone(),
            version_no,
            classification: class,
            coverage_unit_id: commit.coverage_unit_id,
            known_as_of: commit.known_as_of,
            rows,
        });
        if let Some(u) = m.by_id.get_mut(&commit.upload_id) {
            u.status = UploadStatus::Published;
        }
        Ok(VersionRecord {
            dataset_code: commit.dataset_code,
            version_no,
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
            .map(|(_, rows)| rows.clone())
            .unwrap_or_default())
    }

    async fn latest_version_rows(
        &self,
        dataset_code: &str,
    ) -> Result<Vec<(i32, serde_json::Value)>, IngestStoreError> {
        let m = self.inner.lock().expect("ingest lock");
        Ok(m.versions
            .iter()
            .filter(|v| v.dataset_code == dataset_code)
            .max_by_key(|v| v.version_no)
            .map(|v| v.rows.clone())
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
