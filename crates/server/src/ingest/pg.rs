//! PostgreSQL ingest store (`upload_sessions`, migration 0002 and 0015).

use async_trait::async_trait;
use nirapad_domain::classification::DataClass;
use tokio_postgres::error::SqlState;

use super::store::{IngestStore, IngestStoreError, IntakeSpec, StagedUpload, UploadStatus};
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
        source_id: r.get("source_id"),
        filename: r.get("filename"),
        content_sha256: r.get("content_sha256"),
        byte_size: r.get::<_, i64>("byte_size") as usize,
        status: parse_status(r.get::<_, &str>("status"))?,
        classification: parse_class(r.get::<_, &str>("classification"))?,
        row_count: r.get::<_, i32>("row_count") as usize,
    })
}

const COLS: &str =
    "id, uploader_id, source_id, filename, content_sha256, byte_size, status, classification, row_count";

#[async_trait]
impl IngestStore for PgIngestStore {
    async fn create_upload(&self, upload: StagedUpload) -> Result<StagedUpload, IngestStoreError> {
        let c = self.conn().await?;
        let row = c
            .query_one(
                "INSERT INTO upload_sessions
                    (uploader_id, source_id, filename, content_sha256, byte_size, status, classification, row_count)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
                &[
                    &upload.uploader_id,
                    &upload.source_id,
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

    async fn create_upload_for_intake(
        &self,
        upload: StagedUpload,
        spec: IntakeSpec,
    ) -> Result<StagedUpload, IngestStoreError> {
        let mut c = self.conn().await?;
        let tx = c.transaction().await.map_err(unavailable)?;
        let row = tx
            .query_one(
                "INSERT INTO upload_sessions
                    (uploader_id, source_id, filename, content_sha256, byte_size, status,
                     classification, row_count)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
                &[
                    &upload.uploader_id,
                    &upload.source_id,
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
        let upload_id: i64 = row.get(0);
        tx.execute(
            "INSERT INTO upload_intake_metadata
                (upload_id, dataset_code, schema_version, parser_version)
             VALUES ($1, $2, $3, $4)",
            &[
                &upload_id,
                &spec.dataset_code,
                &spec.schema_version,
                &spec.parser_version,
            ],
        )
        .await
        .map_err(unavailable)?;
        tx.execute(
            "INSERT INTO staged_uploads
                (upload_id, raw_bytes, sha256, parser_version, status)
             VALUES ($1, $2, $3, $4, $5)",
            &[
                &upload_id,
                &spec.raw_bytes,
                &upload.content_sha256,
                &spec.parser_version,
                &status_str(upload.status),
            ],
        )
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        self.get_upload(upload_id).await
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

    async fn get_upload_by_checksum(
        &self,
        checksum: &str,
    ) -> Result<StagedUpload, IngestStoreError> {
        let c = self.conn().await?;
        let row = c
            .query_opt(
                &format!("SELECT {COLS} FROM upload_sessions WHERE content_sha256 = $1"),
                &[&checksum],
            )
            .await
            .map_err(unavailable)?
            .ok_or(IngestStoreError::NotFound)?;
        from_row(&row)
    }

    async fn staging_summary(
        &self,
        upload_id: i64,
    ) -> Result<Option<super::store::StagingSummary>, IngestStoreError> {
        let c = self.conn().await?;
        let row = c
            .query_opt(
                "SELECT upload.staged_dataset_code, upload.staged_schema_version,
                        COUNT(staged.id) FILTER (WHERE staged.validation_errors IS NULL),
                        COUNT(staged.id) FILTER (WHERE staged.validation_errors IS NOT NULL)
                   FROM upload_sessions upload
                   LEFT JOIN staged_rows staged ON staged.upload_id = upload.id
                  WHERE upload.id = $1
                  GROUP BY upload.id",
                &[&upload_id],
            )
            .await
            .map_err(unavailable)?
            .ok_or(IngestStoreError::NotFound)?;
        let Some(dataset_code) = row.get::<_, Option<String>>(0) else {
            return Ok(None);
        };
        Ok(Some(super::store::StagingSummary {
            dataset_code,
            schema_version: row.get(1),
            accepted_rows: row.get::<_, i64>(2) as usize,
            rejected_rows: row.get::<_, i64>(3) as usize,
        }))
    }

    async fn intake_spec(
        &self,
        upload_id: i64,
    ) -> Result<Option<IntakeSpec>, IngestStoreError> {
        let c = self.conn().await?;
        let row = c
            .query_opt(
                "SELECT dataset_code, schema_version, parser_version
                   FROM upload_intake_metadata WHERE upload_id = $1",
                &[&upload_id],
            )
            .await
            .map_err(unavailable)?;
        let Some(row) = row else {
            c.query_opt("SELECT 1 FROM upload_sessions WHERE id = $1", &[&upload_id])
                .await
                .map_err(unavailable)?
                .ok_or(IngestStoreError::NotFound)?;
            return Ok(None);
        };
        let archived = c
            .query_opt(
                "SELECT raw_bytes FROM staged_uploads WHERE upload_id = $1",
                &[&upload_id],
            )
            .await
            .map_err(unavailable)?;
        let raw_bytes: Vec<u8> = archived
            .map(|r| r.get::<_, Vec<u8>>(0))
            .unwrap_or_default();
        Ok(Some(IntakeSpec {
            dataset_code: row.get(0),
            schema_version: row.get(1),
            parser_version: row.get(2),
            raw_bytes,
        }))
    }

    async fn record_upload_review(
        &self,
        upload_id: i64,
        reviewed_by: i64,
        decision: &str,
        reason: &str,
        reviewed_at: i64,
    ) -> Result<super::store::UploadReviewDecision, IngestStoreError> {
        if !matches!(decision, "approved" | "rejected")
            || !(3..=1000).contains(&reason.trim().chars().count())
        {
            return Err(IngestStoreError::Conflict);
        }
        let mut c = self.conn().await?;
        let tx = c.transaction().await.map_err(unavailable)?;
        let upload = tx
            .query_opt(
                "SELECT uploader_id, status FROM upload_sessions WHERE id = $1 FOR UPDATE",
                &[&upload_id],
            )
            .await
            .map_err(unavailable)?
            .ok_or(IngestStoreError::NotFound)?;
        let uploader_id: i64 = upload.get(0);
        let status: &str = upload.get(1);
        if uploader_id == reviewed_by || !matches!(status, "staged" | "validated") {
            return Err(IngestStoreError::Conflict);
        }
        let review = tx
            .query_one(
                "INSERT INTO upload_review_decisions
                    (upload_id, decision, reason, reviewed_by, reviewed_at)
                 VALUES ($1, $2, $3, $4, $5)
                 RETURNING id",
                &[
                    &upload_id,
                    &decision,
                    &reason.trim(),
                    &reviewed_by,
                    &reviewed_at,
                ],
            )
            .await
            .map_err(|error| {
                if error.code() == Some(&SqlState::RAISE_EXCEPTION) {
                    IngestStoreError::Conflict
                } else {
                    unavailable(error)
                }
            })?;
        tx.execute(
            "UPDATE upload_sessions SET status = $2 WHERE id = $1",
            &[
                &upload_id,
                &if decision == "approved" {
                    "validated"
                } else {
                    "rejected"
                },
            ],
        )
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(super::store::UploadReviewDecision {
            id: review.get(0),
            upload_id,
            decision: decision.to_string(),
            reason: reason.trim().to_string(),
            reviewed_by,
            reviewed_at,
        })
    }

    async fn upload_reviews(
        &self,
        upload_id: i64,
    ) -> Result<Vec<super::store::UploadReviewDecision>, IngestStoreError> {
        let c = self.conn().await?;
        c.query_opt("SELECT 1 FROM upload_sessions WHERE id = $1", &[&upload_id])
            .await
            .map_err(unavailable)?
            .ok_or(IngestStoreError::NotFound)?;
        let rows = c
            .query(
                "SELECT id, upload_id, decision, reason, reviewed_by, reviewed_at
                   FROM upload_review_decisions
                  WHERE upload_id = $1 ORDER BY id",
                &[&upload_id],
            )
            .await
            .map_err(unavailable)?;
        Ok(rows
            .into_iter()
            .map(|row| super::store::UploadReviewDecision {
                id: row.get(0),
                upload_id: row.get(1),
                decision: row.get(2),
                reason: row.get(3),
                reviewed_by: row.get(4),
                reviewed_at: row.get(5),
            })
            .collect())
    }

    async fn has_approved_upload_review(&self, upload_id: i64) -> Result<bool, IngestStoreError> {
        let c = self.conn().await?;
        c.query_opt(
            "SELECT decision FROM upload_review_decisions
              WHERE upload_id = $1 ORDER BY id DESC LIMIT 1",
            &[&upload_id],
        )
        .await
        .map(|row| row.is_some_and(|row| row.get::<_, &str>(0) == "approved"))
        .map_err(unavailable)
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
        schema_version: i32,
        accepted: Vec<(i32, serde_json::Value)>,
        rejected: Vec<super::store::RejectedRow>,
    ) -> Result<(), IngestStoreError> {
        let mut c = self.conn().await?;
        let tx = c.transaction().await.map_err(unavailable)?;
        let n = tx
            .execute(
                "UPDATE upload_sessions
                    SET staged_dataset_code = $2, staged_schema_version = $3
                  WHERE id = $1 AND status = ANY($4)
                    AND (staged_dataset_code IS NULL
                         OR (staged_dataset_code = $2 AND staged_schema_version = $3))",
                &[
                    &upload_id,
                    &dataset_code,
                    &schema_version,
                    &vec!["staged", "validated"],
                ],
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
                    AND staged_schema_version = $5
                  RETURNING classification, source_id",
                &[
                    &commit.upload_id,
                    &commit.publisher_id,
                    &vec!["staged", "validated"],
                    &commit.dataset_code,
                    &commit.schema_version,
                ],
            )
            .await
            .map_err(unavailable)?
            .ok_or(IngestStoreError::Conflict)?;
        let class: String = moved.get(0);
        let source_id: Option<i64> = moved.get(1);
        let review = tx
            .query_opt(
                "SELECT decision FROM upload_review_decisions
                  WHERE upload_id = $1 ORDER BY id DESC LIMIT 1",
                &[&commit.upload_id],
            )
            .await
            .map_err(unavailable)?
            .ok_or(IngestStoreError::Conflict)?;
        if review.get::<_, &str>(0) != "approved" {
            return Err(IngestStoreError::Conflict);
        }
        let license_review_id = if let Some(source_id) = source_id {
            tx.query_opt(
                "SELECT id FROM acquisition_sources WHERE id = $1 FOR SHARE",
                &[&source_id],
            )
            .await
            .map_err(unavailable)?
            .ok_or(IngestStoreError::Conflict)?;
            let review = tx
                .query_opt(
                    "SELECT id, status FROM acquisition_source_license_reviews
                      WHERE source_id = $1 AND dataset_code = $2
                      ORDER BY id DESC LIMIT 1",
                    &[&source_id, &commit.dataset_code],
                )
                .await
                .map_err(unavailable)?
                .ok_or(IngestStoreError::Conflict)?;
            if review.get::<_, &str>(1) != "approved" {
                return Err(IngestStoreError::Conflict);
            }
            Some(review.get::<_, i64>(0))
        } else {
            None
        };
        if source_id.is_none() {
            return Err(IngestStoreError::Conflict);
        }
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
                     valid_from, valid_to, zone, known_as_of, schema_version, source_id, license_review_id)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14) RETURNING id",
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
                    &commit.schema_version,
                    &source_id,
                    &license_review_id,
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
        tx.execute(
            "INSERT INTO dataset_version_lineage (output_version_id, input_version_id)
             SELECT $1, active.active_version_id
               FROM dataset_dependencies dependency
               JOIN datasets upstream ON upstream.code = dependency.upstream_code
               JOIN dataset_active_versions active
             ON active.dataset_id = upstream.id AND active.status = 'active'
              WHERE dependency.downstream_code = $2
             ON CONFLICT DO NOTHING",
            &[&version_id, &commit.dataset_code],
        )
        .await
        .map_err(unavailable)?;
        let previous = tx
            .query_opt(
                "SELECT active_version_id FROM dataset_active_versions
              WHERE dataset_id = $1 FOR UPDATE",
                &[&dataset_id],
            )
            .await
            .map_err(unavailable)?
            .and_then(|row| row.get::<_, Option<i64>>(0));
        tx.execute(
            "INSERT INTO dataset_active_version_events
            (dataset_id, previous_version_id, next_version_id, action, reason, changed_by)
             VALUES ($1, $2, $3, 'publish', 'dataset version published', $4)",
            &[&dataset_id, &previous, &version_id, &commit.publisher_id],
        )
        .await
        .map_err(unavailable)?;
        tx.execute(
            "INSERT INTO dataset_active_versions
            (dataset_id, active_version_id, status, changed_by, reason)
             VALUES ($1, $2, 'active', $3, 'dataset version published')
             ON CONFLICT (dataset_id) DO UPDATE
            SET active_version_id = EXCLUDED.active_version_id,
                status = EXCLUDED.status,
                changed_by = EXCLUDED.changed_by,
                changed_at = now(),
                reason = EXCLUDED.reason",
            &[&dataset_id, &version_id, &commit.publisher_id],
        )
        .await
        .map_err(unavailable)?;
        let source_sha256: String = tx
            .query_one(
                "SELECT content_sha256 FROM upload_sessions WHERE id = $1",
                &[&commit.upload_id],
            )
            .await
            .map_err(unavailable)?
            .get(0);
        tx.commit().await.map_err(unavailable)?;
        Ok(super::store::VersionRecord {
            dataset_code: commit.dataset_code,
            version_no,
            schema_version: commit.schema_version,
            source_upload_id: commit.upload_id,
            source_sha256,
            source_id,
            license_review_id,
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
                "SELECT v.classification, v.coverage_unit_id, r.row_number, r.payload::text,
                        v.known_as_of, v.schema_version, v.upload_id, u.content_sha256, v.source_id
                   FROM dataset_versions v
                   JOIN datasets d ON d.id = v.dataset_id
                   JOIN upload_sessions u ON u.id = v.upload_id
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
        let schema_version: i32 = first.get(5);
        let source_upload_id: i64 = first.get(6);
        let source_sha256: String = first.get(7);
        let source_id: Option<i64> = first.get(8);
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
            schema_version,
            source_upload_id,
            source_sha256,
            source_id,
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
                   JOIN dataset_active_versions active
                     ON active.dataset_id = d.id AND active.status = 'active'
                   JOIN dataset_versions v ON v.id = active.active_version_id
                   JOIN dataset_version_rows r ON r.version_id = v.id
                  WHERE d.code = $1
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

    async fn quarantined_rows(
        &self,
        upload_id: i64,
    ) -> Result<Vec<super::store::RejectedRow>, IngestStoreError> {
        let c = self.conn().await?;
        if c.query_opt("SELECT 1 FROM upload_sessions WHERE id = $1", &[&upload_id])
            .await
            .map_err(unavailable)?
            .is_none()
        {
            return Err(IngestStoreError::NotFound);
        }
        let rows = c
            .query(
                "SELECT row_number, payload::text, validation_errors::text
                   FROM staged_rows
                  WHERE upload_id = $1 AND validation_errors IS NOT NULL
                  ORDER BY row_number",
                &[&upload_id],
            )
            .await
            .map_err(unavailable)?;
        rows.iter()
            .map(|row| {
                let payload = serde_json::from_str(&row.get::<_, String>(1))
                    .map_err(|_| IngestStoreError::Unavailable)?;
                let reasons = serde_json::from_str(&row.get::<_, String>(2))
                    .map_err(|_| IngestStoreError::Unavailable)?;
                Ok(super::store::RejectedRow {
                    row_no: row.get(0),
                    payload,
                    reasons,
                })
            })
            .collect()
    }

    async fn schema(
        &self,
        dataset_code: &str,
    ) -> Result<Option<super::store::DatasetSchema>, IngestStoreError> {
        let c = self.conn().await?;
        let row = c
            .query_opt(
                "SELECT schema_version, definition::text
                   FROM dataset_schema_registry
                  WHERE dataset_code = $1
                  ORDER BY schema_version DESC
                  LIMIT 1",
                &[&dataset_code],
            )
            .await
            .map_err(unavailable)?;
        row.map(|r| {
            let definition = serde_json::from_str(&r.get::<_, String>(1))
                .map_err(|_| IngestStoreError::Unavailable)?;
            Ok(super::store::DatasetSchema {
                dataset_code: dataset_code.to_string(),
                schema_version: r.get(0),
                definition,
            })
        })
        .transpose()
    }

    async fn active_version(&self, dataset_code: &str) -> Result<Option<i32>, IngestStoreError> {
        let c = self.conn().await?;
        let row = c
            .query_opt(
                "SELECT active.active_version_id, version.version_no
                   FROM datasets dataset
                   LEFT JOIN dataset_active_versions active ON active.dataset_id = dataset.id
                   LEFT JOIN dataset_versions version ON version.id = active.active_version_id
                  WHERE dataset.code = $1",
                &[&dataset_code],
            )
            .await
            .map_err(unavailable)?
            .ok_or(IngestStoreError::NotFound)?;
        let active_id: Option<i64> = row.get(0);
        let active_version: Option<i32> = row.get(1);
        if active_id.is_some() != active_version.is_some() {
            return Err(IngestStoreError::Unavailable);
        }
        Ok(active_version)
    }

    async fn set_active_version(
        &self,
        dataset_code: &str,
        version_no: Option<i32>,
        changed_by: i64,
        reason: &str,
    ) -> Result<Option<i32>, IngestStoreError> {
        let mut c = self.conn().await?;
        let tx = c.transaction().await.map_err(unavailable)?;
        let dataset_id: i64 = tx
            .query_opt(
                "SELECT id FROM datasets WHERE code = $1 FOR UPDATE",
                &[&dataset_code],
            )
            .await
            .map_err(unavailable)?
            .ok_or(IngestStoreError::NotFound)?
            .get(0);
        let previous = tx
            .query_opt(
                "SELECT active_version_id FROM dataset_active_versions
                  WHERE dataset_id = $1 FOR UPDATE",
                &[&dataset_id],
            )
            .await
            .map_err(unavailable)?
            .and_then(|row| row.get::<_, Option<i64>>(0));
        if previous.is_none() && version_no.is_none() {
            return Err(IngestStoreError::Conflict);
        }
        let next = if let Some(number) = version_no {
            Some(
                tx.query_opt(
                    "SELECT id FROM dataset_versions WHERE dataset_id = $1 AND version_no = $2",
                    &[&dataset_id, &number],
                )
                .await
                .map_err(unavailable)?
                .ok_or(IngestStoreError::NotFound)?
                .get::<_, i64>(0),
            )
        } else {
            None
        };
        if previous == next {
            tx.commit().await.map_err(unavailable)?;
            return Ok(version_no);
        }
        let action = if next.is_some() {
            "rollback"
        } else {
            "withdraw"
        };
        tx.execute(
            "INSERT INTO dataset_active_version_events
                (dataset_id, previous_version_id, next_version_id, action, reason, changed_by)
             VALUES ($1, $2, $3, $4, $5, $6)",
            &[&dataset_id, &previous, &next, &action, &reason, &changed_by],
        )
        .await
        .map_err(unavailable)?;
        tx.execute(
            "INSERT INTO dataset_active_versions
                (dataset_id, active_version_id, status, changed_by, reason)
             VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (dataset_id) DO UPDATE
                SET active_version_id = EXCLUDED.active_version_id,
                    status = EXCLUDED.status,
                    changed_by = EXCLUDED.changed_by,
                    changed_at = now(),
                    reason = EXCLUDED.reason",
            &[
                &dataset_id,
                &next,
                &if next.is_some() {
                    "active"
                } else {
                    "withdrawn"
                },
                &changed_by,
                &reason,
            ],
        )
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(version_no)
    }

    async fn lineage(
        &self,
        dataset_code: &str,
        version_no: i32,
    ) -> Result<Option<super::store::DatasetLineage>, IngestStoreError> {
        let c = self.conn().await?;
        let row = c
            .query_opt(
                "SELECT version.schema_version, version.upload_id, upload.filename,
                        upload.content_sha256, version.source_id, version.license_review_id,
                        intake.parser_version
                   FROM dataset_versions version
                   JOIN datasets dataset ON dataset.id = version.dataset_id
                   JOIN upload_sessions upload ON upload.id = version.upload_id
                   LEFT JOIN upload_intake_metadata intake ON intake.upload_id = upload.id
                  WHERE dataset.code = $1 AND version.version_no = $2",
                &[&dataset_code, &version_no],
            )
            .await
            .map_err(unavailable)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let inputs = c
            .query(
                "SELECT upstream.code, input.version_no
                   FROM dataset_version_lineage lineage
                   JOIN dataset_versions input ON input.id = lineage.input_version_id
                   JOIN datasets upstream ON upstream.id = input.dataset_id
                   JOIN dataset_versions output ON output.id = lineage.output_version_id
                   JOIN datasets dataset ON dataset.id = output.dataset_id
                  WHERE dataset.code = $1 AND output.version_no = $2
                  ORDER BY upstream.code",
                &[&dataset_code, &version_no],
            )
            .await
            .map_err(unavailable)?
            .iter()
            .map(|input| super::store::LineageInput {
                dataset_code: input.get(0),
                version_no: input.get(1),
            })
            .collect();
        Ok(Some(super::store::DatasetLineage {
            dataset_code: dataset_code.to_string(),
            version_no,
            schema_version: row.get(0),
            parser_version: row.get(6),
            source_upload_id: row.get(1),
            source_filename: row.get(2),
            source_sha256: row.get(3),
            source_id: row.get(4),
            license_review_id: row.get(5),
            inputs,
        }))
    }

    async fn source_license_allows(
        &self,
        upload_id: i64,
        dataset_code: &str,
    ) -> Result<bool, IngestStoreError> {
        let c = self.conn().await?;
        c.query_one(
            "SELECT EXISTS (
                SELECT 1
                  FROM upload_sessions upload
                  JOIN LATERAL (
                       SELECT review.status
                         FROM acquisition_source_license_reviews review
                        WHERE review.source_id = upload.source_id
                          AND review.dataset_code = $2
                        ORDER BY review.id DESC
                        LIMIT 1
                  ) latest ON latest.status = 'approved'
                 WHERE upload.id = $1
            )",
            &[&upload_id, &dataset_code],
        )
        .await
        .map(|row| row.get(0))
        .map_err(unavailable)
    }

    async fn archived_upload(
        &self,
        upload_id: i64,
    ) -> Result<Option<super::store::ArchivedUpload>, IngestStoreError> {
        let c = self.conn().await?;
        let row = c
            .query_opt(
                "SELECT raw_bytes, sha256, parser_version, status
                   FROM staged_uploads WHERE upload_id = $1",
                &[&upload_id],
            )
            .await
            .map_err(unavailable)?;
        let Some(row) = row else {
            return Ok(None);
        };
        Ok(Some(super::store::ArchivedUpload {
            upload_id,
            raw_bytes: row.get(0),
            sha256: row.get(1),
            parser_version: row.get(2),
            status: parse_status(row.get::<_, &str>(3))?,
        }))
    }

    async fn record_parser_version(
        &self,
        upload_id: i64,
        parser_version: &str,
    ) -> Result<(), IngestStoreError> {
        let c = self.conn().await?;
        let n = c
            .execute(
                "UPDATE staged_uploads SET parser_version = $2 WHERE upload_id = $1",
                &[&upload_id, &parser_version],
            )
            .await
            .map_err(unavailable)?;
        if n == 0 {
            return Err(IngestStoreError::NotFound);
        }
        Ok(())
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
