import { useState, type FormEvent } from "react";
import { api } from "../api/endpoints";
import { useI18n } from "../i18n";
import { GEO_LEVEL_KEY, labelOf, PACKAGE_STATUS_KEY } from "../domain";
import { ActionStatus, Facts, Field, useAction } from "./ui";

/** Read-only unit lookup (GET /v1/geo/units/:id). */
export function UnitLookup() {
  const { t, locale } = useI18n();
  const [id, setId] = useState("");
  const action = useAction<Awaited<ReturnType<typeof api.unit>>>();

  function submit(e: FormEvent) {
    e.preventDefault();
    action.run(() => api.unit(Number(id)));
  }

  return (
    <div>
      <form onSubmit={submit} className="form-row">
        <Field label="field.unitId">
          <input inputMode="numeric" value={id} onChange={(e) => setId(e.target.value)} required />
        </Field>
        <button type="submit" className="btn" disabled={action.busy}>
          {t("common.lookup")}
        </button>
      </form>
      <ActionStatus action={action} />
      {action.result && (
        <Facts
          rows={[
            ["field.code", action.result.code],
            ["field.name", locale === "hi" ? action.result.name_hi : action.result.name_en],
            ["field.level", t(GEO_LEVEL_KEY[action.result.level])],
            ["field.parentId", action.result.parent_id],
          ]}
        />
      )}
    </div>
  );
}

/** Read-only NAKSHA map package lookup (GET /v1/maps/packages/:id). */
export function PackageLookup() {
  const { t } = useI18n();
  const [id, setId] = useState("");
  const action = useAction<Awaited<ReturnType<typeof api.package>>>();

  function submit(e: FormEvent) {
    e.preventDefault();
    action.run(() => api.package(Number(id)));
  }

  return (
    <div>
      <form onSubmit={submit} className="form-row">
        <Field label="field.packageId">
          <input inputMode="numeric" value={id} onChange={(e) => setId(e.target.value)} required />
        </Field>
        <button type="submit" className="btn" disabled={action.busy}>
          {t("common.lookup")}
        </button>
      </form>
      <ActionStatus action={action} />
      {action.result && (
        <Facts
          rows={[
            ["field.packageCode", action.result.package_id],
            ["field.district", action.result.district_code],
            ["field.status", t(labelOf(PACKAGE_STATUS_KEY, action.result.status))],
            ["field.expiresAt", new Date(action.result.expires_at_unix * 1000).toISOString()],
          ]}
        />
      )}
    </div>
  );
}
