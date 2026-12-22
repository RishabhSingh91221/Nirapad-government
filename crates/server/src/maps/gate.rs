//! Release gate for NAKSHA layers. A layer may enter a map package only when its source dataset
//! version is published and its latest quality report does not block publication, or a second
//! person recorded an exception. The server decides this; a client cannot claim approval.

use crate::db::Db;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum GateError {
    #[error("database unavailable")]
    Unavailable,
}

/// Whether one published dataset version may be packaged. False when the version does not
/// exist or has no quality report.
pub async fn layer_releasable(
    db: &Db,
    dataset_code: &str,
    version_no: i32,
) -> Result<bool, GateError> {
    let c = db.get().await.map_err(|_| GateError::Unavailable)?;
    let row = c
        .query_opt(
            "SELECT NOT q.blocks_publish OR EXISTS (
                    SELECT 1 FROM quality_exceptions e
                     WHERE e.subject_ref = 'upload:' || v.upload_id::text)
               FROM datasets d
               JOIN dataset_versions v ON v.dataset_id = d.id
               JOIN LATERAL (SELECT blocks_publish FROM quality_reports
                              WHERE upload_id = v.upload_id
                              ORDER BY id DESC LIMIT 1) q ON true
              WHERE d.code = $1 AND v.version_no = $2",
            &[&dataset_code, &version_no],
        )
        .await
        .map_err(|_| GateError::Unavailable)?;
    Ok(row.map(|r| r.get::<_, bool>(0)).unwrap_or(false))
}
