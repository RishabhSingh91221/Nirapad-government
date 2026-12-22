/** Typed wrappers for the routes registered in crates/server/src/app.rs. */
import { apiGet, apiPost } from "./client";

export type Role =
  | "viewer"
  | "citizen"
  | "field_officer"
  | "data_steward"
  | "model_steward"
  | "alert_approver"
  | "admin"
  | "auditor"
  | "geography_admin"
  | "domain_admin"
  | "district_admin"
  | "super_admin";

export type Shadow = { mode: string; dispatch: boolean; message: string };

export type AuthMe = {
  account_id: number;
  roles: Role[];
  mfa_verified: boolean;
  csrf_token: string;
  shadow: Shadow;
};

export type LoginStatus = "signed_in" | "mfa_required" | "enrolment_required";

export type LoginResponse = {
  status: LoginStatus;
  account_id: number;
  roles: Role[];
  csrf_token: string;
  expires_at: number;
  shadow: Shadow;
};

export type TotpEnrolResponse = {
  status: string;
  secret_base32: string;
  otpauth_url: string;
};

export type GeoLevel = "state" | "district" | "block" | "village" | "ward";
export type HazardLevel = "NORMAL" | "WATCH" | "WARNING" | "EMERGENCY";
export type IndexComponent =
  | "service_access"
  | "hazard_exposure"
  | "environmental_quality"
  | "agricultural_stability"
  | "urban_environment"
  | "climate_vulnerability";

export type UnitResponse = {
  id: number;
  code: string;
  name_en: string;
  name_hi: string;
  level: GeoLevel;
  parent_id: number | null;
  valid_from_day: number;
  valid_to_day: number | null;
};

export type PackageResponse = {
  id: number;
  package_id: string;
  district_code: string;
  status: string;
  content_sha256: string;
  expires_at_unix: number;
};

export type AlertResponse = {
  id: number;
  unit_id: number;
  state: string;
  level: HazardLevel;
  requester_id: number;
};

export type RecommendationResponse = {
  id: number;
  unit_id: number;
  category: string;
  body: string;
  review_priority: boolean;
  decision: "accepted" | "rejected" | null;
};

export type UploadResponse = {
  id: number;
  status: string;
  row_count: number;
  sha256: string;
};

export type PublishResponse = {
  status: string;
  dataset_code: string;
  version_no: number;
  accepted_rows: number;
  shadow: Shadow;
};

export type ThresholdResponse = { id: number; status: string };
export type VersionResponse = { version: number; status: string };
export type ComputeResponse = { score: number; coverage: number };
export type EvaluateResponse = { unit_id: number; from_state: string; to_state: string };
export type CurrentIndexResponse = { version: number | null; status: string | null };
export type CatalogueResponse = {
  count: number;
  subsystems: { id: string; group: "analytical" | "control" | "field" | "platform" }[];
};
export type PasskeyListResponse = {
  passkeys: { id: number; created_at: number; last_used_at: number | null }[];
};
export type VerifyResponse = { valid: boolean; length: number };
export type CatalogueSearchHit = {
  code: string;
  label: string;
  kind: "dataset" | "term";
  score: number;
};
export type CatalogueSearchResponse = { hits: CatalogueSearchHit[] };

export type IncidentRecord = {
  id: number;
  title: string;
  severity: string;
  status: string;
  owner_id: number;
  opened_by: number;
  containment: string | null;
  closure_evidence: string | null;
  closed_by: number | null;
  opened_at: number;
};
export type IncidentListResponse = { incidents: IncidentRecord[]; shadow: Shadow };
export type IncidentResponse = { incident: IncidentRecord; shadow: Shadow };
export type DriftCheckRecord = {
  check_id: number;
  environment: string;
  baseline_id: number;
  ok: boolean;
  incident_id: number | null;
  findings: unknown[];
};
export type DriftChecksResponse = { checks: DriftCheckRecord[]; shadow: Shadow };
export type ErasureResponse = {
  user_id: number;
  status: "requested" | "already_requested";
  shadow: Shadow;
};
export type QualityExceptionResponse = { upload_id: number; status: string; shadow: Shadow };

export type BreakGlassRequestResponse = { request_id: number; status: string; shadow: Shadow };
export type BreakGlassApproveResponse = {
  request_id: number;
  status: string;
  active_until: number;
  shadow: Shadow;
};

