//! Router assembly for every module; middleware order.

use axum::{
    middleware,
    routing::{get, post},
    Extension, Router,
};
use std::sync::Arc;

use crate::alerts::pg::PgAlertStore;
use crate::audit::pg::PgAuditStore;
use crate::authz::enforce::enforce;
use crate::change::pg::PgChangeStore;
use crate::citizen::pg::PgCitizenStore;
use crate::clock::Clock;
use crate::drift::{DriftService, PgDriftStore};
use crate::geo::pg::PgGeoStore;
use crate::hazard::pg::PgHazardStore;
use crate::health;
use crate::http;
use crate::http::auth::{self as auth_http, AuthState};
use crate::incidents::{IncidentService, PgIncidentStore};
use crate::index_store::pg::PgIndexStore;
use crate::ingest::pg::PgIngestStore;
use crate::killswitch::pg::PgKillSwitchStore;
use crate::maps::pg::PgMapStore;
use crate::middleware::headers::security_headers;
use crate::middleware::request_id::inject_request_id;

/// Application state held in extensions.
#[derive(Clone)]
pub struct AppState {
    pub alerts: http::alerts::AlertState,
    pub geo: http::geo::GeoState,
    pub hazard: http::hazard::HazardState,
    pub index: http::index::IndexState,
    pub ingest: http::ingest::IngestState,
    pub audit: http::audit::AuditHttpState,
    pub maps: http::maps::MapHttpState,
    pub citizen: http::citizen::CitizenHttpState,
    pub sync: http::sync::SyncState,
    pub subsystems: http::subsystems::SubsystemsState,
    pub auth: AuthState,
    pub incidents: http::incidents::IncidentState,
    pub drift: http::drift::DriftState,
    pub reports: crate::reports::http::ReportState,
    pub privacy: http::privacy::PrivacyState,
    pub breakglass: http::breakglass::BreakGlassState,
    pub recovery: http::recovery::RecoveryState,
    pub changes: http::changes::ChangeHttpState,
    pub access_reviews: http::access_reviews::AccessReviewState,
    pub killswitch: http::killswitch::KillSwitchState,
    pub sources: http::sources::SourcesState,
    pub metadata: http::metadata::MetadataState,
    pub notify: http::notify::NotifyState,
    pub analytics: http::analytics::AnalyticsState,
    pub service_identity: http::service_identity::ServiceIdentityState,
    pub field_tasks: http::field_tasks::FieldTaskState,
}

