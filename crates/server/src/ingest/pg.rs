//! PostgreSQL ingest store (`upload_sessions`, migration 0002 and 0015).

use async_trait::async_trait;
use nirapad_domain::classification::DataClass;
use tokio_postgres::error::SqlState;

use super::store::{IngestStore, IngestStoreError, StagedUpload, UploadStatus};
use crate::db::Db;

pub struct PgIngestStore {
    db: Db,
}

impl PgIngestStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    async fn conn(&self) -> Result<deadpool_postgres::Object, IngestStoreError> {
        self.db
            .get()
            .await
            .map_err(|_| IngestStoreError::Unavailable)
    }
}

fn status_str(s: UploadStatus) -> &'static str {
    match s {
        UploadStatus::Staged => "staged",
        UploadStatus::Validated => "validated",
        UploadStatus::Published => "published",
        UploadStatus::Rejected => "rejected",
    }
}

fn parse_status(s: &str) -> Result<UploadStatus, IngestStoreError> {
    match s {
        "staged" => Ok(UploadStatus::Staged),
        "validated" => Ok(UploadStatus::Validated),
        "published" => Ok(UploadStatus::Published),
        "rejected" => Ok(UploadStatus::Rejected),
        _ => Err(IngestStoreError::Unavailable),
    }
}

fn class_str(c: DataClass) -> &'static str {
    match c {
        DataClass::Public => "public",
        DataClass::Internal => "internal",
        DataClass::Restricted => "restricted",
        DataClass::Sensitive => "sensitive",
    }
}

fn parse_class(s: &str) -> Result<DataClass, IngestStoreError> {
    match s {
        "public" => Ok(DataClass::Public),
        "internal" => Ok(DataClass::Internal),
        "restricted" => Ok(DataClass::Restricted),
        "sensitive" => Ok(DataClass::Sensitive),
        _ => Err(IngestStoreError::Unavailable),
    }
}

fn from_row(r: &tokio_postgres::Row) -> Result<StagedUpload, IngestStoreError> {
    Ok(StagedUpload {
        id: r.get("id"),
        uploader_id: r.get("uploader_id"),
        filename: r.get("filename"),
        content_sha256: r.get("content_sha256"),
        byte_size: r.get::<_, i64>("byte_size") as usize,
        status: parse_status(r.get::<_, &str>("status"))?,
        classification: parse_class(r.get::<_, &str>("classification"))?,
        row_count: r.get::<_, i32>("row_count") as usize,
    })
}

const COLS: &str =
    "id, uploader_id, filename, content_sha256, byte_size, status, classification, row_count";

#[async_trait]
impl IngestStore for PgIngestStore {
    async fn create_upload(&self, upload: StagedUpload) -> Result<StagedUpload, IngestStoreError> {
        let c = self.conn().await?;
        let row = c
            .query_one(
                "INSERT INTO upload_sessions
                    (uploader_id, filename, content_sha256, byte_size, status, classification, row_count)
                 VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
                &[
                    &upload.uploader_id,
                    &upload.filename,
                    &upload.content_sha256,
                    &(upload.byte_size as i64),
                    &status_str(upload.status),
                    &class_str(upload.classification),
                    &(upload.row_count as i32),
                ],
            )
            .await
            .map_err(|e| match e.code() {
                Some(c) if *c == SqlState::UNIQUE_VIOLATION => IngestStoreError::DuplicateChecksum,
                Some(c) if *c == SqlState::FOREIGN_KEY_VIOLATION => IngestStoreError::NotFound,
                _ => IngestStoreError::Unavailable,
            })?;
        self.get_upload(row.get(0)).await
    }

    async fn get_upload(&self, id: i64) -> Result<StagedUpload, IngestStoreError> {
        let c = self.conn().await?;
        let row = c
            .query_opt(
                &format!("SELECT {COLS} FROM upload_sessions WHERE id = $1"),
                &[&id],
            )
            .await
            .map_err(|_| IngestStoreError::Unavailable)?
            .ok_or(IngestStoreError::NotFound)?;
        from_row(&row)
    }

