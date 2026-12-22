//! Ontology, dataset dependency and catalogue handlers (v8 shared services).

use std::sync::Arc;

use axum::{extract::Query, Extension, Json};
use nirapad_domain::catalogue::{self, CatalogueError, EntryKind};
use nirapad_domain::ontology::{OntologyError, Term};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::authz::enforce::AuthContext;
use crate::clock::Clock;
use crate::error::ApiError;
use crate::http::{shadow_banner_typed, ShadowBanner};
use crate::metadata::pg::{MetadataError, PgMetadataStore};

#[derive(Clone)]
pub struct MetadataState {
    pub store: Arc<PgMetadataStore>,
    pub clock: Arc<dyn Clock>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct TermBody {
    pub code: String,
    pub label: String,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub required_fields: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct DependencyBody {
    pub upstream: String,
    pub downstream: String,
}

#[derive(Debug, Deserialize)]
pub struct SearchQuery {
    pub q: String,
    #[serde(default)]
    pub limit: Option<usize>,
}

/// One ontology term.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TermView {
    pub code: String,
    pub label: String,
    pub parent: Option<String>,
    pub required_fields: Vec<String>,
}

/// Response of GET /v1/ontology/terms.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TermsResponse {
    pub terms: Vec<TermView>,
    pub shadow: ShadowBanner,
}

/// Response of POST /v1/ontology/terms.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TermRecorded {
    pub code: String,
    pub status: String,
}

/// One dataset dependency edge: upstream feeds downstream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DependencyEdge {
    pub upstream: String,
    pub downstream: String,
}

/// Response of GET /v1/datasets/dependencies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DependenciesResponse {
    pub edges: Vec<DependencyEdge>,
}

/// Response of POST /v1/datasets/dependencies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StatusRecorded {
    pub status: String,
}

fn map_meta(e: MetadataError) -> ApiError {
    match e {
        MetadataError::Ontology(OntologyError::Duplicate) => ApiError::Conflict,
        MetadataError::Ontology(OntologyError::UnknownTerm) => ApiError::NotFound,
        MetadataError::Ontology(err) => ApiError::Unprocessable(err.to_string()),
        MetadataError::Graph(err) => ApiError::Unprocessable(err.to_string()),
        MetadataError::BadDatasetCode => {
            ApiError::BadRequest("dataset code must be a lowercase identifier".into())
        }
        MetadataError::Duplicate => ApiError::Conflict,
        MetadataError::Unavailable => ApiError::Unavailable,
    }
}

pub async fn list_terms(
    Extension(state): Extension<MetadataState>,
) -> Result<Json<TermsResponse>, ApiError> {
    let onto = state.store.ontology().await.map_err(map_meta)?;
    let terms: Vec<TermView> = onto
        .terms()
        .map(|t| TermView {
            code: t.code.clone(),
            label: t.label.clone(),
            parent: t.parent.clone(),
            required_fields: t.required_fields.clone(),
        })
        .collect();
    Ok(Json(TermsResponse {
        terms,
        shadow: shadow_banner_typed(),
    }))
}

pub async fn add_term(
    Extension(state): Extension<MetadataState>,
    Extension(ctx): Extension<AuthContext>,
    Json(body): Json<TermBody>,
) -> Result<Json<TermRecorded>, ApiError> {
    let now = state.clock.now_unix();
    let term = Term {
        code: body.code,
        label: body.label,
        parent: body.parent,
        required_fields: body.required_fields,
    };
    let code = term.code.clone();
    state
        .store
        .add_term(term, ctx.account_id, now)
        .await
        .map_err(map_meta)?;
    Ok(Json(TermRecorded {
        code,
        status: "recorded".to_string(),
    }))
}

pub async fn search(
    Extension(state): Extension<MetadataState>,
    Query(q): Query<SearchQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let entries = state.store.catalogue().await.map_err(map_meta)?;
    let hits = catalogue::search(&entries, &q.q, q.limit.unwrap_or(10)).map_err(|e| match e {
        CatalogueError::EmptyQuery | CatalogueError::QueryTooLong => {
            ApiError::BadRequest(e.to_string())
        }
    })?;
    let items: Vec<serde_json::Value> = hits
        .iter()
        .map(|h| {
            serde_json::json!({
                "code": h.code,
                "label": h.label,
                "kind": match h.kind { EntryKind::Dataset => "dataset", EntryKind::Term => "term" },
                "score": h.score,
            })
        })
        .collect();
    Ok(Json(serde_json::json!({ "hits": items })))
}

pub async fn add_dependency(
    Extension(state): Extension<MetadataState>,
    Extension(ctx): Extension<AuthContext>,
    Json(body): Json<DependencyBody>,
) -> Result<Json<StatusRecorded>, ApiError> {
    let now = state.clock.now_unix();
    state
        .store
        .add_dependency(&body.upstream, &body.downstream, ctx.account_id, now)
        .await
        .map_err(map_meta)?;
    Ok(Json(StatusRecorded {
        status: "recorded".to_string(),
    }))
}

pub async fn list_dependencies(
    Extension(state): Extension<MetadataState>,
) -> Result<Json<DependenciesResponse>, ApiError> {
    let edges = state.store.dependency_edges().await.map_err(map_meta)?;
    let items: Vec<DependencyEdge> = edges
        .into_iter()
        .map(|(upstream, downstream)| DependencyEdge {
            upstream,
            downstream,
        })
        .collect();
    Ok(Json(DependenciesResponse { edges: items }))
}