impl AppState {
    /// Production options use the system clock; tests inject a fixed one.
    pub fn with_options(
        db: crate::db::Db,
        clock: Arc<dyn Clock>,
        session_ttl_secs: i64,
        trusted_proxies: Vec<String>,
        totp_key: Option<crate::identity::totp::TotpKey>,
    ) -> Self {
        let clock_http = clock.clone();
        let clock_for_breakglass = clock.clone();
        let clock_for_recovery = clock.clone();
        let incidents = IncidentService::new(Arc::new(PgIncidentStore::new(db.clone())));
        let drift = DriftService::new(Arc::new(PgDriftStore::new(db.clone())), incidents.clone());
        let clock_changes = clock.clone();
        let clock_access_reviews = clock.clone();
        let clock_killswitch = clock.clone();
        let clock_sources = clock.clone();
        let clock_metadata = clock.clone();
        let clock_notify = clock.clone();
        Self {
            auth: AuthState::new(
                db.clone(),
                clock,
                session_ttl_secs,
                trusted_proxies,
                totp_key,
            ),
            changes: http::changes::ChangeHttpState {
                store: Arc::new(PgChangeStore::new(db.clone())),
                clock: clock_changes,
            },
            access_reviews: http::access_reviews::AccessReviewState {
                store: Arc::new(crate::access_review::pg::PgAccessReviewStore::new(
                    db.clone(),
                )),
                clock: clock_access_reviews,
            },
            killswitch: http::killswitch::KillSwitchState {
                store: Arc::new(PgKillSwitchStore::new(db.clone())),
                clock: clock_killswitch,
            },
            sources: http::sources::SourcesState {
                store: Arc::new(crate::sources::pg::PgSourceStore::new(db.clone())),
                clock: clock_sources,
            },
            metadata: http::metadata::MetadataState {
                store: Arc::new(crate::metadata::pg::PgMetadataStore::new(db.clone())),
                clock: clock_metadata,
            },
            notify: http::notify::NotifyState {
                outbox: Arc::new(crate::outbox::pg::PgOutbox::new(db.clone())),
                clock: clock_notify,
            },
            analytics: http::analytics::AnalyticsState { db: db.clone() },
            service_identity: http::service_identity::ServiceIdentityState {
                store: Arc::new(crate::service_identity::pg::PgServiceIdentityStore::new(
                    db.clone(),
                )),
            },
            field_tasks: http::field_tasks::FieldTaskState {
                store: Arc::new(crate::field_tasks::pg::PgFieldTaskStore::new(db.clone())),
            },
            incidents: http::incidents::IncidentState {
                service: incidents,
                clock: clock_http.clone(),
            },
            drift: http::drift::DriftState {
                service: drift,
                clock: clock_http,
            },
            alerts: http::alerts::AlertState {
                store: Arc::new(PgAlertStore::new(db.clone())),
            },
            geo: http::geo::GeoState {
                store: Arc::new(PgGeoStore::new(db.clone())),
            },
            hazard: http::hazard::HazardState {
                store: Arc::new(PgHazardStore::new(db.clone())),
            },
            index: http::index::IndexState {
                store: Arc::new(PgIndexStore::new(db.clone())),
            },
            ingest: http::ingest::IngestState {
                store: Arc::new(PgIngestStore::new(db.clone())),
                killswitch: Arc::new(PgKillSwitchStore::new(db.clone())),
            },
            audit: http::audit::AuditHttpState {
                pg: Arc::new(PgAuditStore::new(db.clone())),
                store: Arc::new(PgAuditStore::new(db.clone())),
                db: db.clone(),
            },
            maps: http::maps::MapHttpState {
                store: Arc::new(PgMapStore::new(db.clone())),
                db: db.clone(),
            },
            citizen: http::citizen::CitizenHttpState {
                store: Arc::new(PgCitizenStore::new(db.clone())),
                db: db.clone(),
            },
            sync: http::sync::SyncState {
                store: Arc::new(crate::sync::pg::PgSyncStore::new(db.clone())),
            },
            subsystems: http::subsystems::SubsystemsState::default(),
            privacy: http::privacy::PrivacyState { db: db.clone() },
            recovery: http::recovery::RecoveryState {
                db: db.clone(),
                clock: clock_for_recovery.clone(),
            },
            breakglass: http::breakglass::BreakGlassState {
                db: db.clone(),
                clock: clock_for_breakglass.clone(),
            },
            reports: crate::reports::http::ReportState {
                source: Arc::new(crate::reports::http::StoreReportSource {
                    store: Arc::new(crate::ingest::pg::PgIngestStore::new(db.clone())),
                }),
                clock: Arc::new(crate::clock::SystemClock),
                geo: Arc::new(crate::geo::pg::PgGeoStore::new(db.clone())),
                publications: Arc::new(crate::reports::publication::PgPublicationStore::new(
                    db.clone(),
                )),
                killswitch: Arc::new(PgKillSwitchStore::new(db.clone())),
            },
        }
    }
}