    async fn set_status(&self, id: i64, status: UploadStatus) -> Result<(), IngestStoreError> {
        let c = self.conn().await?;
        let n = c
            .execute(
                "UPDATE upload_sessions SET status = $2 WHERE id = $1",
                &[&id, &status_str(status)],
            )
            .await
            .map_err(|_| IngestStoreError::Unavailable)?;
        if n == 1 {
            Ok(())
        } else {
            Err(IngestStoreError::NotFound)
        }
    }

    async fn transition_from(
        &self,
        id: i64,
        from: &[UploadStatus],
        to: UploadStatus,
    ) -> Result<bool, IngestStoreError> {
        let c = self.conn().await?;
        let from: Vec<&str> = from.iter().map(|s| status_str(*s)).collect();
        let n = c
            .execute(
                "UPDATE upload_sessions
                    SET status = $2, published_at = CASE WHEN $2 = 'published' THEN now() ELSE published_at END
                  WHERE id = $1 AND status = ANY($3)",
                &[&id, &status_str(to), &from],
            )
            .await
            .map_err(|_| IngestStoreError::Unavailable)?;
        if n == 0 {
            // Distinguish a missing upload from a status that is not in `from`.
            c.query_opt("SELECT 1 FROM upload_sessions WHERE id = $1", &[&id])
                .await
                .map_err(|_| IngestStoreError::Unavailable)?
                .ok_or(IngestStoreError::NotFound)?;
            return Ok(false);
        }
        Ok(true)
    }

    async fn stage_batch(
        &self,
        upload_id: i64,
        dataset_code: &str,
        accepted: Vec<(i32, serde_json::Value)>,
        rejected: Vec<super::store::RejectedRow>,
    ) -> Result<(), IngestStoreError> {
        let mut c = self.conn().await?;
        let tx = c.transaction().await.map_err(unavailable)?;
        let n = tx
            .execute(
                "UPDATE upload_sessions SET staged_dataset_code = $2
                  WHERE id = $1 AND status = ANY($3)",
                &[&upload_id, &dataset_code, &vec!["staged", "validated"]],
            )
            .await
            .map_err(unavailable)?;
        if n == 0 {
            return Err(IngestStoreError::Conflict);
        }
        tx.execute(
            "DELETE FROM staged_rows WHERE upload_id = $1",
            &[&upload_id],
        )
        .await
        .map_err(unavailable)?;
        for (row_no, payload) in accepted {
            let text = payload.to_string();
            tx.execute(
                "INSERT INTO staged_rows (upload_id, row_number, payload)
                 VALUES ($1, $2, $3::text::jsonb)",
                &[&upload_id, &row_no, &text],
            )
            .await
            .map_err(unavailable)?;
        }
        for row in rejected {
            let text = row.payload.to_string();
            let reasons = serde_json::Value::Array(
                row.reasons
                    .into_iter()
                    .map(serde_json::Value::String)
                    .collect(),
            )
            .to_string();
            tx.execute(
                "INSERT INTO staged_rows (upload_id, row_number, payload, validation_errors)
                 VALUES ($1, $2, $3::text::jsonb, $4::text::jsonb)",
                &[&upload_id, &row.row_no, &text, &reasons],
            )
            .await
            .map_err(unavailable)?;
        }
        tx.commit().await.map_err(unavailable)?;
        Ok(())
    }

