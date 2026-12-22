import type { Role } from "./api/endpoints";
import type { MessageKey } from "./i18n";

/** Order of role tabs. Mirrors the twelve roles in crates/server/src/authz/rbac.rs. */
export const ROLE_ORDER: readonly Role[] = [
  "viewer",
  "citizen",
  "field_officer",
  "data_steward",
  "model_steward",
  "alert_approver",
  "admin",
  "auditor",
  "geography_admin",
  "domain_admin",
  "district_admin",
  "super_admin",
];

export const ROLE_LABEL: Record<Role, MessageKey> = {
  viewer: "role.viewer",
  citizen: "role.citizen",
  field_officer: "role.field_officer",
  data_steward: "role.data_steward",
  model_steward: "role.model_steward",
  alert_approver: "role.alert_approver",
  admin: "role.admin",
  auditor: "role.auditor",
  geography_admin: "role.geography_admin",
  domain_admin: "role.domain_admin",
  district_admin: "role.district_admin",
  super_admin: "role.super_admin",
};

export function orderedRoles(roles: readonly Role[]): Role[] {
  return ROLE_ORDER.filter((r) => roles.includes(r));
}

/** Policy spellings used when a route needs a passkey step-up. */
export const STEP_UP = {
  uploadPublish: "POST /v1/uploads/:id/publish",
  geoCreate: "POST /v1/geo/units",
  thresholdApprove: "POST /v1/hazard/thresholds/:id/approve",
  weightsApprove: "POST /v1/index/weights/:version/approve",
  packagePublish: "POST /v1/maps/packages/:id/publish",
  alertApprove: "POST /v1/alerts/:id/approve",
  alertReject: "POST /v1/alerts/:id/reject",
  auditVerify: "POST /v1/audit/verify",
  qualityException: "POST /v1/uploads/:id/quality-exception",
  erasureRequest: "POST /v1/privacy/erasures/:user_id",
  incidentClose: "POST /v1/incidents/:id/close",
  breakGlassApprove: "POST /v1/break-glass/:id/approve",
  changeApprove: "POST /v1/changes/:id/approve",
  changeReject: "POST /v1/changes/:id/reject",
  changeSchedule: "POST /v1/changes/:id/schedule",
  changeApply: "POST /v1/changes/:id/apply",
  changeRollback: "POST /v1/changes/:id/rollback",
  killEngage: "POST /v1/killswitch",
  killLift: "POST /v1/killswitch/:id/lift",
} as const;
