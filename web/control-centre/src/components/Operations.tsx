import { useEffect, useState, type FormEvent } from "react";
import { api, type DriftChecksResponse, type IncidentListResponse } from "../api/endpoints";
import { useI18n } from "../i18n";
import { INCIDENT_STATUS_KEY, SEVERITY_KEY, labelOf } from "../domain";
import { ActionStatus, Field, useAction } from "./ui";

/** Incident list (GET /v1/incidents). Read-only. */
export function IncidentList() {
  const { t } = useI18n();
  const list = useAction<IncidentListResponse>();
  useEffect(() => {
    void list.run(() => api.incidents());
    // Load once when the screen opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const rows = list.result?.incidents ?? [];
  return (
    <div>
      <ActionStatus action={list} />
      {list.result && rows.length === 0 && <p className="muted">{t("ops.noIncidents")}</p>}
      {rows.length > 0 && (
        <table className="table">
          <thead>
            <tr>
              <th scope="col">{t("field.id")}</th>
              <th scope="col">{t("field.incidentTitle")}</th>
              <th scope="col">{t("field.severity")}</th>
              <th scope="col">{t("field.status")}</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((i) => (
              <tr key={i.id}>
                <td>{i.id}</td>
                <td>{i.title}</td>
                <td>{t(labelOf(SEVERITY_KEY, i.severity.toLowerCase()))}</td>
                <td>{t(labelOf(INCIDENT_STATUS_KEY, i.status.toLowerCase()))}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}

/** Drift check history for one environment (GET /v1/drift/checks/:environment). Read-only. */
export function DriftChecks() {
  const { t } = useI18n();
  const [environment, setEnvironment] = useState("");
  const checks = useAction<DriftChecksResponse>();

  function submit(e: FormEvent) {
    e.preventDefault();
    void checks.run(() => api.driftChecks(environment.trim()));
  }

  const rows = checks.result?.checks ?? [];
  return (
    <div>
      <form onSubmit={submit} className="form-row">
        <Field label="field.environment">
          <input value={environment} onChange={(e) => setEnvironment(e.target.value)} maxLength={64} required />
        </Field>
        <button type="submit" className="btn" disabled={checks.busy || environment.trim() === ""}>
          {t("common.lookup")}
        </button>
      </form>
      <ActionStatus action={checks} />
      {checks.result && rows.length === 0 && <p className="muted">{t("ops.noChecks")}</p>}
      {rows.length > 0 && (
        <table className="table">
          <thead>
            <tr>
              <th scope="col">{t("field.id")}</th>
              <th scope="col">{t("field.checkResult")}</th>
              <th scope="col">{t("field.findings")}</th>
              <th scope="col">{t("field.incidentId")}</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((c) => (
              <tr key={c.check_id}>
                <td>{c.check_id}</td>
                <td>{t(c.ok ? "value.check.ok" : "value.check.drift")}</td>
                <td>{c.findings.length}</td>
                <td>{c.incident_id ?? "—"}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}