    async fn commit_version(
        &self,
        commit: super::store::CommitVersion,
    ) -> Result<super::store::VersionRecord, IngestStoreError> {
        let mut c = self.conn().await?;
        let tx = c.transaction().await.map_err(unavailable)?;
        // Compare-and-set: the upload leaves staged/validated exactly once, and only for the
        // dataset it was validated against.
        let moved = tx
            .query_opt(
                "UPDATE upload_sessions
                    SET status = 'published', published_at = now(), published_by = $2
                  WHERE id = $1 AND status = ANY($3) AND staged_dataset_code = $4
                  RETURNING classification",
                &[
                    &commit.upload_id,
                    &commit.publisher_id,
                    &vec!["staged", "validated"],
                    &commit.dataset_code,
                ],
            )
            .await
            .map_err(unavailable)?
            .ok_or(IngestStoreError::Conflict)?;
        let class: String = moved.get(0);
        let dataset_id: i64 = tx
            .query_one(
                "INSERT INTO datasets (code, title, classification)
                 VALUES ($1, $1, $2)
                 ON CONFLICT (code) DO UPDATE SET code = EXCLUDED.code
                 RETURNING id",
                &[&commit.dataset_code, &class],
            )
            .await
            .map_err(unavailable)?
            .get(0);
        let version_no: i32 = tx
            .query_one(
                "SELECT COALESCE(MAX(version_no), 0) + 1 FROM dataset_versions WHERE dataset_id = $1",
                &[&dataset_id],
            )
            .await
            .map_err(unavailable)?
            .get(0);
        let staged = tx
            .query(
                "SELECT row_number, payload::text FROM staged_rows
                  WHERE upload_id = $1 AND validation_errors IS NULL
                  ORDER BY row_number",
                &[&commit.upload_id],
            )
            .await
            .map_err(unavailable)?;
        if staged.is_empty() {
            return Err(IngestStoreError::Conflict);
        }
        let accepted = staged.len() as i32;
        let valid_from: Option<i64> = commit.valid.map(|w| w.from_utc);
        let valid_to: Option<i64> = commit.valid.and_then(|w| w.to_utc);
        let version_id: i64 = tx
            .query_one(
                "INSERT INTO dataset_versions
                    (dataset_id, version_no, upload_id, classification, coverage_unit_id, accepted_rows, published_by,
                     valid_from, valid_to, zone, known_as_of)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING id",
                &[
                    &dataset_id,
                    &version_no,
                    &commit.upload_id,
                    &class,
                    &commit.coverage_unit_id,
                    &accepted,
                    &commit.publisher_id,
                    &valid_from,
                    &valid_to,
                    &commit.zone,
                    &commit.known_as_of,
                ],
            )
            .await
            .map_err(unavailable)?
            .get(0);
        for row in &staged {
            let row_no: i32 = row.get(0);
            let payload: String = row.get(1);
            tx.execute(
                "INSERT INTO dataset_version_rows (version_id, row_number, payload)
                 VALUES ($1, $2, $3::text::jsonb)",
                &[&version_id, &row_no, &payload],
            )
            .await
            .map_err(unavailable)?;
        }
        tx.commit().await.map_err(unavailable)?;
        Ok(super::store::VersionRecord {
            dataset_code: commit.dataset_code,
            version_no,
            accepted_rows: staged.len(),
            known_as_of: commit.known_as_of,
        })
    }

    async fn read_version(
        &self,
        dataset_code: &str,
        version_no: i32,
    ) -> Result<Option<super::store::StoredVersion>, IngestStoreError> {
        let c = self.conn().await?;
        let rows = c
            .query(
                "SELECT v.classification, v.coverage_unit_id, r.row_number, r.payload::text, v.known_as_of
                   FROM dataset_versions v
                   JOIN datasets d ON d.id = v.dataset_id
                   JOIN dataset_version_rows r ON r.version_id = v.id
                  WHERE d.code = $1 AND v.version_no = $2
                  ORDER BY r.row_number",
                &[&dataset_code, &version_no],
            )
            .await
            .map_err(unavailable)?;
        let Some(first) = rows.first() else {
            return Ok(None);
        };
        let classification = parse_class(&first.get::<_, String>(0))?;
        let coverage_unit_id: Option<i64> = first.get(1);
        let known_as_of: i64 = first.get(4);
        let mut out = Vec::with_capacity(rows.len());
        for r in &rows {
            let row_no: i32 = r.get(2);
            let text: String = r.get(3);
            let value = serde_json::from_str(&text).map_err(|_| IngestStoreError::Unavailable)?;
            out.push((row_no, value));
        }
        Ok(Some(super::store::StoredVersion {
            dataset_code: dataset_code.to_string(),
            version_no,
            classification,
            coverage_unit_id,
            known_as_of,
            rows: out,
        }))
    }

    async fn staged_accepted(
        &self,
        upload_id: i64,
    ) -> Result<Vec<(i32, serde_json::Value)>, IngestStoreError> {
        let c = self.conn().await?;
        let rows = c
            .query(
                "SELECT row_number, payload::text FROM staged_rows
                  WHERE upload_id = $1 AND validation_errors IS NULL
                  ORDER BY row_number",
                &[&upload_id],
            )
            .await
            .map_err(unavailable)?;
        parse_rows(&rows)
    }

