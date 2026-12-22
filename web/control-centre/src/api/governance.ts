/**
 * Typed wrappers for the change, kill switch, source and metadata routes in
 * crates/server/src/app.rs. Each function calls exactly one route. The screens use these
 * wrappers only, so a control can never reach the server by another path.
 */
import { apiGet, apiPost } from "./client";
import type { Shadow } from "./endpoints";

export type ChangeState =
  | "proposed"
  | "approved"
  | "scheduled"
  | "applied"
  | "verified"
  | "rolled_back"
  | "rejected"
  | "expired";

export type ChangeRisk = "low" | "standard" | "high";

export type ChangeHistoryItem = { state: ChangeState; actor: number; at: number };

export type ChangeRecord = {
  id: number;
  requester: number;
  risk: ChangeRisk;
  state: ChangeState;
  approvers: number[];
  expires_at: number;
  scheduled_at: number | null;
  last_verify_ok: boolean | null;
  history: ChangeHistoryItem[];
};

export type ChangeResponse = { change: ChangeRecord; shadow: Shadow };
export type ProposeChangeResponse = { id: number; shadow: Shadow };

export type KillStop = {
  id: number;
  scope: string;
  reason: string;
  engaged_by: number;
  engaged_at: number;
  lifted_by: number | null;
  lifted_at: number | null;
  active: boolean;
};

export type KillStopsResponse = { stops: KillStop[]; shadow: Shadow };
export type EngageStopResponse = { id: number; shadow: Shadow };

export type KillScope = "global" | "component" | "dataset" | "unit" | "device";

export type SourceHealth = "never_reported" | "healthy" | "stale" | "failing";

export type SourceRecord = {
  id: number;
  code: string;
  kind: string;
  registered_at: number;
  stale_after_secs: number;
  consecutive_failures: number;
  last_success_at: number | null;
  last_report_at: number | null;
  health: SourceHealth;
};

export type SourcesResponse = { sources: SourceRecord[]; shadow: Shadow };

export type OntologyTerm = {
  code: string;
  label: string;
  parent: string | null;
  required_fields: string[];
};

export type TermsResponse = { terms: OntologyTerm[]; shadow: Shadow };
export type StatusResponse = { code?: string; status: string };

export type DatasetEdge = { upstream: string; downstream: string };
export type DependenciesResponse = { edges: DatasetEdge[] };

export const changesApi = {
  propose: (risk: ChangeRisk, window_days?: number) =>
    apiPost<ProposeChangeResponse>("/v1/changes", window_days === undefined ? { risk } : { risk, window_days }),
  get: (id: number) => apiGet<ChangeResponse>(`/v1/changes/${id}`),
  approve: (id: number) => apiPost<ChangeResponse>(`/v1/changes/${id}/approve`),
  reject: (id: number) => apiPost<ChangeResponse>(`/v1/changes/${id}/reject`),
  schedule: (id: number, at: number) => apiPost<ChangeResponse>(`/v1/changes/${id}/schedule`, { at }),
  apply: (id: number) => apiPost<ChangeResponse>(`/v1/changes/${id}/apply`),
  verify: (id: number, ok: boolean) => apiPost<ChangeResponse>(`/v1/changes/${id}/verify`, { ok }),
  rollback: (id: number) => apiPost<ChangeResponse>(`/v1/changes/${id}/rollback`),
};

export const killSwitchApi = {
  list: () => apiGet<KillStopsResponse>("/v1/killswitch"),
  engage: (body: { scope: KillScope; component?: string; id?: number; reason: string }) =>
    apiPost<EngageStopResponse>("/v1/killswitch", body),
  lift: (id: number) => apiPost<EngageStopResponse>(`/v1/killswitch/${id}/lift`),
};

export const ingestApi = {
  sources: () => apiGet<SourcesResponse>("/v1/sources"),
  registerSource: (body: { code: string; kind: string; stale_after_secs: number }) =>
    apiPost<SourceRecord>("/v1/sources", body),
  reportOutcome: (id: number, outcome: "success" | "failure", detail: string) =>
    apiPost<SourceRecord>(`/v1/sources/${id}/outcome`, { outcome, detail }),
  terms: () => apiGet<TermsResponse>("/v1/ontology/terms"),
  addTerm: (body: { code: string; label: string; parent?: string; required_fields: string[] }) =>
    apiPost<StatusResponse>("/v1/ontology/terms", body),
  dependencies: () => apiGet<DependenciesResponse>("/v1/datasets/dependencies"),
  addDependency: (upstream: string, downstream: string) =>
    apiPost<StatusResponse>("/v1/datasets/dependencies", { upstream, downstream }),
};