export const api = {
  me: () => apiGet<AuthMe>("/v1/auth/me"),
  login: (username: string, password: string) =>
    apiPost<LoginResponse>("/v1/auth/login", { username, password }),
  mfa: (code: string) => apiPost<{ status: string }>("/v1/auth/mfa", { code }),
  totpEnrol: () => apiPost<TotpEnrolResponse>("/v1/auth/totp/enrol"),
  totpConfirm: (code: string) => apiPost<{ status: string }>("/v1/auth/totp/confirm", { code }),
  logout: () => apiPost<unknown>("/v1/auth/logout"),
  passkeys: () => apiGet<PasskeyListResponse>("/v1/auth/passkeys"),

  catalogue: () => apiGet<CatalogueResponse>("/v1/subsystems"),
  catalogueSearch: (query: string) =>
    apiGet<CatalogueSearchResponse>(
      `/v1/catalogue/search?q=${encodeURIComponent(query)}&limit=10`,
    ),
  currentIndex: () => apiGet<CurrentIndexResponse>("/v1/index/current"),
  proposeWeights: (weights: { component: IndexComponent; weight: number }[]) =>
    apiPost<VersionResponse>("/v1/index/weights", { weights }),
  approveWeights: (version: number) => apiPost<VersionResponse>(`/v1/index/weights/${version}/approve`),
  computeIndex: (scores: { component: IndexComponent; score: number | null }[]) =>
    apiPost<ComputeResponse>("/v1/index/compute", { scores }),

  unit: (id: number) => apiGet<UnitResponse>(`/v1/geo/units/${id}`),
  createUnit: (body: {
    code: string;
    name_en: string;
    name_hi: string;
    level: GeoLevel;
    parent_id: number | null;
    valid_from_day: number;
    valid_to_day: number | null;
  }) => apiPost<UnitResponse>("/v1/geo/units", body),

  uploadStage: (body: {
    uploader_id: number;
    filename: string;
    content_base64: string;
    classification: "public" | "internal" | "restricted";
  }) => apiPost<UploadResponse>("/v1/uploads", body),
  uploadPublish: (id: number, publisher_id: number) =>
    apiPost<PublishResponse>(`/v1/uploads/${id}/publish`, { publisher_id, is_data_steward: true }),

  proposeThresholds: (body: { watch: number; warning: number; emergency: number; hysteresis: number }) =>
    apiPost<ThresholdResponse>("/v1/hazard/thresholds", body),
  approveThresholds: (id: number) => apiPost<ThresholdResponse>(`/v1/hazard/thresholds/${id}/approve`),
  evaluateUnit: (unitId: number, body: { level_m: number; evaluated_at: number }) =>
    apiPost<EvaluateResponse>(`/v1/hazard/units/${unitId}/evaluate`, body),

  createAlert: (body: { unit_id: number; level: HazardLevel }) => apiPost<AlertResponse>("/v1/alerts", body),
  alert: (id: number) => apiGet<AlertResponse>(`/v1/alerts/${id}`),
  approveAlert: (id: number) => apiPost<AlertResponse>(`/v1/alerts/${id}/approve`),
  rejectAlert: (id: number, reason: string) => apiPost<AlertResponse>(`/v1/alerts/${id}/reject`, { reason }),

  submitRecommendation: (body: {
    user_id: number;
    unit_id: number;
    category: string;
    body: string;
    day: number;
  }) => apiPost<RecommendationResponse>("/v1/recommendations", body),
  myRecommendations: (userId: number) =>
    apiGet<RecommendationResponse[]>(`/v1/recommendations/mine?user_id=${userId}`),
  decideRecommendation: (id: number, decision: "accepted" | "rejected") =>
    apiPost<RecommendationResponse>(`/v1/recommendations/${id}/decision`, { decision }),

  package: (id: number) => apiGet<PackageResponse>(`/v1/maps/packages/${id}`),
  publishPackage: (id: number) => apiPost<PackageResponse>(`/v1/maps/packages/${id}/publish`),

  verifyAudit: () => apiPost<VerifyResponse>("/v1/audit/verify"),

  incidents: () => apiGet<IncidentListResponse>("/v1/incidents"),
  closeIncident: (id: number, text: string) =>
    apiPost<IncidentResponse>(`/v1/incidents/${id}/close`, { text }),
  driftChecks: (environment: string) =>
    apiGet<DriftChecksResponse>(`/v1/drift/checks/${encodeURIComponent(environment)}`),

  requestBreakGlass: (reason: string) =>
    apiPost<BreakGlassRequestResponse>("/v1/break-glass", { reason }),
  approveBreakGlass: (id: number) =>
    apiPost<BreakGlassApproveResponse>(`/v1/break-glass/${id}/approve`),

  requestErasure: (userId: number) => apiPost<ErasureResponse>(`/v1/privacy/erasures/${userId}`),
  qualityException: (uploadId: number, reason: string) =>
    apiPost<QualityExceptionResponse>(`/v1/uploads/${uploadId}/quality-exception`, { reason }),
};