/// Build the application router. Phase 0: no dispatch routes exist.
pub fn build_router_with_state(state: AppState) -> Router {
    Router::new()
        // Health
        .route("/health/live", get(health::live))
        .route("/health/ready", get(health::ready))
        // Auth
        .route("/v1/auth/login", post(auth_http::login))
        .route("/v1/auth/me", get(auth_http::me))
        .route("/v1/auth/logout", post(auth_http::logout))
        .route("/v1/auth/passkeys", get(crate::http::passkeys::list))
        .route(
            "/v1/auth/passkeys/register/start",
            post(crate::http::passkeys::register_start),
        )
        .route(
            "/v1/auth/passkeys/register/finish",
            post(crate::http::passkeys::register_finish),
        )
        .route(
            "/v1/auth/passkeys/:id/revoke",
            post(crate::http::passkeys::revoke),
        )
        .route(
            "/v1/auth/step-up/start",
            post(crate::http::passkeys::step_up_start),
        )
        .route(
            "/v1/auth/step-up/finish",
            post(crate::http::passkeys::step_up_finish),
        )
        .route("/v1/auth/mfa", post(auth_http::mfa))
        .route("/v1/auth/totp/enrol", post(auth_http::totp_enrol))
        .route("/v1/auth/totp/confirm", post(auth_http::totp_confirm))
        .route("/v1/subsystems", get(http::subsystems::catalogue))
        .route(
            "/v1/subsystems/varsha/ingest",
            post(http::subsystems::varsha_ingest),
        )
        .route(
            "/v1/subsystems/bhuskhalan/static",
            post(http::subsystems::bhuskhalan_set_static),
        )
        .route(
            "/v1/subsystems/bhuskhalan/evaluate",
            post(http::subsystems::bhuskhalan_eval),
        )
        .route(
            "/v1/subsystems/gamya/facilities",
            post(http::subsystems::gamya_add_facility),
        )
        .route(
            "/v1/subsystems/gamya/gap",
            post(http::subsystems::gamya_gap),
        )
        .route(
            "/v1/subsystems/gram/profiles",
            post(http::subsystems::gram_upsert),
        )
        .route(
            "/v1/subsystems/bhumi/snapshots",
            post(http::subsystems::bhumi_put),
        )
        .route(
            "/v1/subsystems/bhumi/change",
            post(http::subsystems::bhumi_change),
        )
        .route(
            "/v1/subsystems/shahr/observations",
            post(http::subsystems::shahr_record),
        )
        .route(
            "/v1/subsystems/jalvayu/projections",
            post(http::subsystems::jalvayu_add),
        )
        .route(
            "/v1/subsystems/gunavatta/assess",
            post(http::subsystems::gunavatta_assess),
        )
        .route(
            "/v1/subsystems/pariksha/validate",
            post(http::subsystems::pariksha_validate),
        )
        .route(
            "/v1/subsystems/prativedan/export",
            post(http::subsystems::prativedan_export),
        )
        // Geo
        .route("/v1/geo/units", post(http::geo::create_unit))
        .route("/v1/geo/units/:id", get(http::geo::get_unit))
        // Ingest
        .route("/v1/uploads", post(http::ingest::create_upload))
        .route(
            "/v1/uploads/:id/publish",
            post(http::ingest::publish_upload),
        )
        .route("/v1/uploads/:id/reviews", get(http::ingest::upload_reviews))
        .route("/v1/uploads/:id/review", post(http::ingest::review_upload))
        .route(
            "/v1/uploads/:id/quality-exception",
            post(http::ingest::record_quality_exception),
        )
        .route("/v1/uploads/:id/quarantine", get(http::ingest::quarantine))
        .route("/v1/uploads/:id/replay", post(http::ingest::replay_upload))
        .route(
            "/v1/datasets/:code/schema",
            get(http::ingest::dataset_schema),
        )
        .route(
            "/v1/datasets/:code/active-version",
            get(http::ingest::active_version).post(http::ingest::set_active_version),
        )
        .route(
            "/v1/datasets/:code/versions/:version/lineage",
            get(http::ingest::lineage),
        )
        // Index
        .route("/v1/index/current", get(http::index::current_index))
        .route("/v1/index/weights", post(http::index::propose_weights))
        .route(
            "/v1/index/weights/:version/approve",
            post(http::index::approve_weights),
        )
        .route("/v1/index/compute", post(http::index::compute_index))
        // Hazard
        .route(
            "/v1/hazard/thresholds",
            post(http::hazard::propose_thresholds),
        )
        .route(
            "/v1/hazard/thresholds/:id/approve",
            post(http::hazard::approve_thresholds),
        )
        .route(
            "/v1/hazard/units/:id/evaluate",
            post(http::hazard::evaluate_unit),
        )
        .route("/v1/hazard/units/:id", get(http::hazard::get_unit_state))
        // Shadow alerts — NO dispatch route
        .route("/v1/alerts", post(http::alerts::create_alert))
        .route("/v1/alerts/:id", get(http::alerts::get_alert))
        .route("/v1/alerts/:id/approve", post(http::alerts::approve_alert))
        .route("/v1/alerts/:id/reject", post(http::alerts::reject_alert))
        // Audit
        .route("/v1/audit/events", post(http::audit::append_event))
        .route("/v1/audit/verify", post(http::audit::verify_chain))
        .route("/v1/audit/search", get(http::audit::search))
        .route(
            "/v1/audit/evidence/export",
            get(http::audit::export_evidence),
        )
        .route("/v1/audit/legal-holds", post(http::audit::place_hold))
        // Citizen recommendations
        .route("/v1/recommendations", post(http::citizen::submit))
        .route(
            "/v1/public/advisories",
            get(http::citizen::public_advisories),
        )
        .route(
            "/v1/public/services",
            get(http::citizen::public_services).post(http::citizen::create_public_service),
        )
        .route("/v1/recommendations/mine", get(http::citizen::list_mine))
        .route(
            "/v1/recommendations/:id/decision",
            post(http::citizen::decide),
        )
        // Mobile and field sync (idempotent per device client id)
        .route("/v1/mobile/devices", post(http::sync::register_device))
        .route("/v1/mobile/policy", get(http::mobile::policy))
        .route(
            "/v1/field/tasks",
            get(http::field_tasks::list).post(http::field_tasks::create),
        )
        .route(
            "/v1/field/tasks/:id/action",
            post(http::field_tasks::action),
        )
        .route(
            "/v1/field/conflicts",
            post(http::field_tasks::open_conflict),
        )
        .route(
            "/v1/field/conflicts/:id/resolve",
            post(http::field_tasks::resolve_conflict),
        )
        .route(
            "/v1/field/evidence",
            post(http::field_tasks::record_evidence),
        )
        .route(
            "/v1/service-identities",
            get(http::service_identity::list).post(http::service_identity::create),
        )
        .route(
            "/v1/service-identities/:id/revoke",
            post(http::service_identity::revoke),
        )
        .route(
            "/v1/reports/datasets/:code/versions/:n",
            get(crate::reports::http::dataset_version_csv),
        )
        // PRATIVEDAN publications: suppression at publication, then GeoJSON, XLSX and PDF
        .route(
            "/v1/reports/publications",
            post(crate::reports::publication_http::create),
        )
        .route(
            "/v1/reports/publications/:id",
            get(crate::reports::publication_http::get),
        )
        .route(
            "/v1/reports/publications/:id/geojson",
            get(crate::reports::publication_http::geojson),
        )
        .route(
            "/v1/reports/publications/:id/xlsx",
            get(crate::reports::publication_http::xlsx),
        )
        .route(
            "/v1/reports/publications/:id/pdf",
            get(crate::reports::publication_http::pdf),
        )
        .route(
            "/v1/reports/publications/:id/publish",
            post(crate::reports::publication_http::publish),
        )
        // Operations: Prometheus text and the generated API description
        .route("/metrics", get(crate::metrics::scrape))
        .route("/v1/openapi.json", get(crate::openapi::serve))
        .route("/v1/analytics/routes", post(http::analytics::route))
        .route(
            "/v1/analytics/air-quality-surface",
            post(http::analytics::surface),
        )
        .route(
            "/v1/analytics/scientific-runs",
            post(http::analytics::create_run),
        )
        .route(
            "/v1/sync/observations",
            post(http::sync::submit_observations),
        )
        // NAKSHA maps
        .route("/v1/maps/packages", post(http::maps::create_package))
        .route("/v1/maps/packages/:id", get(http::maps::get_package))
        .route(
            "/v1/maps/packages/:id/publish",
            post(http::maps::publish_package),
        )
        // Incidents (spec section 11)
        .route(
            "/v1/incidents",
            get(http::incidents::list).post(http::incidents::open),
        )
        .route("/v1/incidents/:id", get(http::incidents::get))
        .route("/v1/incidents/:id/notes", post(http::incidents::note))
        .route("/v1/incidents/:id/contain", post(http::incidents::contain))
        .route("/v1/incidents/:id/close", post(http::incidents::close))
        // Governed change requests (NIYANTRAN, v8 3.16)
        .route("/v1/changes", post(http::changes::propose))
        .route("/v1/changes/:id", get(http::changes::get))
        .route("/v1/changes/:id/approve", post(http::changes::approve))
        .route("/v1/changes/:id/reject", post(http::changes::reject))
        .route("/v1/changes/:id/schedule", post(http::changes::schedule))
        .route("/v1/changes/:id/apply", post(http::changes::apply))
        .route("/v1/changes/:id/verify", post(http::changes::verify))
        .route("/v1/changes/:id/rollback", post(http::changes::rollback))
        .route("/v1/access-reviews", post(http::access_reviews::open_cycle))
        .route(
            "/v1/access-reviews/overdue",
            get(http::access_reviews::overdue),
        )
        .route(
            "/v1/access-reviews/items/:id/decision",
            post(http::access_reviews::decide),
        )
        // Kill switch and scoped stops (v8 3.16, 10.2)
        .route(
            "/v1/killswitch",
            get(http::killswitch::list).post(http::killswitch::engage),
        )
        .route("/v1/killswitch/:id/lift", post(http::killswitch::lift))
        .route(
            "/v1/sources",
            get(http::sources::list).post(http::sources::register),
        )
        .route("/v1/sources/:id/outcome", post(http::sources::report))
        .route(
            "/v1/sources/:id/license",
            post(http::sources::review_license),
        )
        .route("/v1/ingest/inspect", post(http::ingest::inspect_format))
        .route(
            "/v1/ontology/terms",
            get(http::metadata::list_terms).post(http::metadata::add_term),
        )
        .route("/v1/catalogue/search", get(http::metadata::search))
        .route(
            "/v1/datasets/dependencies",
            get(http::metadata::list_dependencies).post(http::metadata::add_dependency),
        )
        .route("/v1/notifications", post(http::notify::record))
        // Configuration drift (spec sections 3 and 11)
        .route("/v1/drift/baselines", post(http::drift::propose))
        .route(
            "/v1/drift/baselines/:id/approve",
            post(http::drift::approve),
        )
        .route("/v1/drift/check", post(http::drift::check))
        .route("/v1/drift/checks/:environment", get(http::drift::checks))
        // Passkey recovery (spec 4.4)
        .route("/v1/auth/recovery/issue", post(http::recovery::issue))
        .route("/v1/auth/recovery/redeem", post(http::recovery::redeem))
        // Break-glass (spec D10): request and dual-control approval
        .route("/v1/break-glass", post(http::breakglass::request))
        .route(
            "/v1/break-glass/:id/approve",
            post(http::breakglass::approve),
        )
        // Privacy (spec section 8): erasure requests
        .route(
            "/v1/privacy/erasures/:user_id",
            post(http::privacy::request_erasure),
        )
        .route("/v1/privacy/retention", post(http::privacy::set_retention))
        // Count every response that reaches a route, by its route template
        .route_layer(middleware::from_fn(crate::metrics::track))
        // Extensions
        .layer(Extension(state.alerts))
        .layer(Extension(state.geo))
        .layer(Extension(state.hazard))
        .layer(Extension(state.index))
        .layer(Extension(state.ingest))
        .layer(Extension(state.audit))
        .layer(Extension(state.maps))
        .layer(Extension(state.citizen))
        .layer(Extension(state.sync))
        .layer(Extension(state.subsystems))
        .layer(Extension(state.incidents))
        .layer(Extension(state.drift))
        .layer(Extension(state.reports))
        .layer(Extension(state.privacy))
        .layer(Extension(state.breakglass))
        .layer(Extension(state.recovery))
        .layer(Extension(state.changes))
        .layer(Extension(state.access_reviews))
        .layer(Extension(state.killswitch))
        .layer(Extension(state.sources))
        .layer(Extension(state.metadata))
        .layer(Extension(state.notify))
        .layer(Extension(state.service_identity))
        .layer(Extension(state.analytics))
        .layer(Extension(state.field_tasks))
        // Gate runs after the AuthState extension below is attached (outer layers run first).
        .layer(middleware::from_fn(enforce))
        .layer(Extension(state.auth))
        .layer(middleware::from_fn(security_headers))
        .layer(middleware::from_fn(inject_request_id))
}

#[cfg(test)]
mod tests {
    #[test]
    fn route_list_includes_health() {
        use crate::authz::policy::RoutePolicy;
        assert!(RoutePolicy::find("GET", "/health/live").is_some());
        assert!(RoutePolicy::find("GET", "/health/ready").is_some());
    }

    #[test]
    fn no_dispatch_route_in_policy() {
        use crate::authz::policy::RoutePolicy;
        for e in RoutePolicy::all() {
            let p = e.path.to_ascii_lowercase();
            assert!(
                !p.contains("dispatch"),
                "dispatch path in policy: {}",
                e.path
            );
            assert!(!p.contains("/send"), "send path in policy: {}", e.path);
            assert!(!p.contains("webhook"), "webhook path in policy: {}", e.path);
            assert!(!p.contains("/sms"), "sms path in policy: {}", e.path);
            assert!(!p.contains("push"), "push path in policy: {}", e.path);
        }
    }
}
