import type { GeoLevel, HazardLevel, IndexComponent } from "./api/endpoints";
import type { MessageKey } from "./i18n";

export const HAZARD_LEVELS: readonly HazardLevel[] = ["NORMAL", "WATCH", "WARNING", "EMERGENCY"];
export const GEO_LEVELS: readonly GeoLevel[] = ["state", "district", "block", "village", "ward"];
export const INDEX_COMPONENTS: readonly IndexComponent[] = [
  "service_access",
  "hazard_exposure",
  "environmental_quality",
  "agricultural_stability",
  "urban_environment",
  "climate_vulnerability",
];
export const UPLOAD_CLASSES = ["public", "internal", "restricted"] as const;

// Catalogue keys for enumerated values. Typed maps make a missing key a compile error.
export const HAZARD_KEY: Record<HazardLevel, MessageKey> = {
  NORMAL: "value.hazard.NORMAL",
  WATCH: "value.hazard.WATCH",
  WARNING: "value.hazard.WARNING",
  EMERGENCY: "value.hazard.EMERGENCY",
};

export const GEO_LEVEL_KEY: Record<GeoLevel, MessageKey> = {
  state: "value.level_geo.state",
  district: "value.level_geo.district",
  block: "value.level_geo.block",
  village: "value.level_geo.village",
  ward: "value.level_geo.ward",
};

export const COMPONENT_KEY: Record<IndexComponent, MessageKey> = {
  service_access: "component.service_access",
  hazard_exposure: "component.hazard_exposure",
  environmental_quality: "component.environmental_quality",
  agricultural_stability: "component.agricultural_stability",
  urban_environment: "component.urban_environment",
  climate_vulnerability: "component.climate_vulnerability",
};

export const CLASS_KEY: Record<(typeof UPLOAD_CLASSES)[number], MessageKey> = {
  public: "value.class.public",
  internal: "value.class.internal",
  restricted: "value.class.restricted",
};

/** Server-side values that are free text in the API response; unknown values show as "unknown". */
export const PACKAGE_STATUS_KEY: Partial<Record<string, MessageKey>> = {
  building: "value.package_status.building",
  ready: "value.package_status.ready",
  published: "value.package_status.published",
  expired: "value.package_status.expired",
  failed: "value.package_status.failed",
};

export const ALERT_STATE_KEY: Partial<Record<string, MessageKey>> = {
  draft: "value.alert_state.draft",
  pending_approval: "value.alert_state.pending_approval",
  approved_shadow: "value.alert_state.approved_shadow",
};

export function labelOf(map: Partial<Record<string, MessageKey>>, value: string): MessageKey {
  return map[value] ?? "value.unknown";
}

/** Server values for incident severity and status, lowercase. Unknown values show as "unknown". */
export const SEVERITY_KEY: Partial<Record<string, MessageKey>> = {
  low: "value.severity.low",
  medium: "value.severity.medium",
  high: "value.severity.high",
  critical: "value.severity.critical",
};

export const INCIDENT_STATUS_KEY: Partial<Record<string, MessageKey>> = {
  open: "value.incident_status.open",
  contained: "value.incident_status.contained",
  closed: "value.incident_status.closed",
};
