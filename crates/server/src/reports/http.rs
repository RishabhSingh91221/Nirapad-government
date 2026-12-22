//! HTTP route for versioned dataset exports. Handlers translate only: the export rules
//! (classification gate, header block, quoting) live here and in `render_csv`.

use std::sync::Arc;

use async_trait::async_trait;
use axum::{
    extract::Path,
    http::header,
    response::{IntoResponse, Response},
};
use nirapad_domain::classification::DataClass;

use super::publication::PublicationStore;
use super::{render_csv, ReportMeta};
use crate::authz::rbac::Role;
use crate::clock::Clock;
use crate::error::ApiError;
use crate::geo::scope_guard::{ensure_in_scope, ScopeGuardError};
use crate::geo::store::GeoStore;
use crate::ingest::store::IngestStore;

/// A published, immutable dataset version ready to export.
#[derive(Debug, Clone, PartialEq)]
pub struct PublishedVersion {
    pub meta: ReportMeta,
    /// Ingestion time of the version (unix seconds).
    pub known_as_of: i64,
    /// SHA-256 of the uploaded source from which this immutable version was published.
    pub source_sha256: String,
    /// Geographic unit the data covers; None when the upload did not state one.
    pub coverage_unit_id: Option<i64>,
    /// First row is the header.
    pub rows: Vec<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportSourceError {
    NotFound,
    Unavailable,
}

#[async_trait]
pub trait ReportSource: Send + Sync {
    async fn published_version(
        &self,
        dataset_code: &str,
        version_no: i32,
    ) -> Result<PublishedVersion, ReportSourceError>;
}

#[derive(Clone)]
pub struct ReportState {
    pub source: Arc<dyn ReportSource>,
    pub clock: Arc<dyn Clock>,
    pub geo: Arc<dyn GeoStore>,
    pub publications: Arc<dyn PublicationStore>,
    /// Kill switch: an engaged stop refuses publication (component "prativedan").
    pub killswitch: Arc<crate::killswitch::pg::PgKillSwitchStore>,
}

/// Reads published versions from the ingest store (PostgreSQL in production).
pub struct StoreReportSource {
    pub store: Arc<dyn IngestStore>,
}

#[async_trait]
impl ReportSource for StoreReportSource {
    async fn published_version(
        &self,
        dataset_code: &str,
        version_no: i32,
    ) -> Result<PublishedVersion, ReportSourceError> {
        let stored = self
            .store
            .read_version(dataset_code, version_no)
            .await
            .map_err(|_| ReportSourceError::Unavailable)?
            .ok_or(ReportSourceError::NotFound)?;
        let specs =
            crate::ingest::schema::spec_for(dataset_code).ok_or(ReportSourceError::NotFound)?;
        let header: Vec<String> = specs.iter().map(|s| s.name.to_string()).collect();
        let mut rows = vec![header.clone()];
        for (_, payload) in &stored.rows {
            let object = payload.as_object().ok_or(ReportSourceError::Unavailable)?;
            // A missing column in a stored row is corruption, not a blank value.
            let line = header
                .iter()
                .map(|h| {
                    object
                        .get(h)
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                        .ok_or(ReportSourceError::Unavailable)
                })
                .collect::<Result<Vec<String>, _>>()?;
            rows.push(line);
        }
        Ok(PublishedVersion {
            known_as_of: stored.known_as_of,
            source_sha256: stored.source_sha256,
            coverage_unit_id: stored.coverage_unit_id,
            meta: ReportMeta {
                dataset_code: dataset_code.to_string(),
                version_no,
                generated_on_day: 0,
                coverage_note: coverage_note(stored.coverage_unit_id),
                classification: class_label(stored.classification).to_string(),
            },
            rows,
        })
    }
}

fn coverage_note(unit: Option<i64>) -> String {
    match unit {
        Some(id) => format!("geo unit {id}"),
        None => "coverage not stated".to_string(),
    }
}

fn class_label(c: DataClass) -> &'static str {
    match c {
        DataClass::Public => "public",
        DataClass::Internal => "internal",
        DataClass::Restricted => "restricted",
        DataClass::Sensitive => "sensitive",
    }
}

/// Dataset codes are lowercase ASCII, digits and underscores, 1 to 64 characters.
pub fn valid_dataset_code(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= 64
        && code
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// Only public and internal classes may be exported in Phase 0 (the rule lives in the domain crate).
pub fn may_export(classification: &str) -> bool {
    nirapad_domain::export_format::export_allowed(classification)
}

/// The scope gate shared by every export: a unit the user covers, or administrators only for data
/// with no stated coverage (fail closed).
pub async fn ensure_visible(
    geo: &dyn GeoStore,
    ctx: &crate::authz::enforce::AuthContext,
    coverage_unit_id: Option<i64>,
) -> Result<(), ApiError> {
    match coverage_unit_id {
        Some(unit) => ensure_in_scope(geo, ctx.account_id, unit)
            .await
            .map_err(|e| match e {
                ScopeGuardError::Outside => ApiError::Forbidden,
                ScopeGuardError::Unavailable => ApiError::Unavailable,
            }),
        None => {
            if ctx.roles.contains(&Role::Admin) {
                Ok(())
            } else {
                Err(ApiError::Forbidden)
            }
        }
    }
}

pub async fn dataset_version_csv(
    axum::Extension(state): axum::Extension<ReportState>,
    axum::Extension(ctx): axum::Extension<crate::authz::enforce::AuthContext>,
    Path((code, version_no)): Path<(String, i32)>,
) -> Result<Response, ApiError> {
    if !valid_dataset_code(&code) {
        return Err(ApiError::BadRequest("invalid dataset code".into()));
    }
    if version_no < 1 {
        return Err(ApiError::BadRequest("invalid version".into()));
    }
    let mut version = state
        .source
        .published_version(&code, version_no)
        .await
        .map_err(|e| match e {
            ReportSourceError::NotFound => ApiError::NotFound,
            ReportSourceError::Unavailable => ApiError::Unavailable,
        })?;
    if !may_export(&version.meta.classification) {
        return Err(ApiError::Forbidden);
    }
    ensure_visible(&*state.geo, &ctx, version.coverage_unit_id).await?;
    version.meta.generated_on_day = (state.clock.now_unix() / 86_400) as i32;
    let body = render_csv(&version.meta, &version.rows);
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()),
            (
                header::HeaderName::from_static("x-known-as-of"),
                version.known_as_of.to_string(),
            ),
        ],
        body,
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dataset_codes_are_strict() {
        assert!(valid_dataset_code("water_level_readings"));
        assert!(!valid_dataset_code(""));
        assert!(!valid_dataset_code("Water"));
        assert!(!valid_dataset_code("a/b"));
        assert!(!valid_dataset_code(&"a".repeat(65)));
    }

    #[test]
    fn only_public_and_internal_export() {
        assert!(may_export("public"));
        assert!(may_export("internal"));
        assert!(!may_export("restricted"));
        assert!(!may_export("sensitive"));
    }

    #[test]
    fn missing_coverage_is_stated_not_invented() {
        assert_eq!(coverage_note(None), "coverage not stated");
        assert_eq!(coverage_note(Some(7)), "geo unit 7");
    }
}
