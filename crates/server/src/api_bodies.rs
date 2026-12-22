//! The named request and response bodies of the API, one entry per Rust type. Each type is the one
//! the handler deserialises or serialises, so the generated schema is the handler's own shape.
//! `openapi::typed_bodies` maps routes to these names, and `openapi::component_schemas` calls
//! `add_all` to build `components/schemas`.

use serde_json::{Map, Value};

use crate::openapi::insert_schema;

macro_rules! body {
    ($out:expr, $name:literal, $ty:ty) => {
        insert_schema($out, $name, schemars::schema_for!($ty));
    };
}

/// Adds every typed body to `out`.
pub fn add_all(out: &mut Map<String, Value>) {
    body!(
        out,
        "PublicationCreateRequest",
        crate::reports::publication_http::CreateBody
    );
    body!(
        out,
        "PublicationSummary",
        crate::reports::publication_http::PublicationSummary
    );
    body!(
        out,
        "PublicationDetail",
        crate::reports::publication_http::PublicationDetail
    );
    body!(
        out,
        "ChangeProposeRequest",
        crate::http::changes::ProposeRequest
    );
    body!(
        out,
        "ChangeScheduleRequest",
        crate::http::changes::ScheduleRequest
    );
    body!(
        out,
        "ChangeVerifyRequest",
        crate::http::changes::VerifyRequest
    );
    body!(out, "ChangeResponse", crate::http::changes::ChangeResponse);
    body!(
        out,
        "ChangeProposeResponse",
        crate::http::changes::ProposeResponse
    );
    body!(
        out,
        "KillEngageRequest",
        crate::http::killswitch::EngageRequest
    );
    body!(
        out,
        "KillEngageResponse",
        crate::http::killswitch::EngageResponse
    );
    body!(
        out,
        "KillLiftResponse",
        crate::http::killswitch::LiftResponse
    );
    body!(
        out,
        "KillStopsResponse",
        crate::http::killswitch::KillStopsResponse
    );
    body!(
        out,
        "SourceRegisterRequest",
        crate::http::sources::RegisterBody
    );
    body!(
        out,
        "SourceOutcomeRequest",
        crate::http::sources::OutcomeBody
    );
    body!(
        out,
        "SourceLicenseReviewRequest",
        crate::http::sources::LicenseReviewBody
    );
    body!(
        out,
        "SourceLicenseReviewResponse",
        crate::http::sources::LicenseReviewView
    );
    body!(out, "UploadRequest", crate::http::ingest::UploadRequest);
    body!(out, "UploadResponse", crate::http::ingest::UploadResponse);
    body!(
        out,
        "UploadReviewRequest",
        crate::http::ingest::UploadReviewBody
    );
    body!(
        out,
        "UploadReviewDecision",
        crate::ingest::store::UploadReviewDecision
    );
    body!(
        out,
        "UploadReviewHistory",
        Vec<crate::ingest::store::UploadReviewDecision>
    );
    body!(
        out,
        "PublishUploadRequest",
        crate::http::ingest::PublishBody
    );
    body!(
        out,
        "PublishUploadResponse",
        crate::http::ingest::PublishResponse
    );
    body!(out, "DatasetLineage", crate::ingest::store::DatasetLineage);
    body!(out, "SourceView", crate::http::sources::SourceView);
    body!(
        out,
        "SourcesResponse",
        crate::http::sources::SourcesResponse
    );
    body!(out, "TermRequest", crate::http::metadata::TermBody);
    body!(out, "TermRecorded", crate::http::metadata::TermRecorded);
    body!(out, "TermsResponse", crate::http::metadata::TermsResponse);
    body!(
        out,
        "DependencyRequest",
        crate::http::metadata::DependencyBody
    );
    body!(
        out,
        "DependenciesResponse",
        crate::http::metadata::DependenciesResponse
    );
    body!(out, "StatusRecorded", crate::http::metadata::StatusRecorded);
    body!(
        out,
        "DatasetActiveVersionRequest",
        crate::http::ingest::ActiveVersionRequest
    );
    body!(
        out,
        "DatasetActiveVersionResponse",
        crate::http::ingest::ActiveVersionResponse
    );
}