    async fn latest_version_rows(
        &self,
        dataset_code: &str,
    ) -> Result<Vec<(i32, serde_json::Value)>, IngestStoreError> {
        let c = self.conn().await?;
        let rows = c
            .query(
                "SELECT r.row_number, r.payload::text
                   FROM datasets d
                   JOIN dataset_versions v ON v.dataset_id = d.id
                   JOIN dataset_version_rows r ON r.version_id = v.id
                  WHERE d.code = $1
                    AND v.version_no = (SELECT MAX(v2.version_no)
                                          FROM dataset_versions v2
                                         WHERE v2.dataset_id = d.id)
                  ORDER BY r.row_number",
                &[&dataset_code],
            )
            .await
            .map_err(unavailable)?;
        parse_rows(&rows)
    }

    async fn dependency_edges(&self) -> Result<Vec<(String, String)>, IngestStoreError> {
        let c = self.conn().await?;
        let rows = c
            .query(
                "SELECT upstream_code, downstream_code FROM dataset_dependencies ORDER BY 1, 2",
                &[],
            )
            .await
            .map_err(unavailable)?;
        Ok(rows.iter().map(|r| (r.get(0), r.get(1))).collect())
    }

    async fn has_quality_exception(&self, upload_id: i64) -> Result<bool, IngestStoreError> {
        let c = self.conn().await?;
        let subject = format!("upload:{upload_id}");
        Ok(c.query_opt(
            "SELECT 1 FROM quality_exceptions WHERE subject_ref = $1",
            &[&subject],
        )
        .await
        .map_err(unavailable)?
        .is_some())
    }

    async fn record_quality_report(
        &self,
        upload_id: i64,
        report: &nirapad_domain::subsystems::gunavatta::QualityReport,
        exception_recorded: bool,
    ) -> Result<(), IngestStoreError> {
        let c = self.conn().await?;
        let findings =
            serde_json::to_value(&report.findings).map_err(|_| IngestStoreError::Unavailable)?;
        c.execute(
            "INSERT INTO quality_reports
                (upload_id, score, blocks_publish, exception_recorded, findings)
             VALUES ($1, $2, $3, $4, $5)",
            &[
                &upload_id,
                &report.score,
                &report.blocks_publish,
                &exception_recorded,
                &findings,
            ],
        )
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn record_quality_exception(
        &self,
        upload_id: i64,
        approver_id: i64,
        reason: &str,
        threshold: f64,
    ) -> Result<(), IngestStoreError> {
        let c = self.conn().await?;
        let subject = format!("upload:{upload_id}");
        // Score comes from the latest report; no report means no row, which is a conflict.
        // The CHECK (requested_by <> approved_by) refuses a self-approved exception.
        let n = c
            .execute(
                "INSERT INTO quality_exceptions
                    (subject_ref, score, threshold, requested_by, approved_by, reason)
                 SELECT $1::text, q.score, $2::float8, u.uploader_id, $3::bigint, $4::text
                   FROM upload_sessions u
                   JOIN LATERAL (SELECT score FROM quality_reports
                                  WHERE upload_id = u.id ORDER BY id DESC LIMIT 1) q ON true
                  WHERE u.id = $5::bigint",
                &[&subject, &threshold, &approver_id, &reason, &upload_id],
            )
            .await
            .map_err(|e| match e.code() {
                Some(code) if *code == SqlState::CHECK_VIOLATION => IngestStoreError::Conflict,
                _ => IngestStoreError::Unavailable,
            })?;
        if n == 1 {
            Ok(())
        } else {
            Err(IngestStoreError::Conflict)
        }
    }
}

fn parse_rows(
    rows: &[tokio_postgres::Row],
) -> Result<Vec<(i32, serde_json::Value)>, IngestStoreError> {
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let row_no: i32 = r.get(0);
        let text: String = r.get(1);
        let value = serde_json::from_str(&text).map_err(|_| IngestStoreError::Unavailable)?;
        out.push((row_no, value));
    }
    Ok(out)
}

fn unavailable<E>(_: E) -> IngestStoreError {
    IngestStoreError::Unavailable
}
