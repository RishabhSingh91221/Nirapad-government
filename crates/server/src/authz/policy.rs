//! Central route → role / step-up / scope policy table.
//! A completeness test fails if any route is missing.

use super::rbac::Role;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepUp {
    None,
    /// Passkey assertion within 5 minutes bound to action id.
    Required,
}

#[derive(Debug, Clone)]
pub struct PolicyEntry {
    pub method: &'static str,
    pub path: &'static str,
    pub roles: &'static [Role],
    pub step_up: StepUp,
    /// Public routes skip authentication entirely.
    pub public: bool,
}

/// Every route the server exposes must appear here.
pub static ROUTE_POLICY: &[PolicyEntry] = &[
    // Health
    PolicyEntry {
        method: "GET",
        path: "/health/live",
        roles: &[],
        step_up: StepUp::None,
        public: true,
    },
    PolicyEntry {
        method: "GET",
        path: "/health/ready",
        roles: &[],
        step_up: StepUp::None,
        public: true,
    },
    // Auth
    PolicyEntry {
        method: "POST",
        path: "/v1/auth/login",
        roles: &[],
        step_up: StepUp::None,
        public: true,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/auth/mfa",
        roles: Role::ALL.as_slice(),
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/auth/totp/enrol",
        roles: Role::ALL.as_slice(),
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/auth/totp/confirm",
        roles: Role::ALL.as_slice(),
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/auth/me",
        roles: Role::ALL.as_slice(),
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/auth/logout",
        roles: Role::ALL.as_slice(),
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/auth/passkeys/register/start",
        roles: Role::ALL.as_slice(),
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/auth/passkeys/register/finish",
        roles: Role::ALL.as_slice(),
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/auth/passkeys",
        roles: Role::ALL.as_slice(),
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/auth/passkeys/:id/revoke",
        roles: Role::ALL.as_slice(),
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/auth/step-up/start",
        roles: Role::ALL.as_slice(),
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/auth/step-up/finish",
        roles: Role::ALL.as_slice(),
        step_up: StepUp::None,
        public: false,
    },
    // Public index read
    PolicyEntry {
        method: "GET",
        path: "/v1/index/current",
        roles: &[
            Role::Viewer,
            Role::DistrictAdmin,
            Role::Citizen,
            Role::FieldOfficer,
            Role::DataSteward,
            Role::ModelSteward,
            Role::AlertApprover,
            Role::Admin,
            Role::Auditor,
        ],
        step_up: StepUp::None,
        public: false,
    },
    // Geo
    PolicyEntry {
        method: "POST",
        path: "/v1/geo/units",
        roles: &[Role::Admin, Role::DataSteward, Role::GeographyAdmin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/geo/units/:id",
        roles: &[
            Role::Viewer,
            Role::DistrictAdmin,
            Role::FieldOfficer,
            Role::DataSteward,
            Role::Admin,
            Role::Auditor,
        ],
        step_up: StepUp::None,
        public: false,
    },
    // Uploads / ingest
    PolicyEntry {
        method: "POST",
        path: "/v1/uploads",
        roles: &[Role::DataSteward],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/uploads/:id/publish",
        roles: &[Role::DataSteward],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/uploads/:id/review",
        roles: &[Role::DataSteward],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/uploads/:id/reviews",
        roles: &[Role::DataSteward, Role::DomainAdmin, Role::Auditor],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/uploads/:id/quarantine",
        roles: &[Role::DataSteward, Role::DomainAdmin, Role::Auditor],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/uploads/:id/replay",
        roles: &[Role::DataSteward],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/datasets/:code/schema",
        roles: &[Role::DataSteward, Role::DomainAdmin, Role::Auditor],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/datasets/:code/active-version",
        roles: &[Role::DataSteward, Role::DomainAdmin, Role::Auditor],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/datasets/:code/active-version",
        roles: &[Role::DomainAdmin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/datasets/:code/versions/:version/lineage",
        roles: &[Role::DataSteward, Role::DomainAdmin, Role::Auditor],
        step_up: StepUp::None,
        public: false,
    },
    // Hazards
    PolicyEntry {
        method: "POST",
        path: "/v1/hazard/thresholds",
        roles: &[Role::ModelSteward],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/hazard/thresholds/:id/approve",
        roles: &[Role::Admin, Role::DomainAdmin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/hazard/units/:id",
        roles: &[
            Role::Viewer,
            Role::DistrictAdmin,
            Role::FieldOfficer,
            Role::AlertApprover,
            Role::Admin,
            Role::Auditor,
        ],
        step_up: StepUp::None,
        public: false,
    },
    // Shadow alerts
    PolicyEntry {
        method: "POST",
        path: "/v1/alerts",
        roles: &[
            Role::AlertApprover,
            Role::DataSteward,
            Role::ModelSteward,
            Role::Admin,
        ],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/alerts/:id/approve",
        roles: &[Role::AlertApprover, Role::Admin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/alerts/:id/reject",
        roles: &[Role::AlertApprover, Role::Admin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/alerts/:id",
        roles: &[Role::AlertApprover, Role::Admin, Role::Auditor],
        step_up: StepUp::None,
        public: false,
    },
    // Audit
    PolicyEntry {
        method: "POST",
        path: "/v1/audit/events",
        roles: &[Role::Admin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/audit/verify",
        roles: &[Role::Auditor, Role::Admin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/audit/search",
        roles: &[Role::Auditor, Role::Admin, Role::SuperAdmin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/audit/evidence/export",
        roles: &[Role::Auditor, Role::Admin, Role::SuperAdmin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/audit/legal-holds",
        roles: &[Role::Auditor, Role::Admin, Role::SuperAdmin],
        step_up: StepUp::Required,
        public: false,
    },
    // Citizen
    PolicyEntry {
        method: "GET",
        path: "/v1/public/advisories",
        roles: &[],
        step_up: StepUp::None,
        public: true,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/public/services",
        roles: &[],
        step_up: StepUp::None,
        public: true,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/public/services",
        roles: &[Role::Admin, Role::DomainAdmin, Role::DataSteward],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/recommendations",
        roles: &[Role::Citizen],
        step_up: StepUp::None,
        public: false,
    },
    // Mobile
    PolicyEntry {
        method: "POST",
        path: "/v1/mobile/devices",
        roles: &[Role::FieldOfficer, Role::Citizen],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/reports/datasets/:code/versions/:n",
        roles: &[
            Role::Viewer,
            Role::DistrictAdmin,
            Role::FieldOfficer,
            Role::DataSteward,
            Role::ModelSteward,
            Role::AlertApprover,
            Role::Admin,
            Role::Auditor,
        ],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/mobile/policy",
        roles: &[Role::FieldOfficer, Role::Citizen],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/sync/observations",
        roles: &[Role::FieldOfficer],
        step_up: StepUp::None,
        public: false,
    },
    // NAKSHA maps
    PolicyEntry {
        method: "POST",
        path: "/v1/maps/packages",
        roles: &[Role::DataSteward, Role::Admin],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/maps/packages/:id",
        roles: &[
            Role::Viewer,
            Role::DistrictAdmin,
            Role::FieldOfficer,
            Role::DataSteward,
            Role::Admin,
        ],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/maps/packages/:id/publish",
        roles: &[Role::Admin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/subsystems",
        roles: &[
            Role::Viewer,
            Role::DistrictAdmin,
            Role::FieldOfficer,
            Role::DataSteward,
            Role::ModelSteward,
            Role::AlertApprover,
            Role::Admin,
            Role::Auditor,
        ],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/subsystems/varsha/ingest",
        roles: &[Role::DataSteward],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/subsystems/bhuskhalan/static",
        roles: &[Role::ModelSteward],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/subsystems/bhuskhalan/evaluate",
        roles: &[Role::ModelSteward],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/subsystems/gamya/facilities",
        roles: &[Role::DataSteward],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/subsystems/gamya/gap",
        roles: &[Role::ModelSteward],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/subsystems/gram/profiles",
        roles: &[Role::DataSteward],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/subsystems/bhumi/snapshots",
        roles: &[Role::DataSteward],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/subsystems/bhumi/change",
        roles: &[Role::ModelSteward],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/subsystems/shahr/observations",
        roles: &[Role::FieldOfficer, Role::DataSteward],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/subsystems/jalvayu/projections",
        roles: &[Role::ModelSteward],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/subsystems/gunavatta/assess",
        roles: &[Role::ModelSteward],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/subsystems/pariksha/validate",
        roles: &[Role::ModelSteward],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/subsystems/prativedan/export",
        roles: &[Role::DataSteward, Role::Admin],
        step_up: StepUp::Required,
        public: false,
    },
    // PRATIVEDAN publications (small-cell suppression, GeoJSON, XLSX, PDF)
    PolicyEntry {
        method: "POST",
        path: "/v1/reports/publications",
        roles: &[Role::DataSteward, Role::Admin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/reports/publications/:id",
        roles: &[Role::DataSteward, Role::Admin, Role::Auditor],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/reports/publications/:id/publish",
        roles: &[Role::DataSteward, Role::Admin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/reports/publications/:id/geojson",
        roles: &[Role::DataSteward, Role::Admin, Role::Auditor],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/reports/publications/:id/xlsx",
        roles: &[Role::DataSteward, Role::Admin, Role::Auditor],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/reports/publications/:id/pdf",
        roles: &[Role::DataSteward, Role::Admin, Role::Auditor],
        step_up: StepUp::None,
        public: false,
    },
    // Operations: Prometheus text (admin or auditor session, see metrics.rs) and the API description
    PolicyEntry {
        method: "GET",
        path: "/metrics",
        roles: &[Role::Admin, Role::Auditor],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/openapi.json",
        roles: Role::ALL.as_slice(),
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/index/weights",
        roles: &[Role::ModelSteward],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/index/weights/:version/approve",
        roles: &[Role::Admin, Role::AlertApprover, Role::DomainAdmin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/index/compute",
        roles: &[Role::ModelSteward, Role::DataSteward],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/hazard/units/:id/evaluate",
        roles: &[Role::ModelSteward],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/recommendations/mine",
        roles: &[Role::Citizen],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/recommendations/:id/decision",
        roles: &[Role::DataSteward],
        step_up: StepUp::None,
        public: false,
    },
    // Incidents and configuration drift
    PolicyEntry {
        method: "GET",
        path: "/v1/incidents",
        roles: &[Role::Admin, Role::DataSteward, Role::Auditor],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/incidents",
        roles: &[Role::Admin, Role::DataSteward],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/incidents/:id",
        roles: &[Role::Admin, Role::DataSteward, Role::Auditor],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/incidents/:id/notes",
        roles: &[Role::Admin, Role::DataSteward],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/incidents/:id/contain",
        roles: &[Role::Admin, Role::DataSteward],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/incidents/:id/close",
        roles: &[Role::Admin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/drift/baselines",
        roles: &[Role::Admin],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/drift/baselines/:id/approve",
        roles: &[Role::Admin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/drift/check",
        roles: &[Role::Admin],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/drift/checks/:environment",
        roles: &[Role::Admin, Role::Auditor],
        step_up: StepUp::None,
        public: false,
    },
    // Quality gate: a steward other than the uploader records an exception (spec 6.4)
    PolicyEntry {
        method: "POST",
        path: "/v1/uploads/:id/quality-exception",
        roles: &[Role::DataSteward],
        step_up: StepUp::Required,
        public: false,
    },
    // Break-glass (spec D10): requesting needs the super-administrator role; approving needs an
    // administrator and a passkey step-up, and is refused to an elevated account.
    PolicyEntry {
        method: "POST",
        path: "/v1/break-glass",
        roles: &[Role::SuperAdmin],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/break-glass/:id/approve",
        roles: &[Role::Admin],
        step_up: StepUp::Required,
        public: false,
    },
    // Passkey recovery (spec 4.4): an administrator other than the holder issues a token behind a
    // passkey step-up; the holder redeems it with their password. Redeeming creates no session.
    PolicyEntry {
        method: "POST",
        path: "/v1/auth/recovery/issue",
        roles: &[Role::Admin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/auth/recovery/redeem",
        roles: &[],
        step_up: StepUp::None,
        public: true,
    },
    // Privacy: erasure requests (spec section 8)
    PolicyEntry {
        method: "POST",
        path: "/v1/privacy/erasures/:user_id",
        roles: &[Role::Admin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/privacy/retention",
        roles: &[Role::Admin, Role::Auditor, Role::SuperAdmin],
        step_up: StepUp::Required,
        public: false,
    },
    // Periodic access reviews (PEHCHAAN-KAVACH, v8 3.2)
    PolicyEntry {
        method: "POST",
        path: "/v1/access-reviews",
        roles: &[Role::Admin, Role::SuperAdmin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/access-reviews/overdue",
        roles: &[Role::Admin, Role::Auditor, Role::SuperAdmin],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/access-reviews/items/:id/decision",
        roles: &[
            Role::Admin,
            Role::SuperAdmin,
            Role::DomainAdmin,
            Role::DistrictAdmin,
        ],
        step_up: StepUp::Required,
        public: false,
    },
    // Governed changes and kill switch (NIYANTRAN, v8 3.16)
    PolicyEntry {
        method: "POST",
        path: "/v1/changes",
        roles: &[Role::ModelSteward, Role::DomainAdmin, Role::Admin],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/changes/:id",
        roles: &[
            Role::ModelSteward,
            Role::DomainAdmin,
            Role::Auditor,
            Role::Admin,
        ],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/changes/:id/approve",
        roles: &[Role::DomainAdmin, Role::Admin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/changes/:id/reject",
        roles: &[Role::DomainAdmin, Role::Admin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/changes/:id/schedule",
        roles: &[Role::DomainAdmin, Role::Admin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/changes/:id/apply",
        roles: &[Role::DomainAdmin, Role::Admin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/changes/:id/verify",
        roles: &[Role::DomainAdmin, Role::Admin],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/changes/:id/rollback",
        roles: &[Role::DomainAdmin, Role::Admin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/killswitch",
        roles: &[Role::Admin, Role::Auditor, Role::DataSteward],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/killswitch",
        roles: &[Role::Admin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/killswitch/:id/lift",
        roles: &[Role::Admin],
        step_up: StepUp::Required,
        public: false,
    },
    // Field task assignment and review (GRAM-MITRA).
    PolicyEntry {
        method: "GET",
        path: "/v1/field/tasks",
        roles: &[Role::FieldOfficer, Role::DistrictAdmin, Role::Admin],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/field/tasks",
        roles: &[Role::DataSteward, Role::DistrictAdmin, Role::Admin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/field/tasks/:id/action",
        roles: &[
            Role::FieldOfficer,
            Role::DataSteward,
            Role::DistrictAdmin,
            Role::Admin,
        ],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/field/conflicts",
        roles: &[
            Role::FieldOfficer,
            Role::DataSteward,
            Role::DistrictAdmin,
            Role::Admin,
        ],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/field/conflicts/:id/resolve",
        roles: &[Role::DataSteward, Role::DistrictAdmin, Role::Admin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/field/evidence",
        roles: &[
            Role::FieldOfficer,
            Role::DataSteward,
            Role::DistrictAdmin,
            Role::Admin,
        ],
        step_up: StepUp::None,
        public: false,
    },
    // Non-human identities.
    PolicyEntry {
        method: "GET",
        path: "/v1/service-identities",
        roles: &[Role::Admin, Role::SuperAdmin],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/service-identities",
        roles: &[Role::Admin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/service-identities/:id/revoke",
        roles: &[Role::Admin, Role::SuperAdmin],
        step_up: StepUp::Required,
        public: false,
    },
    // Deterministic GAMYA/SHAHR-SAANS and scientific-run analytics.
    PolicyEntry {
        method: "POST",
        path: "/v1/analytics/routes",
        roles: &[
            Role::ModelSteward,
            Role::DistrictAdmin,
            Role::Admin,
            Role::Viewer,
        ],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/analytics/air-quality-surface",
        roles: &[Role::ModelSteward, Role::DistrictAdmin, Role::Admin],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/analytics/scientific-runs",
        roles: &[Role::ModelSteward, Role::Admin],
        step_up: StepUp::Required,
        public: false,
    },
    // Reply 4 and 5: acquisition sources, ingest metadata, ontology, dependencies, catalogue,
    // notifications (shadow). License approval is separately step-up protected because it gates
    // whether source data may be published.
    PolicyEntry {
        method: "GET",
        path: "/v1/sources",
        roles: &[Role::DataSteward, Role::DomainAdmin, Role::Auditor],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/sources",
        roles: &[Role::DomainAdmin],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/sources/:id/outcome",
        roles: &[Role::DataSteward, Role::DomainAdmin],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/sources/:id/license",
        roles: &[Role::DomainAdmin],
        step_up: StepUp::Required,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/ingest/inspect",
        roles: &[Role::DataSteward, Role::DomainAdmin],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/ontology/terms",
        roles: &[
            Role::DataSteward,
            Role::DomainAdmin,
            Role::Auditor,
            Role::ModelSteward,
        ],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/ontology/terms",
        roles: &[Role::DomainAdmin],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/catalogue/search",
        roles: &[
            Role::Viewer,
            Role::FieldOfficer,
            Role::DataSteward,
            Role::ModelSteward,
            Role::AlertApprover,
            Role::DomainAdmin,
            Role::DistrictAdmin,
            Role::Auditor,
        ],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "GET",
        path: "/v1/datasets/dependencies",
        roles: &[Role::DataSteward, Role::DomainAdmin, Role::Auditor],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/datasets/dependencies",
        roles: &[Role::DomainAdmin],
        step_up: StepUp::None,
        public: false,
    },
    PolicyEntry {
        method: "POST",
        path: "/v1/notifications",
        roles: &[Role::AlertApprover, Role::DomainAdmin],
        step_up: StepUp::None,
        public: false,
    },
];

pub struct RoutePolicy;

impl RoutePolicy {
    pub fn find(method: &str, path: &str) -> Option<&'static PolicyEntry> {
        ROUTE_POLICY
            .iter()
            .find(|e| e.method == method && path_matches(e.path, path))
    }

    pub fn all() -> &'static [PolicyEntry] {
        ROUTE_POLICY
    }
}

fn path_matches(pattern: &str, path: &str) -> bool {
    if pattern == path {
        return true;
    }
    let p_parts: Vec<&str> = pattern.split('/').collect();
    let t_parts: Vec<&str> = path.split('/').collect();
    if p_parts.len() != t_parts.len() {
        return false;
    }
    p_parts
        .iter()
        .zip(t_parts.iter())
        .all(|(p, t)| p.starts_with(':') || p == t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    const M1_STEP_UP_ACTIONS: &[(&str, &str)] = &[
        ("POST", "/v1/auth/passkeys/:id/revoke"),
        ("POST", "/v1/geo/units"),
        ("POST", "/v1/uploads/:id/publish"),
        ("POST", "/v1/uploads/:id/review"),
        ("POST", "/v1/datasets/:code/active-version"),
        ("POST", "/v1/sources/:id/license"),
        ("POST", "/v1/hazard/thresholds/:id/approve"),
        ("POST", "/v1/alerts/:id/approve"),
        ("POST", "/v1/alerts/:id/reject"),
        ("POST", "/v1/audit/events"),
        ("POST", "/v1/audit/verify"),
        ("GET", "/v1/audit/search"),
        ("GET", "/v1/audit/evidence/export"),
        ("POST", "/v1/audit/legal-holds"),
        ("POST", "/v1/public/services"),
        ("POST", "/v1/maps/packages/:id/publish"),
        ("POST", "/v1/subsystems/prativedan/export"),
        ("POST", "/v1/reports/publications"),
        ("POST", "/v1/reports/publications/:id/publish"),
        ("POST", "/v1/index/weights/:version/approve"),
        ("POST", "/v1/incidents/:id/close"),
        ("POST", "/v1/drift/baselines/:id/approve"),
        ("POST", "/v1/uploads/:id/quality-exception"),
        ("POST", "/v1/break-glass/:id/approve"),
        ("POST", "/v1/auth/recovery/issue"),
        ("POST", "/v1/privacy/erasures/:user_id"),
        ("POST", "/v1/privacy/retention"),
        ("POST", "/v1/access-reviews"),
        ("POST", "/v1/access-reviews/items/:id/decision"),
        ("POST", "/v1/changes/:id/approve"),
        ("POST", "/v1/changes/:id/reject"),
        ("POST", "/v1/changes/:id/schedule"),
        ("POST", "/v1/changes/:id/apply"),
        ("POST", "/v1/changes/:id/rollback"),
        ("POST", "/v1/killswitch"),
        ("POST", "/v1/killswitch/:id/lift"),
        ("POST", "/v1/field/tasks"),
        ("POST", "/v1/field/conflicts/:id/resolve"),
        ("POST", "/v1/service-identities"),
        ("POST", "/v1/service-identities/:id/revoke"),
        ("POST", "/v1/analytics/scientific-runs"),
    ];

    #[test]
    fn table_completeness_known_routes() {
        // Every entry must have a method and path.
        for e in ROUTE_POLICY {
            assert!(!e.method.is_empty());
            assert!(e.path.starts_with('/'));
            if !e.public {
                assert!(
                    !e.roles.is_empty(),
                    "non-public route {} must list roles",
                    e.path
                );
            }
        }
    }

    #[test]
    fn m1_step_up_matrix_matches_every_sensitive_route() {
        let declared: BTreeSet<_> = M1_STEP_UP_ACTIONS.iter().copied().collect();
        let configured: BTreeSet<_> = RoutePolicy::all()
            .iter()
            .filter(|entry| entry.step_up == StepUp::Required)
            .map(|entry| (entry.method, entry.path))
            .collect();
        assert_eq!(configured, declared, "M1 high-impact action matrix drifted");
    }

    #[test]
    fn find_health() {
        let e = RoutePolicy::find("GET", "/health/live").unwrap();
        assert!(e.public);
    }

    #[test]
    fn find_param_route() {
        let e = RoutePolicy::find("POST", "/v1/alerts/42/approve").unwrap();
        assert_eq!(e.step_up, StepUp::Required);
    }

    #[test]
    fn alert_approve_requires_step_up() {
        let e = RoutePolicy::find("POST", "/v1/alerts/1/approve").unwrap();
        assert_eq!(e.step_up, StepUp::Required);
        assert!(e.roles.contains(&Role::AlertApprover));
    }
}
